// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

use std::{
    io::ErrorKind,
    mem,
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use labman_core::{
    Address, Cancel, Candidate, Driver, Error, Instrument, Parameter, ParameterError, Value,
    scpi::{Scpi, parse_bool},
};
use tokio::sync::watch;

use crate::{
    parameter,
    protocol::{Command, State},
    screen::{Active, Dump, Screen},
};

/// Set in the interface menu of the oscilloscope, this is the default.
const PORT: u16 = 5025;
/// For connecting and for every reply. Autoset takes more than a second.
const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_FAILURES: u32 = 3;
/// Until a request of a script is answered. A lost connection is noticed
/// earlier.
const REQUEST_TIME: Duration = Duration::from_secs(10);
/// More than the queue of the oscilloscope should have.
const MAX_ERRORS: u32 = 100;
/// What screen dumps have to look like.
const DUMP_FORMAT: [(&str, &str); 2] = [("HCOP:LANG", "BMP"), ("HCOP:COL:SCH", "COL")];

pub struct RsHmo1202Driver;

impl Driver for RsHmo1202Driver {
    fn id(&self) -> &'static str {
        "rs-hmo1202"
    }

    fn name(&self) -> &'static str {
        "Rohde & Schwarz HMO1202"
    }

    fn matches(&self, candidate: &Candidate) -> bool {
        matches!(candidate.address, Address::Tcp(_))
    }

    fn network_port(&self) -> Option<u16> {
        Some(PORT)
    }

    /// Connecting does not change any setting.
    fn probe(&self, candidate: &Candidate) -> Result<Option<Arc<dyn Instrument>>, Error> {
        let mut scpi = Scpi::new("HMO1202", candidate.address.open_tcp(TIMEOUT)?);
        let serial = match scpi.identify()? {
            Some(id) if id.model == "HMO1202" => {
                tracing::info!("HMO1202: serial number {}, {}", id.serial, id.firmware);
                id.serial
            }
            _ => return Ok(None),
        };
        let Some(state) = State::parse(&scpi.query(&State::query())?) else {
            return Ok(None);
        };
        Ok(Some(Arc::new(Scope::start(scpi, state, serial))))
    }
}

/// A script often has another request after the last one, which then does not
/// have to wait for a picture of the screen.
const NEXT_REQUEST_TIME: Duration = Duration::from_millis(20);
/// Scripts must not keep the picture from being updated for longer.
const SCRIPT_TIME: Duration = Duration::from_millis(300);

/// Something to do for somebody who waits for the result.
enum Work {
    Ask(String, Sender<String>),
    /// Returns what the oscilloscope complains about.
    Tell(Command, Sender<Option<String>>),
    /// Type of the measurement for a channel. Returns whether this is a change.
    SelectMeasurement(usize, &'static str, Sender<Result<bool, String>>),
}

struct Shared {
    /// What the user wants and has not been sent yet. Also held while changing
    /// `state` and `screen`, so that what is read from the oscilloscope cannot
    /// replace something that is about to be sent.
    commands: Mutex<Vec<Command>>,
    wake: Condvar,
    /// Done after `commands`.
    work: Mutex<Vec<Work>>,
    work_added: Condvar,
    state: watch::Sender<State>,
    screen: watch::Sender<Screen>,
    stop: AtomicBool,
    alive: AtomicBool,
}

impl Shared {
    fn commands(&self) -> MutexGuard<'_, Vec<Command>> {
        self.commands.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn work(&self) -> MutexGuard<'_, Vec<Work>> {
        self.work.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Nobody can wait for an answer any more.
    fn finish(&self) {
        let mut work = self.work();
        self.alive.store(false, Relaxed);
        work.clear();
    }
}

fn update<T: PartialEq>(sender: &watch::Sender<T>, new: T) {
    sender.send_if_modified(|old| {
        let changed = *old != new;
        *old = new;
        changed
    });
}

/// A connected oscilloscope. All methods return immediately.
pub struct Scope {
    shared: Arc<Shared>,
    serial: String,
}

impl Scope {
    fn start(scpi: Scpi, state: State, serial: String) -> Self {
        let shared = Arc::new(Shared {
            commands: Mutex::default(),
            wake: Condvar::new(),
            work: Mutex::default(),
            work_added: Condvar::new(),
            state: watch::Sender::new(state),
            screen: watch::Sender::new(Screen::default()),
            stop: AtomicBool::new(false),
            alive: AtomicBool::new(true),
        });
        let worker = shared.clone();
        thread::spawn(move || {
            if let Err(e) = run(scpi, &worker) {
                tracing::info!("HMO1202: {e}");
            }
            worker.finish();
        });
        Self { shared, serial }
    }

    /// Changed settings are included before the oscilloscope has confirmed
    /// them.
    pub fn state(&self) -> watch::Receiver<State> {
        self.shared.state.subscribe()
    }

    pub fn screen(&self) -> watch::Receiver<Screen> {
        self.shared.screen.subscribe()
    }

    /// A later value of a setting replaces one that has not been sent yet, so
    /// turning a knob quickly does not build up a queue. `active` is what the
    /// vertical controls refer to from now on.
    pub fn send(&self, new: Vec<Command>, active: Active) {
        let mut commands = self.shared.commands();
        self.shared.screen.send_if_modified(|screen| {
            let changed = screen.active != active;
            screen.active = active;
            changed
        });
        if new.is_empty() {
            return;
        }
        self.shared.state.send_modify(|state| {
            for command in &new {
                if let Some(value) = &command.value {
                    state.set(&command.header, value);
                }
            }
        });
        for command in new {
            if command.value.is_some() {
                // Its place is at the end, since the order matters for
                // switching channels on.
                commands.retain(|c| c.header != command.header);
            }
            commands.push(command);
        }
        self.shared.wake.notify_one();
    }

    /// Returns the reply to one query.
    pub(crate) fn ask(&self, query: String, cancel: &Cancel) -> Result<String, ParameterError> {
        self.submit(cancel, |sender| Work::Ask(query, sender))
    }

    pub(crate) fn tell(&self, command: Command, cancel: &Cancel) -> Result<(), ParameterError> {
        let error = self.submit(cancel, |sender| Work::Tell(command, sender))?;
        error.map_or(Ok(()), |error| Err(ParameterError::Failed(error)))
    }

    /// Returns whether something else was measured for this channel before.
    pub(crate) fn select_measurement(
        &self,
        channel: usize,
        kind: &'static str,
        cancel: &Cancel,
    ) -> Result<bool, ParameterError> {
        let work = |sender| Work::SelectMeasurement(channel, kind, sender);
        self.submit(cancel, work)?.map_err(ParameterError::Failed)
    }

    fn submit<T>(
        &self,
        cancel: &Cancel,
        work: impl FnOnce(Sender<T>) -> Work,
    ) -> Result<T, ParameterError> {
        let (sender, receiver) = channel();
        let mut waiting = self.shared.work();
        if !self.shared.alive.load(Relaxed) {
            return Err(ParameterError::Lost);
        }
        waiting.push(work(sender));
        drop(waiting);
        // It waits for one of these, and only for a short time.
        self.shared.work_added.notify_one();
        self.shared.wake.notify_one();
        cancel.receive(&receiver, REQUEST_TIME)
    }
}

impl Instrument for Scope {
    fn driver_id(&self) -> &'static str {
        RsHmo1202Driver.id()
    }

    fn serial_number(&self) -> Option<String> {
        Some(self.serial.clone())
    }

    fn is_alive(&self) -> bool {
        self.shared.alive.load(Relaxed)
    }

    /// The oscilloscope keeps its settings and goes on.
    fn close(&self) {
        self.shared.stop.store(true, Relaxed);
        self.shared.wake.notify_one();
    }

    fn parameters(&self) -> Vec<Parameter> {
        parameter::list()
    }

    /// Measurements are those of the latest acquisition, which may have been
    /// before the call. The oscilloscope does not tell.
    fn read(&self, name: &str, cancel: &Cancel) -> Result<Value, ParameterError> {
        parameter::read(self, name, cancel)
    }

    fn set(&self, name: &str, value: &Value, cancel: &Cancel) -> Result<(), ParameterError> {
        parameter::set(self, name, value, cancel)
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        self.close();
    }
}

fn run(mut scpi: Scpi, shared: &Shared) -> std::io::Result<()> {
    // The format is also used for saving to a USB stick, so it is put back.
    let mut restore = Vec::new();
    for (header, value) in DUMP_FORMAT {
        let before = scpi.query(&format!("{header}?"))?;
        if before != value {
            execute(&mut scpi, &[Command::set(header, value)])?;
            restore.push(Command::set(header, before));
        }
    }

    let mut borrowed = [false; parameter::CHANNELS];
    let mut failures = 0;
    for poll in [poll_state, poll_screen].into_iter().cycle() {
        let script_end = Instant::now() + SCRIPT_TIME;
        loop {
            let commands = mem::take(&mut *shared.commands());
            execute(&mut scpi, &commands)?;
            // Taken before doing it, since others may wait for the lock.
            let work = mem::take(&mut *shared.work());
            if commands.is_empty() && work.is_empty() {
                break;
            }
            let for_script = !work.is_empty();
            for work in work {
                match work {
                    Work::Ask(query, sender) => {
                        let _ = sender.send(scpi.query(&query)?);
                    }
                    Work::Tell(command, sender) => {
                        let _ = sender.send(execute(&mut scpi, &[command])?);
                    }
                    Work::SelectMeasurement(channel, kind, sender) => {
                        let first = !mem::replace(&mut borrowed[channel - 1], true);
                        let (result, before) = select_measurement(&mut scpi, channel, kind)?;
                        if first {
                            restore.extend(before);
                        }
                        let _ = sender.send(result);
                    }
                }
            }
            if for_script {
                if Instant::now() >= script_end {
                    break;
                }
                let work = shared.work();
                let _ = shared
                    .work_added
                    .wait_timeout_while(work, NEXT_REQUEST_TIME, |work| work.is_empty());
            }
        }
        if shared.stop.load(Relaxed) {
            break;
        }
        if poll(&mut scpi, shared)? {
            failures = 0;
        } else {
            failures += 1;
            if failures >= MAX_FAILURES {
                return Err(ErrorKind::InvalidData.into());
            }
        }
        let commands = shared.commands();
        if commands.is_empty() && !shared.stop.load(Relaxed) {
            let _ = shared
                .wake
                .wait_timeout(commands, Duration::from_millis(10));
        }
    }
    execute(&mut scpi, &restore)?;
    Ok(())
}

/// Returns whether this was a change, and what puts back the settings from
/// before.
fn select_measurement(
    scpi: &mut Scpi,
    channel: usize,
    kind: &'static str,
) -> std::io::Result<(Result<bool, String>, Vec<Command>)> {
    let place = parameter::place(channel);
    let [source, main, enable] = ["SOUR", "MAIN", "ENAB"].map(|name| format!("{place}:{name}"));
    let reply = scpi.query(&format!("{source}?;:{main}?;:{enable}?"))?;
    let values: Vec<_> = reply.split(';').map(str::trim).collect();
    let [old_source, old_kind, old_enable] = values[..] else {
        let error = format!("the oscilloscope returned {reply:?}");
        return Ok((Err(error), Vec::new()));
    };
    let mut before = vec![Command::set(&source, old_source)];
    // This is the value after a reset, but it cannot be set.
    if old_kind != "NONE" {
        before.push(Command::set(&main, old_kind));
    }
    before.push(Command::set(&enable, old_enable));

    // The second source only matters for delay and phase.
    let wanted = format!("CH{channel}");
    let same_source = old_source.split(',').next() == Some(wanted.as_str());
    if same_source && old_kind == kind && parse_bool(old_enable) == Some(true) {
        return Ok((Ok(false), before));
    }
    let commands = [
        Command::set(&source, wanted),
        Command::set(&main, kind),
        Command::set(&enable, "1"),
    ];
    let error = execute(scpi, &commands)?;
    Ok((error.map_or(Ok(true), Err), before))
}

/// All in one line, because the oscilloscope loses commands that arrive while
/// it is still busy with an earlier line.
///
/// Returns the first thing the oscilloscope complains about.
fn execute(scpi: &mut Scpi, commands: &[Command]) -> std::io::Result<Option<String>> {
    if commands.is_empty() {
        return Ok(None);
    }
    let line: Vec<_> = commands.iter().map(Command::text).collect();
    scpi.send(&line.join(";:"))?;
    // Turning a knob beyond its limit, for example, is an error. The setting
    // that is read afterwards shows what has become of it.
    let mut first = None;
    for _ in 0..MAX_ERRORS {
        match scpi.next_error()? {
            Some(error) => {
                tracing::info!("HMO1202: {error}");
                first.get_or_insert(error);
            }
            None => return Ok(first),
        }
    }
    Err(ErrorKind::InvalidData.into())
}

/// Returns whether the reply was valid, like [`poll_screen`].
fn poll_state(scpi: &mut Scpi, shared: &Shared) -> std::io::Result<bool> {
    let reply = scpi.query(&State::query())?;
    let Some(state) = State::parse(&reply) else {
        tracing::warn!("HMO1202: unexpected state {reply:?}");
        return Ok(false);
    };
    let commands = shared.commands();
    if commands.is_empty() {
        update(&shared.state, state);
    }
    Ok(true)
}

fn poll_screen(scpi: &mut Scpi, shared: &Shared) -> std::io::Result<bool> {
    let Some(dump) = Dump::parse(scpi.query_block("HCOP:DATA?")?) else {
        tracing::warn!("HMO1202: unexpected format of the screen dump");
        return Ok(false);
    };
    let url = dump.url();
    let commands = shared.commands();
    let before = shared.screen.borrow().active;
    // The user may just have selected another channel.
    let shown = dump.active.filter(|_| commands.is_empty());
    let screen = Screen {
        url,
        active: shown.unwrap_or(before),
        short_menu: dump.active.is_some(),
    };
    update(&shared.screen, screen);
    Ok(true)
}
