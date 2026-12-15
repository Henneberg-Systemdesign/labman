// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

use std::{
    io::ErrorKind,
    mem,
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::Duration,
};

use labman_core::{
    Address, Cancel, Candidate, Driver, Error, Instrument, Parameter, ParameterError, Value,
    scpi::{Scpi, parse_bool},
};
use tokio::sync::watch;

use crate::protocol::{CHANNELS, Condition, Quantity};

/// Set in the interface menu of the supply, this is the default.
const PORT: u16 = 5025;
/// For connecting and for every reply. Normally it takes 10 ms.
const TIMEOUT: Duration = Duration::from_secs(2);
const MAX_FAILURES: u32 = 3;
/// More than the queue of the supply should have.
const MAX_ERRORS: u32 = 100;
/// Until a request of a script is answered. A lost connection is noticed
/// earlier.
const REQUEST_TIME: Duration = Duration::from_secs(10);

pub struct RsHmp2020Driver;

impl Driver for RsHmp2020Driver {
    fn id(&self) -> &'static str {
        "rs-hmp2020"
    }

    fn name(&self) -> &'static str {
        "Rohde & Schwarz HMP2020"
    }

    fn matches(&self, candidate: &Candidate) -> bool {
        matches!(candidate.address, Address::Tcp(_))
    }

    fn network_port(&self) -> Option<u16> {
        Some(PORT)
    }

    /// Connecting does not change any setting.
    fn probe(&self, candidate: &Candidate) -> Result<Option<Arc<dyn Instrument>>, Error> {
        let mut scpi = Scpi::new("HMP2020", candidate.address.open_tcp(TIMEOUT)?);
        // The manufacturer used to be called HAMEG.
        let serial = match scpi.identify()? {
            Some(id) if id.model == "HMP2020" => {
                tracing::info!("HMP2020: serial number {}, {}", id.serial, id.firmware);
                id.serial
            }
            _ => return Ok(None),
        };
        // Keep the keys of the supply working.
        scpi.send("SYST:MIX")?;
        let Some(state) = read_all(&mut scpi)? else {
            return Ok(None);
        };
        Ok(Some(Arc::new(Supply::start(scpi, state, serial))))
    }
}

/// Channels are numbered from 0 here. The keys of the supply work at the same
/// time, so every single access has to say which channel it means.
fn on_channel(channel: usize, command: &str) -> String {
    format!("INST:NSEL {}\n{command}", channel + 1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Channel {
    pub voltage: u32,
    pub current: u32,
    pub measured_voltage: u32,
    pub measured_current: u32,
    /// Takes part when the output is switched on.
    pub selected: bool,
    pub fuse: bool,
    pub condition: Condition,
    pub min_current: u32,
    pub max_current: u32,
    pub max_voltage: u32,
}

impl Channel {
    pub fn setting(&self, quantity: Quantity) -> u32 {
        match quantity {
            Quantity::Voltage => self.voltage,
            Quantity::Current => self.current,
        }
    }

    fn setting_mut(&mut self, quantity: Quantity) -> &mut u32 {
        match quantity {
            Quantity::Voltage => &mut self.voltage,
            Quantity::Current => &mut self.current,
        }
    }

    fn limits(&self, quantity: Quantity) -> (u32, u32) {
        match quantity {
            Quantity::Voltage => (0, self.max_voltage),
            Quantity::Current => (self.min_current, self.max_current),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct State {
    pub channels: [Channel; CHANNELS],
    /// Of all selected channels.
    pub output: bool,
}

fn read_all(scpi: &mut Scpi) -> std::io::Result<Option<State>> {
    let mut state = State::default();
    for (index, channel) in state.channels.iter_mut().enumerate() {
        for (query, quantity, value) in [
            ("VOLT? MAX", Quantity::Voltage, &mut channel.max_voltage),
            ("CURR? MAX", Quantity::Current, &mut channel.max_current),
            ("CURR? MIN", Quantity::Current, &mut channel.min_current),
        ] {
            match quantity.parse(&scpi.query(&on_channel(index, query))?) {
                Some(limit) => *value = limit,
                None => return Ok(None),
            }
        }
    }
    for poll in Poll::all() {
        let reply = scpi.query(&poll.query())?;
        let Some(change) = poll.parse(&reply) else {
            return Ok(None);
        };
        change.apply(&mut state);
    }
    Ok(Some(state))
}

/// What the user wants and has not been sent yet. Later wishes replace earlier
/// ones, so turning the knob quickly does not build up a queue.
#[derive(Default, Clone, Copy, PartialEq)]
struct Requests {
    channels: [ChannelRequests; CHANNELS],
    output: Option<bool>,
}

#[derive(Default, Clone, Copy, PartialEq)]
struct ChannelRequests {
    voltage: Option<u32>,
    current: Option<u32>,
    selected: Option<bool>,
    fuse: Option<bool>,
}

impl ChannelRequests {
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

/// A connected power supply. Channels are 0 and 1.
///
/// All methods return immediately. Except for voltage and current settings,
/// [`State`] changes only when the supply confirms.
pub struct Supply {
    shared: Arc<Shared>,
    serial: String,
}

impl Supply {
    fn start(scpi: Scpi, state: State, serial: String) -> Self {
        let shared = Arc::new(Shared {
            pending: Mutex::default(),
            wake: Condvar::new(),
            state: watch::Sender::new(state),
            stop: AtomicBool::new(false),
            alive: AtomicBool::new(true),
        });
        let worker = shared.clone();
        thread::spawn(move || {
            if let Err(e) = run(scpi, &worker) {
                tracing::info!("HMP2020: {e}");
            }
            worker.finish();
        });
        Self { shared, serial }
    }

    pub fn state(&self) -> watch::Receiver<State> {
        self.shared.state.subscribe()
    }

    /// Change a setting, in the resolution of `quantity`.
    pub fn adjust(&self, channel: usize, quantity: Quantity, change: i32) {
        let mut pending = self.shared.pending();
        let now = self.shared.state.borrow().channels[channel];
        let setting = now.setting(quantity);
        let (min, max) = now.limits(quantity);
        let value = setting.saturating_add_signed(change).min(max).max(min);
        if value != setting {
            self.change(&mut pending, channel, quantity, value);
            self.shared.wake.notify_one();
        }
    }

    fn change(&self, pending: &mut Pending, channel: usize, quantity: Quantity, value: u32) {
        *pending.requests.channels[channel].setting_mut(quantity) = Some(value);
        self.shared
            .update(|state| *state.channels[channel].setting_mut(quantity) = value);
    }

    /// Switch all selected channels.
    pub fn set_output(&self, on: bool) {
        self.request(|r| r.output = Some(on));
    }

    /// Takes effect immediately if the output is on. The supply deselects a
    /// channel when a protection trips, and selecting it resets that.
    pub fn set_selected(&self, channel: usize, on: bool) {
        self.request(|r| r.channels[channel].selected = Some(on));
    }

    /// Whether the channel switches off when it reaches the current limit.
    pub fn set_fuse(&self, channel: usize, on: bool) {
        self.request(|r| r.channels[channel].fuse = Some(on));
    }

    fn request(&self, change: impl FnOnce(&mut Requests)) {
        change(&mut self.shared.pending().requests);
        self.shared.wake.notify_one();
    }

    /// Hand over work whose result somebody waits for.
    fn submit<T>(
        &self,
        work: impl FnOnce(&mut Pending, Sender<T>) -> Result<(), ParameterError>,
    ) -> Result<Receiver<T>, ParameterError> {
        let (sender, receiver) = channel();
        let mut pending = self.shared.pending();
        if !self.shared.alive.load(Relaxed) {
            return Err(ParameterError::Lost);
        }
        work(&mut pending, sender)?;
        self.shared.wake.notify_one();
        Ok(receiver)
    }
}

impl Instrument for Supply {
    fn driver_id(&self) -> &'static str {
        RsHmp2020Driver.id()
    }

    fn serial_number(&self) -> Option<String> {
        Some(self.serial.clone())
    }

    fn is_alive(&self) -> bool {
        self.shared.alive.load(Relaxed)
    }

    /// The supply keeps its settings and its output.
    fn close(&self) {
        self.shared.stop.store(true, Relaxed);
        self.shared.wake.notify_one();
    }

    fn parameters(&self) -> Vec<Parameter> {
        let parameter = |name: String, item: &Item| Parameter {
            name,
            unit: item.unit,
            writable: item.writable,
        };
        let of_channel = |channel| {
            ITEMS
                .iter()
                .map(move |item| parameter(format!("ch{}.{}", channel + 1, item.name), item))
        };
        std::iter::once(parameter(OUTPUT.name.into(), &OUTPUT))
            .chain((0..CHANNELS).flat_map(of_channel))
            .collect()
    }

    fn read(&self, name: &str, cancel: &Cancel) -> Result<Value, ParameterError> {
        let (item, channel) = Item::find(name).ok_or(ParameterError::Unknown)?;
        let reply = self.submit(|pending, sender| {
            pending.reads.push(((item.poll)(channel), sender));
            Ok(())
        })?;
        match cancel.receive(&reply, REQUEST_TIME)? {
            Some(value) => Ok((item.value)(value)),
            None => Err(ParameterError::Failed("the reply is not valid".into())),
        }
    }

    /// Later wishes of the user still replace this one.
    fn set(&self, name: &str, value: &Value, cancel: &Cancel) -> Result<(), ParameterError> {
        let (item, channel) = Item::find(name).ok_or(ParameterError::Unknown)?;
        let result = self.submit(|pending, sender| {
            let requests = &mut pending.requests;
            match (item.poll)(channel) {
                Poll::Output => requests.output = Some(value.bool()?),
                Poll::Selected(_) => requests.channels[channel].selected = Some(value.bool()?),
                Poll::Fuse(_) => requests.channels[channel].fuse = Some(value.bool()?),
                Poll::Setting(_, quantity) => {
                    let limits = self.shared.state.borrow().channels[channel].limits(quantity);
                    let value = quantity.within(value.number()?, limits)?;
                    self.change(pending, channel, quantity, value);
                }
                Poll::Measured(..) | Poll::Condition(_) => return Err(ParameterError::ReadOnly),
            }
            pending.waiting.push(sender);
            Ok(())
        })?;
        match cancel.receive(&result, REQUEST_TIME)? {
            None => Ok(()),
            Some(error) => Err(ParameterError::Failed(error)),
        }
    }
}

/// A [`Parameter`], for channels without the name of the channel.
struct Item {
    name: &'static str,
    unit: &'static str,
    writable: bool,
    poll: fn(usize) -> Poll,
    value: fn(u32) -> Value,
}

const OUTPUT: Item = Item::switch("output", |_| Poll::Output);

const ITEMS: [Item; 9] = [
    Item::setting(
        "voltage",
        "V",
        |c| Poll::Setting(c, Quantity::Voltage),
        volts,
    ),
    Item::setting(
        "current",
        "A",
        |c| Poll::Setting(c, Quantity::Current),
        amps,
    ),
    Item::switch("selected", Poll::Selected),
    Item::switch("fuse", Poll::Fuse),
    Item::measured(
        "voltage_measured",
        "V",
        |c| Poll::Measured(c, Quantity::Voltage),
        volts,
    ),
    Item::measured(
        "current_measured",
        "A",
        |c| Poll::Measured(c, Quantity::Current),
        amps,
    ),
    Item::measured("constant_current", "", Poll::Condition, |v| {
        Value::Bool(Condition(v as u16).constant_current())
    }),
    Item::measured("fuse_tripped", "", Poll::Condition, |v| {
        Value::Bool(Condition(v as u16).fuse_tripped())
    }),
    Item::measured("ovp_tripped", "", Poll::Condition, |v| {
        Value::Bool(Condition(v as u16).ovp_tripped())
    }),
];

fn volts(value: u32) -> Value {
    Value::Number(Quantity::Voltage.value(value))
}

fn amps(value: u32) -> Value {
    Value::Number(Quantity::Current.value(value))
}

impl Item {
    const fn setting(
        name: &'static str,
        unit: &'static str,
        poll: fn(usize) -> Poll,
        value: fn(u32) -> Value,
    ) -> Self {
        Self {
            name,
            unit,
            writable: true,
            poll,
            value,
        }
    }

    const fn measured(
        name: &'static str,
        unit: &'static str,
        poll: fn(usize) -> Poll,
        value: fn(u32) -> Value,
    ) -> Self {
        Self {
            writable: false,
            ..Self::setting(name, unit, poll, value)
        }
    }

    const fn switch(name: &'static str, poll: fn(usize) -> Poll) -> Self {
        Self::setting(name, "", poll, |v| Value::Bool(v != 0))
    }

    /// Also returns the channel.
    fn find(name: &str) -> Option<(&'static Self, usize)> {
        static ALL: [Item; 9] = ITEMS;
        static OF_SUPPLY: Item = OUTPUT;
        if name == OF_SUPPLY.name {
            return Some((&OF_SUPPLY, 0));
        }
        let (channel, name) = name.split_once('.')?;
        let channel = (0..CHANNELS).find(|c| channel == format!("ch{}", c + 1))?;
        Some((ALL.iter().find(|item| item.name == name)?, channel))
    }
}

impl Drop for Supply {
    fn drop(&mut self) {
        self.close();
    }
}

fn run(mut scpi: Scpi, shared: &Shared) -> std::io::Result<()> {
    // Errors from before are not ours.
    take_errors(&mut scpi)?;
    let mut failures = 0;
    for poll in Poll::all().cycle() {
        // Before every single query, so that switching off takes effect quickly.
        let Pending {
            requests,
            waiting,
            reads,
        } = mem::take(&mut *shared.pending());
        if requests != Requests::default() {
            let error = execute(&mut scpi, requests)?;
            for sender in waiting {
                let _ = sender.send(error.clone());
            }
        }
        for (poll, sender) in reads {
            let _ = sender.send(read(&mut scpi, shared, poll)?);
        }
        if shared.stop.load(Relaxed) {
            break;
        }
        if read(&mut scpi, shared, poll)?.is_some() {
            failures = 0;
        } else {
            failures += 1;
            if failures >= MAX_FAILURES {
                return Err(ErrorKind::InvalidData.into());
            }
        }
        let pending = shared.pending();
        if pending.is_empty() && !shared.stop.load(Relaxed) {
            let _ = shared.wake.wait_timeout(pending, Duration::from_millis(10));
        }
    }
    scpi.send("SYST:LOC")
}

/// Returns `None` if the reply is not valid.
fn read(scpi: &mut Scpi, shared: &Shared, poll: Poll) -> std::io::Result<Option<u32>> {
    let reply = scpi.query(&poll.query())?;
    let Some(change) = poll.parse(&reply) else {
        tracing::warn!("HMP2020: {:?} returned {reply:?}", poll.query());
        return Ok(None);
    };
    let pending = shared.pending();
    if !change.outdated(&pending.requests) {
        shared.update(|state| change.apply(state));
    }
    Ok(Some(change.value))
}

/// Empties the queue and returns the first error.
fn take_errors(scpi: &mut Scpi) -> std::io::Result<Option<String>> {
    let mut first = None;
    for _ in 0..MAX_ERRORS {
        match scpi.next_error()? {
            Some(error) => {
                tracing::warn!("HMP2020: {error}");
                first.get_or_insert(error);
            }
            None => return Ok(first),
        }
    }
    Err(ErrorKind::InvalidData.into())
}

/// Returns what the supply complains about.
fn execute(scpi: &mut Scpi, requests: Requests) -> std::io::Result<Option<String>> {
    // Off goes first, on goes last.
    if requests.output == Some(false) {
        scpi.send("OUTP:GEN 0")?;
    }
    for (index, channel) in requests.channels.iter().enumerate() {
        if channel.selected == Some(false) {
            scpi.send(&on_channel(index, "OUTP:SEL 0"))?;
        }
    }
    for (index, channel) in requests.channels.iter().enumerate() {
        if let Some(voltage) = channel.voltage {
            scpi.send(&on_channel(index, &Quantity::Voltage.command(voltage)))?;
        }
        if let Some(current) = channel.current {
            scpi.send(&on_channel(index, &Quantity::Current.command(current)))?;
        }
        if let Some(on) = channel.fuse {
            scpi.send(&on_channel(index, &format!("FUSE {}", u8::from(on))))?;
        }
    }
    for (index, channel) in requests.channels.iter().enumerate() {
        if channel.selected == Some(true) {
            scpi.send(&on_channel(index, "OUTP:SEL 1"))?;
        }
    }
    if requests.output == Some(true) {
        scpi.send("OUTP:GEN 1")?;
    }
    take_errors(scpi)
}

#[derive(Clone, Copy)]
enum Poll {
    Output,
    Condition(usize),
    Measured(usize, Quantity),
    Setting(usize, Quantity),
    Selected(usize),
    Fuse(usize),
}

impl Poll {
    fn all() -> impl Iterator<Item = Self> + Clone {
        use Quantity::*;
        let of_channel = |channel| {
            [
                Poll::Condition(channel),
                Poll::Measured(channel, Voltage),
                Poll::Measured(channel, Current),
                Poll::Selected(channel),
                Poll::Setting(channel, Voltage),
                Poll::Setting(channel, Current),
                Poll::Fuse(channel),
            ]
        };
        std::iter::once(Poll::Output).chain((0..CHANNELS).flat_map(of_channel))
    }

    fn query(self) -> String {
        use Quantity::*;
        match self {
            Poll::Output => "OUTP:GEN?".into(),
            Poll::Condition(channel) => format!("STAT:QUES:INST:ISUM{}:COND?", channel + 1),
            Poll::Measured(channel, Voltage) => on_channel(channel, "MEAS:VOLT?"),
            Poll::Measured(channel, Current) => on_channel(channel, "MEAS:CURR?"),
            Poll::Setting(channel, Voltage) => on_channel(channel, "VOLT?"),
            Poll::Setting(channel, Current) => on_channel(channel, "CURR?"),
            Poll::Selected(channel) => on_channel(channel, "OUTP:SEL?"),
            Poll::Fuse(channel) => on_channel(channel, "FUSE?"),
        }
    }

    fn parse(self, reply: &str) -> Option<Change> {
        let value = match self {
            Poll::Output | Poll::Selected(_) | Poll::Fuse(_) => parse_bool(reply)?.into(),
            Poll::Condition(_) => reply.trim().parse::<u16>().ok()?.into(),
            Poll::Measured(_, quantity) | Poll::Setting(_, quantity) => quantity.parse(reply)?,
        };
        Some(Change { poll: self, value })
    }
}

/// A valid reply.
struct Change {
    poll: Poll,
    value: u32,
}

impl Change {
    /// The user has changed this setting since it was read.
    fn outdated(&self, requests: &Requests) -> bool {
        match self.poll {
            Poll::Setting(channel, quantity) => {
                let mut requests = requests.channels[channel];
                requests.setting_mut(quantity).is_some()
            }
            _ => false,
        }
    }

    fn apply(&self, state: &mut State) {
        let value = self.value;
        match self.poll {
            Poll::Output => state.output = value != 0,
            Poll::Condition(channel) => {
                state.channels[channel].condition = Condition(value as u16);
            }
            Poll::Measured(channel, Quantity::Voltage) => {
                state.channels[channel].measured_voltage = value;
            }
            Poll::Measured(channel, Quantity::Current) => {
                state.channels[channel].measured_current = value;
            }
            Poll::Setting(channel, quantity) => {
                *state.channels[channel].setting_mut(quantity) = value;
            }
            Poll::Selected(channel) => state.channels[channel].selected = value != 0,
            Poll::Fuse(channel) => state.channels[channel].fuse = value != 0,
        }
    }
}
