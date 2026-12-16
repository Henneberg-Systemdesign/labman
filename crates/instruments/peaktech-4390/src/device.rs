// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

use std::{
    io::{ErrorKind, Read},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};

use labman_core::{
    Address, Cancel, Candidate, Driver, Error, Instrument, Parameter, ParameterError,
    SerialSettings, Transport, Value,
};
use tokio::sync::watch;

use crate::protocol::{Display, Parser};

/// CP2102 with default ids, as found in countless other devices.
const USB_ID: (u16, u16) = (0x10C4, 0xEA60);

const SERIAL: SerialSettings = SerialSettings {
    baud: 4800,
    // Powers the receiver of the infrared adapter.
    dtr: true,
    rts: false,
    // Longer than any gap within a frame (a frame takes 21 ms), shorter than
    // the pause between two frames.
    timeout: Duration::from_millis(100),
};

/// The meter sends a frame every 0.5 seconds.
const PROBE_TIME: Duration = Duration::from_secs(2);
const PROBE_FRAMES: usize = 2;
const SILENCE: Duration = Duration::from_secs(3);

pub struct PeakTech4390Driver;

impl Driver for PeakTech4390Driver {
    fn id(&self) -> &'static str {
        "peaktech-4390"
    }

    fn name(&self) -> &'static str {
        "PeakTech 4390"
    }

    fn matches(&self, candidate: &Candidate) -> bool {
        matches!(candidate.address, Address::Serial(_))
            && candidate
                .usb
                .as_ref()
                .is_none_or(|usb| (usb.vid, usb.pid) == USB_ID)
    }

    fn probe(&self, candidate: &Candidate) -> Result<Option<Arc<dyn Instrument>>, Error> {
        let mut reader = FrameReader::new(candidate.address.open_serial(SERIAL)?);
        let deadline = Instant::now() + PROBE_TIME;
        let mut good = 0;
        while Instant::now() < deadline {
            for display in reader.read()? {
                good = if display.is_plausible() { good + 1 } else { 0 };
                if good >= PROBE_FRAMES {
                    return Ok(Some(Arc::new(Meter::start(reader, display))));
                }
            }
        }
        Ok(None)
    }
}

struct FrameReader {
    port: Box<dyn Transport>,
    parser: Parser,
}

impl FrameReader {
    fn new(port: Box<dyn Transport>) -> Self {
        Self {
            port,
            parser: Parser::default(),
        }
    }

    /// Frames completed by the next chunk of data, none after a timeout.
    fn read(&mut self) -> std::io::Result<Vec<Display>> {
        let mut buffer = [0; 64];
        match self.port.read(&mut buffer) {
            Ok(0) => Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                tracing::trace!("received {:02x?}", &buffer[..n]);
                Ok(self.parser.push(&buffer[..n]))
            }
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                self.parser.reset();
                Ok(Vec::new())
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }
}

/// The latest display, also if it is the same as before.
#[derive(Clone, Copy)]
struct Frame {
    /// How many there have been.
    number: u64,
    display: Display,
}

/// A connected meter.
pub struct Meter {
    display: watch::Receiver<Option<Display>>,
    frames: watch::Receiver<Frame>,
    stop: Arc<AtomicBool>,
}

impl Meter {
    fn start(reader: FrameReader, first: Display) -> Self {
        let (publish, display) = watch::channel(Some(first));
        let (publish_frame, frames) = watch::channel(Frame {
            number: 0,
            display: first,
        });
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::spawn(move || {
            if let Err(e) = receive(reader, &publish, &publish_frame, &stopped) {
                tracing::info!("PeakTech 4390: {e}");
            }
        });
        Self {
            display,
            frames,
            stop,
        }
    }

    /// Wait for a display that was sent after the call. The next one may have
    /// been on its way already, so it is the one after that.
    fn next_display(&self, cancel: &Cancel) -> Result<Display, ParameterError> {
        let start = self.frames.borrow().number;
        let next = cancel.wait_for(SILENCE, || {
            if !self.is_alive() {
                return Some(Err(ParameterError::Lost));
            }
            let frame = *self.frames.borrow();
            (frame.number >= start + 2).then_some(Ok(frame.display))
        });
        match next {
            Err(ParameterError::Timeout) => Err(ParameterError::Failed(
                "the meter sends nothing, hold REL/USB until USB appears".into(),
            )),
            other => other?,
        }
    }

    /// What the meter shows. `None` while it does not transmit, because it is
    /// off or its USB mode is not enabled.
    pub fn display(&self) -> watch::Receiver<Option<Display>> {
        self.display.clone()
    }
}

fn receive(
    mut reader: FrameReader,
    publish: &watch::Sender<Option<Display>>,
    publish_frame: &watch::Sender<Frame>,
    stop: &AtomicBool,
) -> std::io::Result<()> {
    let mut last_frame = Instant::now();
    while !stop.load(Relaxed) {
        let mut latest = None;
        for display in reader.read()? {
            latest = Some(display);
            publish_frame.send_modify(|frame| {
                frame.number += 1;
                frame.display = display;
            });
        }
        let display = if latest.is_some() {
            last_frame = Instant::now();
            latest
        } else if last_frame.elapsed() > SILENCE {
            None
        } else {
            continue;
        };
        publish.send_if_modified(|shown| {
            let changed = *shown != display;
            *shown = display;
            changed
        });
    }
    Ok(())
}

impl Instrument for Meter {
    fn driver_id(&self) -> &'static str {
        PeakTech4390Driver.id()
    }

    fn is_alive(&self) -> bool {
        // The receiver thread owns the sender and ends on any I/O error.
        self.display.has_changed().is_ok()
    }

    fn close(&self) {
        self.stop.store(true, Relaxed);
    }

    fn parameters(&self) -> Vec<Parameter> {
        let parameter = |name: &&str| Parameter {
            name: (*name).into(),
            unit: "",
            writable: false,
        };
        PARAMETERS.iter().map(parameter).collect()
    }

    fn read(&self, name: &str, cancel: &Cancel) -> Result<Value, ParameterError> {
        if !PARAMETERS.contains(&name) {
            return Err(ParameterError::Unknown);
        }
        let display = self.next_display(cancel)?;
        let failed = |problem: &str| ParameterError::Failed(problem.into());
        let text = |text: Option<&str>| match text {
            Some(text) => Ok(Value::Text(text.into())),
            None => Err(failed("the meter shows no known unit")),
        };
        match name {
            "unit" => text(display.base_unit()),
            "function" => text(display.function()),
            "auto_range" => Ok(Value::Bool(display.auto())),
            "hold" => Ok(Value::Bool(display.hold())),
            "rel" => Ok(Value::Bool(display.rel())),
            // These are not what is measured now.
            _ if display.hold() => Err(failed("the meter is in HOLD")),
            _ if display.min() || display.max() => Err(failed("the meter shows MIN or MAX")),
            _ => display.value().map(Value::Number).ok_or_else(|| {
                let shown = display.text();
                failed(&format!("the meter shows {:?}", shown.trim()))
            }),
        }
    }

    /// The meter cannot receive anything.
    fn set(&self, name: &str, _value: &Value, _cancel: &Cancel) -> Result<(), ParameterError> {
        Err(if PARAMETERS.contains(&name) {
            ParameterError::ReadOnly
        } else {
            ParameterError::Unknown
        })
    }
}

/// Named as for other meters.
const PARAMETERS: [&str; 6] = ["value", "unit", "function", "auto_range", "hold", "rel"];

impl Drop for Meter {
    fn drop(&mut self) {
        self.close();
    }
}
