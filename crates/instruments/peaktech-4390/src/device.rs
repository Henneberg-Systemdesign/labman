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

use labman_core::{Address, Candidate, Driver, Error, Instrument, SerialSettings, Transport};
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

/// A connected meter.
pub struct Meter {
    display: watch::Receiver<Option<Display>>,
    stop: Arc<AtomicBool>,
}

impl Meter {
    fn start(reader: FrameReader, first: Display) -> Self {
        let (publish, display) = watch::channel(Some(first));
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::spawn(move || {
            if let Err(e) = receive(reader, &publish, &stopped) {
                tracing::info!("PeakTech 4390: {e}");
            }
        });
        Self { display, stop }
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
    stop: &AtomicBool,
) -> std::io::Result<()> {
    let mut last_frame = Instant::now();
    while !stop.load(Relaxed) {
        let latest = reader.read()?.pop();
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
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.close();
    }
}
