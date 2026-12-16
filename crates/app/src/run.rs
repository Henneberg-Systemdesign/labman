// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Runs a script in the terminal. Records go to the standard output as CSV,
//! everything else to the standard error output.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    io::{self, Write, stderr, stdin, stdout},
    path::Path,
    process::ExitCode,
    rc::Rc,
    sync::{
        Arc,
        mpsc::{RecvTimeoutError, channel},
    },
    thread,
    time::{Duration, Instant},
};

use labman_core::{
    Cancel, DeviceEntry, DeviceState, Driver, InstrumentId, Manager, ParameterError, Value,
};
use labman_script::Host;
use tokio::sync::watch;

use crate::Connections;

/// For telling the instruments that we are leaving.
const CLOSE_TIME: Duration = Duration::from_secs(2);

/// Panics must not keep a script from cleaning up, so this ignores that the
/// terminal may be gone.
fn message(text: &str) {
    let _ = writeln!(stderr(), "{text}");
}

pub fn run(path: &Path, drivers: Vec<Arc<dyn Driver>>, connections: Connections) -> ExitCode {
    let name = path.display();
    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(e) => {
            message(&format!("{name}: {e}"));
            return ExitCode::FAILURE;
        }
    };
    let cancel = Cancel::default();
    let signal = cancel.clone();
    let handler = ctrlc::set_handler(move || {
        message("Stopping. Press Ctrl+C again to also abort what on_stop does.");
        signal.cancel();
    });
    if let Err(e) = handler {
        // Without it, Ctrl+C would leave outputs switched on.
        message(&format!("Cannot handle Ctrl+C: {e}"));
        return ExitCode::FAILURE;
    }

    let terminal = Rc::new(Terminal {
        drivers,
        connections,
        managers: RefCell::default(),
        header: Cell::new(true),
    });
    let failures = labman_script::run(&source, terminal.clone(), &cancel);
    for failure in &failures {
        message(&format!("{name}: {failure}"));
    }
    terminal.close();
    if failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

struct Terminal {
    drivers: Vec<Arc<dyn Driver>>,
    connections: Connections,
    /// One for each driver that was asked for. Others must not probe, because
    /// this can disturb devices that the script has nothing to do with.
    managers: RefCell<HashMap<String, Manager>>,
    /// Still to be written.
    header: Cell<bool>,
}

impl Terminal {
    fn close(&self) {
        let managers = std::mem::take(&mut *self.managers.borrow_mut());
        let devices: Vec<_> = managers
            .values()
            .flat_map(|manager| manager.devices().borrow().clone())
            .collect();
        drop(managers);
        let deadline = Instant::now() + CLOSE_TIME;
        for device in devices {
            if let DeviceState::Ready(instrument) = device.state {
                while instrument.is_alive() && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }
}

impl Host for Terminal {
    fn devices(&self, driver: &str) -> Option<watch::Receiver<Vec<DeviceEntry>>> {
        let found = self.drivers.iter().find(|d| d.id() == driver)?;
        let mut managers = self.managers.borrow_mut();
        let manager = managers
            .entry(driver.into())
            .or_insert_with(|| Manager::start(vec![found.clone()], self.connections.sources()));
        Some(manager.devices())
    }

    fn names(&self) -> Vec<(String, InstrumentId)> {
        let names = self.connections.settings.names().iter();
        names.map(|n| (n.name.clone(), n.id.clone())).collect()
    }

    fn print(&self, text: &str) {
        message(text);
    }

    fn record(&self, row: &[(String, Value)]) -> Result<(), String> {
        let mut lines = String::new();
        if self.header.take() {
            lines += &csv(row.iter().map(|(name, _)| name.clone()));
        }
        lines += &csv(row.iter().map(|(_, value)| value.to_string()));
        let mut output = stdout().lock();
        // Nothing is lost if the script is killed later.
        output
            .write_all(lines.as_bytes())
            .and_then(|()| output.flush())
            .map_err(|e| format!("cannot write the record: {e}"))
    }

    fn prompt(&self, text: &str, cancel: &Cancel) -> Result<(), ParameterError> {
        message(&format!("{text} [Enter]"));
        let (sender, answer) = channel();
        // Reading cannot be interrupted. If the script is stopped, the process
        // ends and the thread with it.
        thread::spawn(move || {
            let _ = sender.send(stdin().read_line(&mut String::new()));
        });
        loop {
            match answer.recv_timeout(Duration::from_millis(20)) {
                Ok(result) => return confirmed(result),
                Err(RecvTimeoutError::Timeout) if cancel.is_cancelled() => {
                    return Err(ParameterError::Cancelled);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(ParameterError::Lost),
            }
        }
    }
}

/// Reading nothing at all means that there is nobody who could answer.
fn confirmed(read: io::Result<usize>) -> Result<(), ParameterError> {
    match read {
        Ok(0) => Err(ParameterError::Failed(
            "nobody can answer the prompt".into(),
        )),
        Ok(_) => Ok(()),
        Err(e) => Err(ParameterError::Failed(e.to_string())),
    }
}

/// One line.
pub fn csv(fields: impl Iterator<Item = String>) -> String {
    let fields: Vec<_> = fields
        .map(|field| {
            if field.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", field.replace('"', "\"\""))
            } else {
                field
            }
        })
        .collect();
    fields.join(",") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_quotes_only_if_needed() {
        let fields = ["1.5", "a b", "a,b", "say \"x\"", ""].map(String::from);
        assert_eq!(
            csv(fields.into_iter()),
            "1.5,a b,\"a,b\",\"say \"\"x\"\"\",\n"
        );
    }
}
