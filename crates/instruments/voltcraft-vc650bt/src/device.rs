// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

use std::{
    io::{ErrorKind, Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use labman_core::{
    Address, Cancel, Candidate, Cp2110Settings, Driver, Error, Instrument, Parameter,
    ParameterError, Parity, SerialSettings, Transport, Value,
};
use tokio::sync::watch;

use crate::protocol::{Command, Message, Parser, Reading};

/// CP2110 with default ids, also found in cables of other multimeters.
const USB_ID: (u16, u16) = (0x10C4, 0xEA80);

const BAUD: u32 = 9600;
/// Also the longest time a key press has to wait.
const TIMEOUT: Duration = Duration::from_millis(50);

/// The meter sends a frame every 0.25 seconds.
const PROBE_TIME: Duration = Duration::from_millis(1500);
const PROBE_FRAMES: usize = 2;
const SILENCE: Duration = Duration::from_secs(3);

/// The meter takes up to about a second to act on a command. Presses are
/// spaced a little, so that it does not miss any.
const COMMAND_TIME: Duration = Duration::from_millis(500);
/// Presses that wait for this. More are dropped, nobody wants to see the meter
/// work through them for ages.
const MAX_WAITING: usize = 6;
/// Until the effect of a command must be visible, if others wait before it.
const EFFECT_TIME: Duration = Duration::from_secs(6);

pub struct VoltcraftVc650btDriver;

impl Driver for VoltcraftVc650btDriver {
    fn id(&self) -> &'static str {
        "voltcraft-vc650bt"
    }

    fn name(&self) -> &'static str {
        "Voltcraft VC650BT"
    }

    fn matches(&self, candidate: &Candidate) -> bool {
        match (&candidate.address, &candidate.usb) {
            (Address::Hid(_), Some(usb)) => (usb.vid, usb.pid) == USB_ID,
            // The simulator.
            (Address::Serial(_), None) => true,
            _ => false,
        }
    }

    /// Only listens.
    fn probe(&self, candidate: &Candidate) -> Result<Option<Arc<dyn Instrument>>, Error> {
        let mut line = Line {
            transport: open(&candidate.address)?,
            parser: Parser::default(),
        };
        let deadline = Instant::now() + PROBE_TIME;
        let mut good = 0;
        while Instant::now() < deadline {
            for message in line.read()? {
                let Message::Live(reading) = message else {
                    continue;
                };
                good += 1;
                if good >= PROBE_FRAMES {
                    return Ok(Some(Arc::new(Meter::start(line, reading))));
                }
            }
        }
        Ok(None)
    }
}

fn open(address: &Address) -> Result<Box<dyn Transport>, Error> {
    match address {
        Address::Serial(_) => address.open_serial(SerialSettings {
            baud: BAUD,
            dtr: true,
            rts: true,
            timeout: TIMEOUT,
        }),
        _ => address.open_cp2110(Cp2110Settings {
            baud: BAUD,
            // Without it, the meter can be heard but ignores all commands.
            parity: Parity::Even,
            timeout: TIMEOUT,
        }),
    }
}

struct Line {
    transport: Box<dyn Transport>,
    parser: Parser,
}

impl Line {
    /// Messages completed by the next chunk of data, none after a timeout.
    fn read(&mut self) -> std::io::Result<Vec<Message>> {
        let mut buffer = [0; 64];
        match self.transport.read(&mut buffer) {
            Ok(0) => Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                tracing::trace!("received {:02x?}", &buffer[..n]);
                Ok(self.parser.push(&buffer[..n]))
            }
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted
                ) =>
            {
                Ok(Vec::new())
            }
            Err(e) => Err(e),
        }
    }
}

/// The latest reading, also if it is the same as before.
#[derive(Clone, Copy)]
struct Frame {
    /// How many there have been.
    number: u64,
    reading: Reading,
}

/// A connected meter.
pub struct Meter {
    reading: watch::Receiver<Option<Reading>>,
    frames: watch::Receiver<Frame>,
    commands: SyncSender<Command>,
    stop: Arc<AtomicBool>,
}

impl Meter {
    fn start(line: Line, first: Reading) -> Self {
        let (publish, reading) = watch::channel(Some(first));
        let (publish_frame, frames) = watch::channel(Frame {
            number: 0,
            reading: first,
        });
        let (commands, waiting) = sync_channel(MAX_WAITING);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::spawn(move || {
            if let Err(e) = run(line, &publish, &publish_frame, &waiting, &stopped) {
                tracing::info!("VC650BT: {e}");
            }
        });
        Self {
            reading,
            frames,
            commands,
            stop,
        }
    }

    /// Wait for a reading that was measured after the call. The next one may
    /// have been on its way already, so it is the one after that.
    fn next_reading(&self, cancel: &Cancel) -> Result<Reading, ParameterError> {
        let start = self.frames.borrow().number;
        let next = cancel.wait_for(SILENCE, || {
            if !self.is_alive() {
                return Some(Err(ParameterError::Lost));
            }
            let frame = *self.frames.borrow();
            (frame.number >= start + 2).then_some(Ok(frame.reading))
        });
        match next {
            Err(ParameterError::Timeout) => Err(ParameterError::Failed(
                "the meter sends nothing, hold REL/PC until it beeps".into(),
            )),
            other => other?,
        }
    }

    /// What the meter shows. `None` while it does not transmit, because it is
    /// off or its USB interface is not activated.
    pub fn reading(&self) -> watch::Receiver<Option<Reading>> {
        self.reading.clone()
    }

    /// Whether it worked can only be seen from the following readings.
    pub fn send(&self, command: Command) {
        // Fails if too many are waiting, or the meter is gone.
        if self.commands.try_send(command).is_err() {
            tracing::debug!("VC650BT: {command:?} dropped");
        }
    }
}

fn run(
    mut line: Line,
    publish: &watch::Sender<Option<Reading>>,
    publish_frame: &watch::Sender<Frame>,
    commands: &Receiver<Command>,
    stop: &AtomicBool,
) -> std::io::Result<()> {
    let mut last_reading = Instant::now();
    let mut next_command = Instant::now();
    while !stop.load(Relaxed) {
        if Instant::now() >= next_command
            && let Ok(command) = commands.try_recv()
        {
            tracing::debug!("VC650BT: {command:?}");
            line.transport.write_all(&command.frame())?;
            next_command = Instant::now() + COMMAND_TIME;
        }

        let mut latest = None;
        for message in line.read()? {
            match message {
                Message::Live(reading) => {
                    latest = Some(reading);
                    publish_frame.send_modify(|frame| {
                        frame.number += 1;
                        frame.reading = reading;
                    });
                }
                Message::Result(0) => {}
                Message::Result(error) => tracing::warn!("VC650BT: command failed: {error}"),
                Message::Other(kind) => tracing::debug!("VC650BT: unexpected message {kind:#04x}"),
            }
        }
        if latest.is_some() {
            last_reading = Instant::now();
        } else if last_reading.elapsed() <= SILENCE {
            continue;
        }
        publish.send_if_modified(|shown| {
            let changed = *shown != latest;
            *shown = latest;
            changed
        });
    }
    Ok(())
}

impl Instrument for Meter {
    fn driver_id(&self) -> &'static str {
        VoltcraftVc650btDriver.id()
    }

    fn is_alive(&self) -> bool {
        // The thread owns the sender and ends on any I/O error.
        self.reading.has_changed().is_ok()
    }

    fn close(&self) {
        self.stop.store(true, Relaxed);
    }

    fn parameters(&self) -> Vec<Parameter> {
        let parameter = |name: &str, writable| Parameter {
            name: name.into(),
            unit: "",
            writable,
        };
        let values = VALUES.iter().map(|name| parameter(name, false));
        let switches = SWITCHES.iter().map(|switch| parameter(switch.name, true));
        values.chain(switches).collect()
    }

    fn read(&self, name: &str, cancel: &Cancel) -> Result<Value, ParameterError> {
        let switch = Switch::find(name);
        if switch.is_none() && !VALUES.contains(&name) {
            return Err(ParameterError::Unknown);
        }
        let reading = self.next_reading(cancel)?;
        if let Some(switch) = switch {
            return Ok(Value::Bool((switch.is_on)(&reading)));
        }
        match name {
            "function" => Ok(Value::Text(reading.function().name().into())),
            "unit" => Ok(Value::Text(reading.base_unit().into())),
            _ if reading.hold() => Err(ParameterError::Failed("the meter is in HOLD".into())),
            _ => reading.value().map(Value::Number).ok_or_else(|| {
                let shown = reading.main().trim();
                ParameterError::Failed(format!("the meter shows {shown:?}"))
            }),
        }
    }

    /// The keys toggle, so this first looks whether there is anything to do.
    fn set(&self, name: &str, value: &Value, cancel: &Cancel) -> Result<(), ParameterError> {
        let Some(switch) = Switch::find(name) else {
            return Err(if VALUES.contains(&name) {
                ParameterError::ReadOnly
            } else {
                ParameterError::Unknown
            });
        };
        let wanted = value.bool()?;
        if (switch.is_on)(&self.next_reading(cancel)?) == wanted {
            return Ok(());
        }
        let command = if wanted { switch.on } else { switch.off };
        if self.commands.try_send(command).is_err() {
            return Err(ParameterError::Failed("too many keys pressed".into()));
        }
        let deadline = Instant::now() + EFFECT_TIME;
        while (switch.is_on)(&self.next_reading(cancel)?) != wanted {
            if Instant::now() >= deadline {
                return Err(ParameterError::Timeout);
            }
        }
        Ok(())
    }
}

/// Parameters that are only shown.
const VALUES: [&str; 3] = ["reading", "unit", "function"];

/// Parameters that are switched with a key.
struct Switch {
    name: &'static str,
    is_on: fn(&Reading) -> bool,
    on: Command,
    off: Command,
}

static SWITCHES: [Switch; 3] = [
    Switch {
        name: "auto_range",
        is_on: |reading| !reading.manual(),
        on: Command::AutoRange,
        off: Command::Range,
    },
    Switch {
        name: "hold",
        is_on: Reading::hold,
        on: Command::Hold,
        off: Command::Hold,
    },
    Switch {
        name: "rel",
        is_on: Reading::rel,
        on: Command::Rel,
        off: Command::Rel,
    },
];

impl Switch {
    fn find(name: &str) -> Option<&'static Self> {
        SWITCHES.iter().find(|switch| switch.name == name)
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.close();
    }
}
