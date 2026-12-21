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

use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    terminal::{disable_raw_mode, enable_raw_mode},
};
use labman_core::{
    Cancel, DeviceEntry, DeviceState, Driver, InstrumentId, Manager, ParameterError, Value,
};
use labman_script::Host;
use tokio::sync::watch;

use crate::Connections;

/// For telling the instruments that we are leaving.
const CLOSE_TIME: Duration = Duration::from_secs(2);

const STOPPING: &str = "Stopping. Press Ctrl+C again to also abort what on_stop does.";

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
        message(STOPPING);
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

    fn wait_key(&self, text: &str, cancel: &Cancel) -> Result<String, ParameterError> {
        message(text);
        match read_key(cancel) {
            Ok(Some(key)) => Ok(key),
            Ok(None) => {
                // Unless a signal has already done the same.
                if !cancel.is_cancelled() {
                    message(STOPPING);
                    cancel.cancel();
                }
                Err(ParameterError::Cancelled)
            }
            Err(e) => Err(ParameterError::Failed(format!("cannot read a key: {e}"))),
        }
    }
}

/// While this exists, keys arrive without Enter. Ctrl+C is a key like others.
struct RawMode;

impl RawMode {
    fn enable() -> io::Result<Self> {
        enable_raw_mode().map(|()| Self)
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
    }
}

/// `None` for Ctrl+C or when cancelled.
fn read_key(cancel: &Cancel) -> io::Result<Option<String>> {
    let _raw = RawMode::enable()?;
    // Typed before the script has asked.
    while event::poll(Duration::ZERO)? {
        if is_interrupt(&event::read()?) {
            return Ok(None);
        }
    }
    while !cancel.is_cancelled() {
        if !event::poll(Duration::from_millis(20))? {
            continue;
        }
        let event = event::read()?;
        if is_interrupt(&event) {
            return Ok(None);
        }
        if let Event::Key(key) = event
            && let Some(name) = key_name(key)
        {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

fn is_interrupt(event: &Event) -> bool {
    matches!(event, Event::Key(key)
        if key.code == KeyCode::Char('c') && key.modifiers == KeyModifiers::CONTROL)
}

/// The same names as in the application.
fn key_name(key: KeyEvent) -> Option<String> {
    let others = KeyModifiers::all() - KeyModifiers::SHIFT;
    if key.kind != KeyEventKind::Press || key.modifiers.intersects(others) {
        return None;
    }
    let name = match key.code {
        KeyCode::Char(' ') => "Space",
        KeyCode::Char(c) => return Some(c.into()),
        KeyCode::F(n) => return Some(format!("F{n}")),
        KeyCode::Enter => "Enter",
        KeyCode::Esc => "Escape",
        KeyCode::Tab | KeyCode::BackTab => "Tab",
        KeyCode::Backspace => "Backspace",
        KeyCode::Delete => "Delete",
        KeyCode::Insert => "Insert",
        KeyCode::Left => "ArrowLeft",
        KeyCode::Right => "ArrowRight",
        KeyCode::Up => "ArrowUp",
        KeyCode::Down => "ArrowDown",
        KeyCode::Home => "Home",
        KeyCode::End => "End",
        KeyCode::PageUp => "PageUp",
        KeyCode::PageDown => "PageDown",
        _ => return None,
    };
    Some(name.into())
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
    fn keys_have_the_names_of_browsers() {
        let name = |code, modifiers| key_name(KeyEvent::new(code, modifiers));
        let plain = |code| name(code, KeyModifiers::NONE).unwrap();
        assert_eq!(plain(KeyCode::Char('a')), "a");
        assert_eq!(plain(KeyCode::Char(' ')), "Space");
        assert_eq!(plain(KeyCode::Up), "ArrowUp");
        assert_eq!(plain(KeyCode::F(5)), "F5");
        let shifted = name(KeyCode::Char('A'), KeyModifiers::SHIFT);
        assert_eq!(shifted.as_deref(), Some("A"));
        assert_eq!(name(KeyCode::Char('a'), KeyModifiers::CONTROL), None);
    }

    #[test]
    fn csv_quotes_only_if_needed() {
        let fields = ["1.5", "a b", "a,b", "say \"x\"", ""].map(String::from);
        assert_eq!(
            csv(fields.into_iter()),
            "1.5,a b,\"a,b\",\"say \"\"x\"\"\",\n"
        );
    }
}
