// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

use std::{
    io::{ErrorKind, Read, Write},
    mem,
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
    time::Duration,
};

use labman_core::{Address, Candidate, Driver, Error, Instrument, Transport};
use tokio::sync::watch;

use crate::protocol::{CHANNELS, Condition, Quantity, is_hmp2020, parse_flag};

/// Set in the interface menu of the supply, this is the default.
const PORT: u16 = 5025;
/// For connecting and for every reply. Normally it takes 10 ms.
const TIMEOUT: Duration = Duration::from_secs(2);
const MAX_FAILURES: u32 = 3;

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
        let mut line = Line(candidate.address.open_tcp(TIMEOUT)?);
        if !is_hmp2020(&line.query("*IDN?")?) {
            return Ok(None);
        }
        // Keep the keys of the supply working.
        line.send("SYST:MIX")?;
        let Some(state) = read_all(&mut line)? else {
            return Ok(None);
        };
        Ok(Some(Arc::new(Supply::start(line, state))))
    }
}

struct Line(Box<dyn Transport>);

impl Line {
    fn send(&mut self, command: &str) -> std::io::Result<()> {
        tracing::debug!("HMP2020: {command}");
        self.0.write_all(format!("{command}\n").as_bytes())
    }

    /// A missing reply is an error, since it could arrive later and be taken
    /// for that of another query.
    fn query(&mut self, query: &str) -> std::io::Result<String> {
        self.0.write_all(format!("{query}\n").as_bytes())?;
        let mut reply = Vec::new();
        let mut buffer = [0; 256];
        while reply.last() != Some(&b'\n') {
            match self.0.read(&mut buffer) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => reply.extend_from_slice(&buffer[..n]),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                    return Err(std::io::Error::new(ErrorKind::TimedOut, "no reply"));
                }
                Err(e) => return Err(e),
            }
            if reply.len() > 4096 {
                return Err(ErrorKind::InvalidData.into());
            }
        }
        reply.pop();
        let reply = String::from_utf8_lossy(&reply).into_owned();
        tracing::trace!("HMP2020: {query:?} {reply:?}");
        Ok(reply)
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

fn read_all(line: &mut Line) -> std::io::Result<Option<State>> {
    let mut state = State::default();
    for (index, channel) in state.channels.iter_mut().enumerate() {
        for (query, quantity, value) in [
            ("VOLT? MAX", Quantity::Voltage, &mut channel.max_voltage),
            ("CURR? MAX", Quantity::Current, &mut channel.max_current),
            ("CURR? MIN", Quantity::Current, &mut channel.min_current),
        ] {
            match quantity.parse(&line.query(&on_channel(index, query))?) {
                Some(limit) => *value = limit,
                None => return Ok(None),
            }
        }
    }
    for poll in Poll::all() {
        let reply = line.query(&poll.query())?;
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

struct Shared {
    /// Also held while changing the settings in `state`, so that a value read
    /// from the supply cannot replace one that is about to be sent.
    requests: Mutex<Requests>,
    wake: Condvar,
    state: watch::Sender<State>,
    stop: AtomicBool,
    alive: AtomicBool,
}

impl Shared {
    fn requests(&self) -> MutexGuard<'_, Requests> {
        self.requests.lock().unwrap_or_else(|e| e.into_inner())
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
pub struct Supply(Arc<Shared>);

impl Supply {
    fn start(line: Line, state: State) -> Self {
        let shared = Arc::new(Shared {
            requests: Mutex::default(),
            wake: Condvar::new(),
            state: watch::Sender::new(state),
            stop: AtomicBool::new(false),
            alive: AtomicBool::new(true),
        });
        let worker = shared.clone();
        thread::spawn(move || {
            if let Err(e) = run(line, &worker) {
                tracing::info!("HMP2020: {e}");
            }
            worker.alive.store(false, Relaxed);
        });
        Self(shared)
    }

    pub fn state(&self) -> watch::Receiver<State> {
        self.0.state.subscribe()
    }

    /// Change a setting, in the resolution of `quantity`.
    pub fn adjust(&self, channel: usize, quantity: Quantity, change: i32) {
        let mut requests = self.0.requests();
        let now = self.0.state.borrow().channels[channel];
        let setting = now.setting(quantity);
        let (min, max) = now.limits(quantity);
        let value = setting.saturating_add_signed(change).min(max).max(min);
        if value == setting {
            return;
        }
        *requests.channels[channel].setting_mut(quantity) = Some(value);
        self.0
            .update(|state| *state.channels[channel].setting_mut(quantity) = value);
        self.0.wake.notify_one();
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
        change(&mut self.0.requests());
        self.0.wake.notify_one();
    }
}

impl Instrument for Supply {
    fn driver_id(&self) -> &'static str {
        RsHmp2020Driver.id()
    }

    fn is_alive(&self) -> bool {
        self.0.alive.load(Relaxed)
    }

    /// The supply keeps its settings and its output.
    fn close(&self) {
        self.0.stop.store(true, Relaxed);
        self.0.wake.notify_one();
    }
}

impl Drop for Supply {
    fn drop(&mut self) {
        self.close();
    }
}

fn run(mut line: Line, shared: &Shared) -> std::io::Result<()> {
    let mut failures = 0;
    for poll in Poll::all().cycle() {
        // Before every single query, so that switching off takes effect quickly.
        loop {
            let requests = mem::take(&mut *shared.requests());
            if requests == Requests::default() {
                break;
            }
            execute(&mut line, requests)?;
        }
        if shared.stop.load(Relaxed) {
            break;
        }
        let reply = line.query(&poll.query())?;
        match poll.parse(&reply) {
            Some(change) => {
                failures = 0;
                let requests = shared.requests();
                if !change.outdated(&requests) {
                    shared.update(|state| change.apply(state));
                }
            }
            None => {
                tracing::warn!("HMP2020: {:?} returned {reply:?}", poll.query());
                failures += 1;
                if failures >= MAX_FAILURES {
                    return Err(ErrorKind::InvalidData.into());
                }
            }
        }
        let requests = shared.requests();
        if *requests == Requests::default() && !shared.stop.load(Relaxed) {
            let _ = shared
                .wake
                .wait_timeout(requests, Duration::from_millis(10));
        }
    }
    line.send("SYST:LOC")
}

fn execute(line: &mut Line, requests: Requests) -> std::io::Result<()> {
    // Off goes first, on goes last.
    if requests.output == Some(false) {
        line.send("OUTP:GEN 0")?;
    }
    for (index, channel) in requests.channels.iter().enumerate() {
        if channel.selected == Some(false) {
            line.send(&on_channel(index, "OUTP:SEL 0"))?;
        }
    }
    for (index, channel) in requests.channels.iter().enumerate() {
        if let Some(voltage) = channel.voltage {
            line.send(&on_channel(index, &Quantity::Voltage.command(voltage)))?;
        }
        if let Some(current) = channel.current {
            line.send(&on_channel(index, &Quantity::Current.command(current)))?;
        }
        if let Some(on) = channel.fuse {
            line.send(&on_channel(index, &format!("FUSE {}", u8::from(on))))?;
        }
    }
    for (index, channel) in requests.channels.iter().enumerate() {
        if channel.selected == Some(true) {
            line.send(&on_channel(index, "OUTP:SEL 1"))?;
        }
    }
    if requests.output == Some(true) {
        line.send("OUTP:GEN 1")?;
    }
    // Also waits until everything above is done.
    let error = line.query("SYST:ERR?")?;
    if !error.starts_with('0') {
        tracing::warn!("HMP2020: {error}");
    }
    Ok(())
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
            Poll::Output | Poll::Selected(_) | Poll::Fuse(_) => parse_flag(reply)?.into(),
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
