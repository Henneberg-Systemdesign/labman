// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

use std::{
    io::{ErrorKind, Read, Write},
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
    Address, Cancel, Candidate, Driver, Error, Instrument, Parameter, ParameterError,
    SerialSettings, Transport, Value,
};
use tokio::sync::watch;

use crate::protocol::{Quantity, Status, is_ka3005p, serial_number};

/// Winbond "Virtual Com Port", not specific to this supply.
const USB_ID: (u16, u16) = (0x0416, 0x5011);

const SERIAL: SerialSettings = SerialSettings {
    baud: 9600,
    dtr: true,
    rts: true,
    // Replies have no terminator. They are complete when nothing more arrives
    // for this long.
    timeout: Duration::from_millis(20),
};
const REPLY_TIME: Duration = Duration::from_millis(500);
/// Commands without reply are not acknowledged, and are lost or merged if the
/// next one follows too quickly.
const COMMAND_TIME: Duration = Duration::from_millis(60);
const MAX_FAILURES: u32 = 3;
/// Until a new setting has to be visible, if a script waits for it.
const CONFIRM_TIME: Duration = Duration::from_millis(500);
/// Until a request of a script is answered. A lost connection is noticed
/// earlier.
const REQUEST_TIME: Duration = Duration::from_secs(10);

pub struct KoradKa3005pDriver;

impl Driver for KoradKa3005pDriver {
    fn id(&self) -> &'static str {
        "korad-ka3005p"
    }

    fn name(&self) -> &'static str {
        "Korad KA3005P"
    }

    fn matches(&self, candidate: &Candidate) -> bool {
        matches!(candidate.address, Address::Serial(_))
            && candidate
                .usb
                .as_ref()
                .is_none_or(|usb| (usb.vid, usb.pid) == USB_ID)
    }

    /// Only asks for information, connecting does not change any setting.
    fn probe(&self, candidate: &Candidate) -> Result<Option<Arc<dyn Instrument>>, Error> {
        let mut line = Line(candidate.address.open_serial(SERIAL)?);
        let identification = line.query("*IDN?", 16)?;
        if !is_ka3005p(&identification) {
            return Ok(None);
        }
        let Some(state) = read_all(&mut line)? else {
            return Ok(None);
        };
        Ok(Some(Arc::new(Supply::start(
            line,
            state,
            serial_number(&identification),
        ))))
    }
}

struct Line(Box<dyn Transport>);

impl Line {
    fn command(&mut self, command: &str) -> std::io::Result<()> {
        tracing::debug!("KA3005P: {command}");
        self.0.write_all(command.as_bytes())?;
        thread::sleep(COMMAND_TIME);
        Ok(())
    }

    /// Returns whatever arrived in time, which may be less than `expected`.
    fn query(&mut self, query: &str, expected: usize) -> std::io::Result<Vec<u8>> {
        self.0.write_all(query.as_bytes())?;
        let deadline = Instant::now() + REPLY_TIME;
        let mut reply = Vec::new();
        let mut buffer = [0; 64];
        loop {
            match self.0.read(&mut buffer) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => reply.extend_from_slice(&buffer[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                    if reply.len() >= expected {
                        break;
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
            if Instant::now() > deadline {
                break;
            }
        }
        tracing::trace!("KA3005P: {query} {reply:02x?}");
        Ok(reply)
    }

    fn query_value(&mut self, query: &str, quantity: Quantity) -> std::io::Result<Option<u32>> {
        Ok(quantity.parse(&self.query(query, 5)?))
    }

    fn query_status(&mut self) -> std::io::Result<Option<Status>> {
        Ok(self.query("STATUS?", 1)?.first().copied().map(Status))
    }
}

fn read_all(line: &mut Line) -> std::io::Result<Option<State>> {
    let status = line.query_status()?;
    let measured_voltage = line.query_value("VOUT1?", Quantity::Voltage)?;
    let measured_current = line.query_value("IOUT1?", Quantity::Current)?;
    let voltage = line.query_value("VSET1?", Quantity::Voltage)?;
    let current = line.query_value("ISET1?", Quantity::Current)?;
    Ok((|| {
        Some(State {
            voltage: Some(voltage?),
            current: Some(current?),
            measured_voltage: measured_voltage?,
            measured_current: measured_current?,
            status: status?,
            ocp: None,
            ovp: None,
            memory: None,
        })
    })())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    /// Settings. `None` after recalling a memory, until they are read back.
    pub voltage: Option<u32>,
    pub current: Option<u32>,
    pub measured_voltage: u32,
    pub measured_current: u32,
    pub status: Status,
    /// Protections, as last switched by us. The supply does not tell.
    pub ocp: Option<bool>,
    pub ovp: Option<bool>,
    /// Memory that holds the current settings, if it was used by us.
    pub memory: Option<u8>,
}

impl State {
    pub fn setting(&self, quantity: Quantity) -> Option<u32> {
        match quantity {
            Quantity::Voltage => self.voltage,
            Quantity::Current => self.current,
        }
    }

    fn setting_mut(&mut self, quantity: Quantity) -> &mut Option<u32> {
        match quantity {
            Quantity::Voltage => &mut self.voltage,
            Quantity::Current => &mut self.current,
        }
    }
}

/// What the user wants and has not been sent yet. Later wishes replace earlier
/// ones, so turning the knob quickly does not build up a queue.
#[derive(Default, PartialEq)]
struct Requests {
    voltage: Option<u32>,
    current: Option<u32>,
    output: Option<bool>,
    ocp: Option<bool>,
    ovp: Option<bool>,
    beep: Option<bool>,
    recall: Option<u8>,
    save: Option<u8>,
}

impl Requests {
    fn setting_mut(&mut self, quantity: Quantity) -> &mut Option<u32> {
        match quantity {
            Quantity::Voltage => &mut self.voltage,
            Quantity::Current => &mut self.current,
        }
    }
}

/// Work for the thread that talks to the supply.
#[derive(Default)]
struct Pending {
    requests: Requests,
    /// Who waits for `requests` to be executed, and wants to know the error.
    waiting: Vec<Sender<Option<String>>>,
    /// Values to read as soon as possible, after `requests`.
    reads: Vec<(Poll, Sender<Option<u32>>)>,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.requests == Requests::default() && self.waiting.is_empty() && self.reads.is_empty()
    }
}

struct Shared {
    /// Also held while changing the settings in `state`, so that a value read
    /// from the supply cannot replace one that is about to be sent.
    pending: Mutex<Pending>,
    wake: Condvar,
    state: watch::Sender<State>,
    stop: AtomicBool,
    alive: AtomicBool,
}

impl Shared {
    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Nobody can wait for an answer any more.
    fn finish(&self) {
        let mut pending = self.pending();
        self.alive.store(false, Relaxed);
        *pending = Pending::default();
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        self.state.send_if_modified(|state| {
            let before = *state;
            change(state);
            *state != before
        });
    }
}

/// A connected power supply.
///
/// All methods return immediately. Except for the settings, [`State`] changes
/// only when the supply confirms.
pub struct Supply {
    shared: Arc<Shared>,
    serial: Option<String>,
}

impl Supply {
    fn start(line: Line, state: State, serial: Option<String>) -> Self {
        let shared = Arc::new(Shared {
            pending: Mutex::default(),
            wake: Condvar::new(),
            state: watch::Sender::new(state),
            stop: AtomicBool::new(false),
            alive: AtomicBool::new(true),
        });
        let worker = shared.clone();
        thread::spawn(move || {
            if let Err(e) = run(line, &worker) {
                tracing::info!("KA3005P: {e}");
            }
            worker.finish();
        });
        Self { shared, serial }
    }

    pub fn state(&self) -> watch::Receiver<State> {
        self.shared.state.subscribe()
    }

    /// Change a setting by a number of display digits' worth. Does nothing
    /// while the setting is not known.
    pub fn adjust(&self, quantity: Quantity, change: i32) {
        let mut pending = self.shared.pending();
        let Some(setting) = self.shared.state.borrow().setting(quantity) else {
            return;
        };
        let value = setting.saturating_add_signed(change).min(quantity.max());
        if value == setting {
            return;
        }
        self.change(&mut pending, quantity, value);
        self.shared.wake.notify_one();
    }

    fn change(&self, pending: &mut Pending, quantity: Quantity, value: u32) {
        *pending.requests.setting_mut(quantity) = Some(value);
        self.shared.update(|state| {
            *state.setting_mut(quantity) = Some(value);
            state.memory = None;
        });
    }

    /// Switching on is refused while the settings are not known.
    pub fn set_output(&self, on: bool) {
        let mut pending = self.shared.pending();
        if on && !self.settings_known() {
            return;
        }
        pending.requests.output = Some(on);
        self.shared.wake.notify_one();
    }

    /// Not for a moment after recalling a memory.
    fn settings_known(&self) -> bool {
        let state = *self.shared.state.borrow();
        state.voltage.is_some() && state.current.is_some()
    }

    pub fn set_ocp(&self, on: bool) {
        self.request(|r| r.ocp = Some(on));
    }

    pub fn set_ovp(&self, on: bool) {
        self.request(|r| r.ovp = Some(on));
    }

    pub fn set_beep(&self, on: bool) {
        self.request(|r| r.beep = Some(on));
    }

    /// Store the settings in memory 1 to 5.
    pub fn save(&self, memory: u8) {
        self.request(|r| r.save = Some(memory));
    }

    /// Load the settings from memory 1 to 5. Switches the output off, as the
    /// supply does when its own buttons are used.
    pub fn recall(&self, memory: u8) {
        let mut pending = self.shared.pending();
        for sender in pending.waiting.drain(..) {
            let _ = sender.send(Some("a memory was recalled".into()));
        }
        let requests = &mut pending.requests;
        requests.recall = Some(memory);
        requests.voltage = None;
        requests.current = None;
        requests.output = Some(false);
        self.shared.update(|state| {
            state.voltage = None;
            state.current = None;
            state.memory = None;
        });
        self.shared.wake.notify_one();
    }

    fn request(&self, change: impl FnOnce(&mut Requests)) {
        change(&mut self.shared.pending().requests);
        self.shared.wake.notify_one();
    }

    /// Hand over work whose result somebody waits for.
    fn submit<T>(
        &self,
        cancel: &Cancel,
        work: impl FnOnce(&mut Pending, Sender<T>) -> Result<(), ParameterError>,
    ) -> Result<T, ParameterError> {
        let (sender, receiver) = channel();
        let mut pending = self.shared.pending();
        if !self.shared.alive.load(Relaxed) {
            return Err(ParameterError::Lost);
        }
        work(&mut pending, sender)?;
        self.shared.wake.notify_one();
        drop(pending);
        cancel.receive(&receiver, REQUEST_TIME)
    }
}

impl Instrument for Supply {
    fn driver_id(&self) -> &'static str {
        KoradKa3005pDriver.id()
    }

    fn serial_number(&self) -> Option<String> {
        self.serial.clone()
    }

    fn is_alive(&self) -> bool {
        self.shared.alive.load(Relaxed)
    }

    /// The supply keeps its settings and its output, and after a few seconds
    /// its own buttons work again.
    fn close(&self) {
        self.shared.stop.store(true, Relaxed);
        self.shared.wake.notify_one();
    }

    fn parameters(&self) -> Vec<Parameter> {
        let parameter = |item: &Item| Parameter {
            name: item.name.into(),
            unit: item.unit,
            writable: item.writable,
        };
        ITEMS.iter().map(parameter).collect()
    }

    fn read(&self, name: &str, cancel: &Cancel) -> Result<Value, ParameterError> {
        let failed = |problem: &str| ParameterError::Failed(problem.into());
        let poll = match Item::find(name)?.source {
            Source::Poll(poll) => poll,
            Source::Protection(state) => {
                let on = state(&self.shared.state.borrow());
                return on.map(Value::Bool).ok_or_else(|| {
                    failed("the supply does not tell, it has to be set by the script first")
                });
            }
        };
        let reply = self.submit(cancel, |pending, sender| {
            pending.reads.push((poll, sender));
            Ok(())
        })?;
        let value = reply.ok_or_else(|| failed("the reply is not valid"))?;
        Ok(match (poll, name) {
            (Poll::Status, "output") => Value::Bool(Status(value as u8).output()),
            (Poll::Status, _) => Value::Bool(Status(value as u8).constant_current()),
            (Poll::Voltage | Poll::VoltageSetting, _) => {
                Value::Number(Quantity::Voltage.value(value))
            }
            (Poll::Current | Poll::CurrentSetting, _) => {
                Value::Number(Quantity::Current.value(value))
            }
        })
    }

    /// Later wishes of the user still replace this one.
    fn set(&self, name: &str, value: &Value, cancel: &Cancel) -> Result<(), ParameterError> {
        if !Item::find(name)?.writable {
            return Err(ParameterError::ReadOnly);
        }
        let error = self.submit(cancel, |pending, sender| {
            let known = || {
                let error = "a memory is just being recalled";
                let known = self.settings_known();
                known
                    .then_some(())
                    .ok_or(ParameterError::Failed(error.into()))
            };
            match name {
                "voltage" | "current" => {
                    let quantity = match name {
                        "voltage" => Quantity::Voltage,
                        _ => Quantity::Current,
                    };
                    let value = quantity.from_value(value.number()?)?;
                    known()?;
                    self.change(pending, quantity, value);
                }
                "output" => {
                    let on = value.bool()?;
                    if on {
                        known()?;
                    }
                    pending.requests.output = Some(on);
                }
                "ocp" => pending.requests.ocp = Some(value.bool()?),
                "ovp" => pending.requests.ovp = Some(value.bool()?),
                _ => return Err(ParameterError::Unknown),
            }
            pending.waiting.push(sender);
            Ok(())
        })?;
        error.map_or(Ok(()), |error| Err(ParameterError::Failed(error)))
    }
}

/// A [`Parameter`], named as for the HMP2020.
struct Item {
    name: &'static str,
    unit: &'static str,
    writable: bool,
    source: Source,
}

#[derive(Clone, Copy)]
enum Source {
    Poll(Poll),
    /// The supply does not tell.
    Protection(fn(&State) -> Option<bool>),
}

static ITEMS: [Item; 8] = [
    Item::new("output", "", true, Source::Poll(Poll::Status)),
    Item::new("voltage", "V", true, Source::Poll(Poll::VoltageSetting)),
    Item::new("current", "A", true, Source::Poll(Poll::CurrentSetting)),
    Item::new("ocp", "", true, Source::Protection(|state| state.ocp)),
    Item::new("ovp", "", true, Source::Protection(|state| state.ovp)),
    Item::new("voltage_measured", "V", false, Source::Poll(Poll::Voltage)),
    Item::new("current_measured", "A", false, Source::Poll(Poll::Current)),
    Item::new("constant_current", "", false, Source::Poll(Poll::Status)),
];

impl Item {
    const fn new(name: &'static str, unit: &'static str, writable: bool, source: Source) -> Self {
        Self {
            name,
            unit,
            writable,
            source,
        }
    }

    fn find(name: &str) -> Result<&'static Self, ParameterError> {
        let item = ITEMS.iter().find(|item| item.name == name);
        item.ok_or(ParameterError::Unknown)
    }
}

impl Drop for Supply {
    fn drop(&mut self) {
        self.close();
    }
}

fn run(mut line: Line, shared: &Shared) -> std::io::Result<()> {
    let mut failures = 0;
    for poll in [
        Poll::Status,
        Poll::Voltage,
        Poll::Current,
        Poll::VoltageSetting,
        Poll::CurrentSetting,
    ]
    .into_iter()
    .cycle()
    {
        // Before every single query, so that switching off takes effect quickly.
        loop {
            let pending = mem::take(&mut *shared.pending());
            if pending.is_empty() {
                break;
            }
            let Pending {
                requests,
                waiting,
                reads,
            } = pending;
            execute(&mut line, shared, &requests)?;
            if !waiting.is_empty() {
                let error = confirm(&mut line, &requests)?;
                for sender in waiting {
                    let _ = sender.send(error.clone());
                }
            }
            for (poll, sender) in reads {
                let _ = sender.send(poll.run(&mut line, shared)?);
            }
        }
        if shared.stop.load(Relaxed) {
            break;
        }
        if poll.run(&mut line, shared)?.is_some() {
            failures = 0;
        } else {
            failures += 1;
            if failures >= MAX_FAILURES {
                return Err(std::io::Error::new(ErrorKind::TimedOut, "no valid reply"));
            }
        }
        let pending = shared.pending();
        if pending.is_empty() && !shared.stop.load(Relaxed) {
            let _ = shared.wake.wait_timeout(pending, Duration::from_millis(10));
        }
    }
    Ok(())
}

fn execute(line: &mut Line, shared: &Shared, requests: &Requests) -> std::io::Result<()> {
    let flag = |on: bool| if on { '1' } else { '0' };
    // Off goes first, on goes last.
    if requests.output == Some(false) {
        line.command("OUT0")?;
    }
    for quantity in [Quantity::Voltage, Quantity::Current] {
        let value = match quantity {
            Quantity::Voltage => requests.voltage,
            Quantity::Current => requests.current,
        };
        if let Some(value) = value {
            line.command(&quantity.set_command(value))?;
        }
    }
    if let Some(on) = requests.ocp {
        line.command(&format!("OCP{}", flag(on)))?;
        shared.update(|state| state.ocp = Some(on));
    }
    if let Some(on) = requests.ovp {
        line.command(&format!("OVP{}", flag(on)))?;
        shared.update(|state| state.ovp = Some(on));
    }
    if let Some(on) = requests.beep {
        line.command(&format!("BEEP{}", flag(on)))?;
    }
    if let Some(memory) = requests.save {
        line.command(&format!("SAV{memory}"))?;
        shared.update(|state| state.memory = Some(memory));
    }
    if let Some(memory) = requests.recall {
        line.command(&format!("RCL{memory}"))?;
        thread::sleep(COMMAND_TIME);
        shared.update(|state| state.memory = Some(memory));
    }
    if requests.output == Some(true) {
        line.command("OUT1")?;
    }
    Ok(())
}

/// Commands are not acknowledged and may get lost, so this reads back what can
/// be read. Returns what is wrong.
fn confirm(line: &mut Line, requests: &Requests) -> std::io::Result<Option<String>> {
    let deadline = Instant::now() + CONFIRM_TIME;
    loop {
        let mut wrong = None;
        for (query, quantity, wanted) in [
            ("VSET1?", Quantity::Voltage, requests.voltage),
            ("ISET1?", Quantity::Current, requests.current),
        ] {
            if wanted.is_some() && line.query_value(query, quantity)? != wanted {
                wrong = Some("the supply has not accepted the setting");
            }
        }
        if let Some(wanted) = requests.output
            && line.query_status()?.map(Status::output) != Some(wanted)
        {
            wrong = Some(if wanted {
                "the output is not on, perhaps a protection has tripped"
            } else {
                "the output is still on"
            });
        }
        if wrong.is_none() || Instant::now() >= deadline {
            return Ok(wrong.map(Into::into));
        }
    }
}

#[derive(Clone, Copy)]
enum Poll {
    Status,
    Voltage,
    Current,
    VoltageSetting,
    CurrentSetting,
}

impl Poll {
    /// Returns `None` if there was no valid reply.
    fn run(self, line: &mut Line, shared: &Shared) -> std::io::Result<Option<u32>> {
        let (query, quantity) = match self {
            Poll::Status => {
                let status = line.query_status()?;
                if let Some(status) = status {
                    shared.update(|state| state.status = status);
                }
                return Ok(status.map(|status| status.0.into()));
            }
            Poll::Voltage => ("VOUT1?", Quantity::Voltage),
            Poll::Current => ("IOUT1?", Quantity::Current),
            Poll::VoltageSetting => ("VSET1?", Quantity::Voltage),
            Poll::CurrentSetting => ("ISET1?", Quantity::Current),
        };
        let Some(value) = line.query_value(query, quantity)? else {
            return Ok(None);
        };
        match self {
            Poll::Status => {}
            Poll::Voltage => shared.update(|state| state.measured_voltage = value),
            Poll::Current => shared.update(|state| state.measured_current = value),
            Poll::VoltageSetting | Poll::CurrentSetting => {
                let requests = &mut shared.pending().requests;
                if requests.recall.is_none() && requests.setting_mut(quantity).is_none() {
                    shared.update(|state| *state.setting_mut(quantity) = Some(value));
                }
            }
        }
        Ok(Some(value))
    }
}
