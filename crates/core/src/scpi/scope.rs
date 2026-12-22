// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! What the oscilloscopes of Rohde & Schwarz have in common, the HMO and RTB
//! series at least: commands, and settings and measurements for scripts.
//!
//! Requests of scripts come from other threads. [`Requests`] passes them to the
//! thread that owns the connection, which hands them to a [`Server`].

use std::{
    io::{self, ErrorKind},
    mem,
    sync::{
        Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Sender, channel},
    },
    time::{Duration, Instant},
};

use super::{Scpi, parse_bool, parse_number};
use crate::{Cancel, Parameter, ParameterError, Value};

/// More than the queue of the oscilloscope should have.
const MAX_ERRORS: u32 = 100;
/// Until a request of a script is answered. A lost connection is noticed
/// earlier.
const REQUEST_TIME: Duration = Duration::from_secs(10);
/// After selecting what to measure, so that the result is not that of something
/// else.
const SETTLE_TIME: Duration = Duration::from_millis(300);
/// Until there has to be a valid result.
const RESULT_TIME: Duration = Duration::from_secs(2);
/// Places for automatic measurements. Scripts use the last ones, one for each
/// channel, which are the least likely to be used by somebody else.
const PLACES: usize = 6;

/// Something to send. Without a value, it triggers an action.
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub header: String,
    pub value: Option<String>,
}

impl Command {
    pub fn set(header: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            header: header.into(),
            value: Some(value.into()),
        }
    }

    pub fn number(header: impl Into<String>, value: f64) -> Self {
        Self::set(header, format!("{value:.6E}"))
    }

    pub fn action(header: impl Into<String>) -> Self {
        Self {
            header: header.into(),
            value: None,
        }
    }

    pub fn text(&self) -> String {
        match &self.value {
            Some(value) => format!("{} {value}", self.header),
            None => self.header.clone(),
        }
    }
}

/// Sends all in one line, because the oscilloscope loses commands that arrive
/// while it is still busy with an earlier line.
///
/// Returns the first thing the oscilloscope complains about.
pub fn execute(scpi: &mut Scpi, commands: &[Command]) -> io::Result<Option<String>> {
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
                tracing::info!("{}: {error}", scpi.name);
                first.get_or_insert(error);
            }
            None => return Ok(first),
        }
    }
    Err(ErrorKind::InvalidData.into())
}

/// Names for scripts, and what the oscilloscope calls them.
pub type Choices = &'static [(&'static str, &'static str)];

/// What differs between the oscilloscopes, as far as scripts are concerned.
#[derive(Debug)]
pub struct Model {
    pub channels: usize,
    /// `EXT` is the external input, `CH1` and so on the channels.
    pub trigger_sources: Choices,
    pub trigger_types: Choices,
}

/// Something a script wants. Only the [`Server`] can do it.
pub struct Request(Work);

enum Work {
    Ask(String, Sender<String>),
    /// Returns what the oscilloscope complains about.
    Tell(Command, Sender<Option<String>>),
    /// Type of the measurement for a channel. Returns whether this is a change.
    SelectMeasurement(usize, &'static str, Sender<Result<bool, String>>),
}

/// Passes requests of scripts to the thread that owns the connection, and
/// waits for the result.
pub struct Requests {
    model: &'static Model,
    waiting: Mutex<Vec<Request>>,
    added: Condvar,
    alive: AtomicBool,
}

impl Requests {
    pub fn new(model: &'static Model) -> Self {
        Self {
            model,
            waiting: Mutex::default(),
            added: Condvar::new(),
            alive: AtomicBool::new(true),
        }
    }

    fn waiting(&self) -> MutexGuard<'_, Vec<Request>> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// False after [`Self::finish`].
    pub fn is_alive(&self) -> bool {
        self.alive.load(Relaxed)
    }

    /// The connection is gone. Nobody can wait for an answer any more.
    pub fn finish(&self) {
        let mut waiting = self.waiting();
        self.alive.store(false, Relaxed);
        waiting.clear();
    }

    /// For the [`Server`].
    pub fn take(&self) -> Vec<Request> {
        mem::take(&mut *self.waiting())
    }

    /// Until there is a request, but at most for `timeout`.
    pub fn wait(&self, timeout: Duration) {
        let waiting = self.waiting();
        let _ = self
            .added
            .wait_timeout_while(waiting, timeout, |waiting| waiting.is_empty());
    }

    pub fn parameters(&self) -> Vec<Parameter> {
        let parameter = |name, item: &Item| Parameter {
            name,
            unit: item.unit,
            writable: !matches!(item.kind, Kind::Measurement(_)),
        };
        let common = common(self.model);
        let common = common.iter().map(|item| parameter(item.name.into(), item));
        let of_channel = (1..=self.model.channels).flat_map(|channel| {
            OF_CHANNEL
                .iter()
                .map(move |item| parameter(format!("ch{channel}.{}", item.name), item))
        });
        common.chain(of_channel).collect()
    }

    /// Measurements are those of the latest acquisition, which may have been
    /// before the call. The oscilloscope does not tell.
    pub fn read(&self, name: &str, cancel: &Cancel) -> Result<Value, ParameterError> {
        let (item, channel) = find(self.model, name)?;
        let header = item.header.replace('#', &channel.to_string());
        let number = |header: &str| {
            let reply = self.ask(format!("{header}?"), cancel)?;
            parse_number(&reply)
                .map(Value::Number)
                .ok_or_else(|| unexpected(&reply))
        };
        match item.kind {
            Kind::Number => number(&header),
            Kind::Level => number(&self.level(cancel)?),
            Kind::Switch(on, off) => {
                let reply = self.ask(format!("{header}?"), cancel)?;
                match reply.as_str() {
                    reply if reply == on => Ok(Value::Bool(true)),
                    reply if reply == off => Ok(Value::Bool(false)),
                    // High resolution instead of peak detect, for example.
                    _ if on != "1" => Ok(Value::Bool(false)),
                    _ => Err(unexpected(&reply)),
                }
            }
            Kind::Choice(choices) => {
                let reply = self.ask(format!("{header}?"), cancel)?;
                let choice = choices.iter().find(|(_, scpi)| *scpi == reply);
                // Something that can only be selected at the oscilloscope.
                let name = choice.map_or(reply.as_str(), |(name, _)| name);
                Ok(Value::Text(name.into()))
            }
            Kind::Acquisition(_, states) => {
                let reply = self.ask(format!("{header}?"), cancel)?;
                Ok(Value::Bool(states.contains(&reply.as_str())))
            }
            Kind::Measurement(kind) => self.measure(channel, kind, cancel).map(Value::Number),
        }
    }

    pub fn set(&self, name: &str, value: &Value, cancel: &Cancel) -> Result<(), ParameterError> {
        let (item, channel) = find(self.model, name)?;
        let header = item.header.replace('#', &channel.to_string());
        let command = match item.kind {
            Kind::Number => Command::number(header, value.number()?),
            Kind::Level => {
                let value = value.number()?;
                Command::number(self.level(cancel)?, value)
            }
            Kind::Switch(on, off) => Command::set(header, if value.bool()? { on } else { off }),
            Kind::Choice(choices) => {
                let choice = choices
                    .iter()
                    .find(|(name, _)| matches!(value, Value::Text(text) if text == name));
                let Some((_, scpi)) = choice else {
                    let names: Vec<_> = choices.iter().map(|(name, _)| *name).collect();
                    let error = format!("must be one of {}", names.join(", "));
                    return Err(ParameterError::Invalid(error));
                };
                Command::set(header, *scpi)
            }
            Kind::Acquisition(start, _) => {
                Command::action(if value.bool()? { start } else { "STOP" })
            }
            Kind::Measurement(_) => return Err(ParameterError::ReadOnly),
        };
        self.tell(command, cancel)
    }

    /// Header of the level that is used now.
    fn level(&self, cancel: &Cancel) -> Result<String, ParameterError> {
        let source = self.ask("TRIG:A:SOUR?".into(), cancel)?;
        level_of(self.model, &source).ok_or_else(|| {
            ParameterError::Failed(format!("the trigger source {source} has no level"))
        })
    }

    fn measure(
        &self,
        channel: usize,
        kind: &'static str,
        cancel: &Cancel,
    ) -> Result<f64, ParameterError> {
        let reply = self.ask(format!("CHAN{channel}:STAT?"), cancel)?;
        if parse_bool(&reply) != Some(true) {
            let error = format!("channel {channel} is switched off");
            return Err(ParameterError::Failed(error));
        }
        let work = |sender| Work::SelectMeasurement(channel, kind, sender);
        if self.submit(cancel, work)?.map_err(ParameterError::Failed)? {
            cancel.sleep(SETTLE_TIME)?;
        }
        let query = format!("{}:RES? {kind}", place(self.model, channel));
        let deadline = Instant::now() + RESULT_TIME;
        loop {
            let reply = self.ask(query.clone(), cancel)?;
            if let Some(result) = parse_number(&reply) {
                return Ok(result);
            }
            if Instant::now() >= deadline {
                let error = "the oscilloscope cannot measure this, at least one period has to \
                             be visible for most measurements";
                return Err(ParameterError::Failed(error.into()));
            }
            cancel.sleep(Duration::from_millis(50))?;
        }
    }

    /// Returns the reply to one query.
    fn ask(&self, query: String, cancel: &Cancel) -> Result<String, ParameterError> {
        self.submit(cancel, |sender| Work::Ask(query, sender))
    }

    fn tell(&self, command: Command, cancel: &Cancel) -> Result<(), ParameterError> {
        let error = self.submit(cancel, |sender| Work::Tell(command, sender))?;
        error.map_or(Ok(()), |error| Err(ParameterError::Failed(error)))
    }

    fn submit<T>(
        &self,
        cancel: &Cancel,
        work: impl FnOnce(Sender<T>) -> Work,
    ) -> Result<T, ParameterError> {
        let (sender, receiver) = channel();
        let mut waiting = self.waiting();
        if !self.is_alive() {
            return Err(ParameterError::Lost);
        }
        waiting.push(Request(work(sender)));
        drop(waiting);
        self.added.notify_one();
        cancel.receive(&receiver, REQUEST_TIME)
    }
}

/// Does what scripts want, on the thread that owns the connection. Remembers
/// what to put back when it disconnects.
pub struct Server {
    model: &'static Model,
    /// Measurement places that have been used, by channel.
    borrowed: Vec<bool>,
    restore: Vec<Command>,
}

impl Server {
    pub fn new(model: &'static Model) -> Self {
        Self {
            model,
            borrowed: vec![false; model.channels],
            restore: Vec::new(),
        }
    }

    pub fn handle(&mut self, scpi: &mut Scpi, requests: Vec<Request>) -> io::Result<()> {
        for Request(work) in requests {
            match work {
                Work::Ask(query, sender) => {
                    let _ = sender.send(scpi.query(&query)?);
                }
                Work::Tell(command, sender) => {
                    let _ = sender.send(execute(scpi, &[command])?);
                }
                Work::SelectMeasurement(channel, kind, sender) => {
                    let first = !mem::replace(&mut self.borrowed[channel - 1], true);
                    let (result, before) = self.select_measurement(scpi, channel, kind)?;
                    if first {
                        self.restore.extend(before);
                    }
                    let _ = sender.send(result);
                }
            }
        }
        Ok(())
    }

    /// What puts back the measurement places that have been used.
    pub fn restore(self) -> Vec<Command> {
        self.restore
    }

    /// Returns whether this was a change, and what puts back the settings from
    /// before.
    fn select_measurement(
        &self,
        scpi: &mut Scpi,
        channel: usize,
        kind: &'static str,
    ) -> io::Result<(Result<bool, String>, Vec<Command>)> {
        let place = place(self.model, channel);
        let [source, main, enable] = ["SOUR", "MAIN", "ENAB"].map(|name| format!("{place}:{name}"));
        let reply = scpi.query(&format!("{source}?;:{main}?;:{enable}?"))?;
        let values: Vec<_> = reply.split(';').map(str::trim).collect();
        let [old_source, old_kind, old_enable] = values[..] else {
            let error = format!("the oscilloscope returned {reply:?}");
            return Ok((Err(error), Vec::new()));
        };
        let mut before = vec![Command::set(&source, old_source)];
        // The value after a reset, which the HMO1202 does not accept.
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
}

/// Where the oscilloscope measures for a channel, from 1.
fn place(model: &Model, channel: usize) -> String {
    format!("MEAS{}", PLACES - model.channels + channel)
}

/// Header of the trigger level for a source.
fn level_of(model: &Model, source: &str) -> Option<String> {
    let number = match source {
        "EXT" => 5,
        _ => {
            let channel: usize = source.strip_prefix("CH")?.parse().ok()?;
            (1..=model.channels).contains(&channel).then_some(channel)?
        }
    };
    Some(format!("TRIG:A:LEV{number}"))
}

fn unexpected(reply: &str) -> ParameterError {
    ParameterError::Failed(format!("the oscilloscope returned {reply:?}"))
}

#[derive(Clone, Copy)]
struct Item {
    /// For channels without the name of the channel.
    name: &'static str,
    unit: &'static str,
    /// `#` is the number of the channel.
    header: &'static str,
    kind: Kind,
}

#[derive(Clone, Copy)]
enum Kind {
    Number,
    /// Values for on and off.
    Switch(&'static str, &'static str),
    Choice(Choices),
    /// The header depends on the trigger source.
    Level,
    /// The command that starts it, and the states in which it is on.
    Acquisition(&'static str, &'static [&'static str]),
    /// The type of an automatic measurement.
    Measurement(&'static str),
}

const fn item(name: &'static str, unit: &'static str, header: &'static str, kind: Kind) -> Item {
    Item {
        name,
        unit,
        header,
        kind,
    }
}

const fn measurement(name: &'static str, unit: &'static str, kind: &'static str) -> Item {
    item(name, unit, "", Kind::Measurement(kind))
}

/// Not of a channel.
fn common(model: &'static Model) -> [Item; 11] {
    [
        item("time.scale", "s", "TIM:SCAL", Kind::Number),
        item("time.position", "s", "TIM:POS", Kind::Number),
        item(
            "trigger.mode",
            "",
            "TRIG:A:MODE",
            Kind::Choice(&[("auto", "AUTO"), ("normal", "NORM")]),
        ),
        item(
            "trigger.type",
            "",
            "TRIG:A:TYPE",
            Kind::Choice(model.trigger_types),
        ),
        item(
            "trigger.source",
            "",
            "TRIG:A:SOUR",
            Kind::Choice(model.trigger_sources),
        ),
        item("trigger.level", "V", "", Kind::Level),
        item(
            "trigger.slope",
            "",
            "TRIG:A:EDGE:SLOP",
            Kind::Choice(&[("rising", "POS"), ("falling", "NEG"), ("either", "EITH")]),
        ),
        item(
            "trigger.coupling",
            "",
            "TRIG:A:EDGE:COUP",
            Kind::Choice(&[("DC", "DC"), ("AC", "AC"), ("HF", "HF")]),
        ),
        item("peak_detect", "", "CHAN:TYPE", Kind::Switch("PDET", "SAMP")),
        // `STOP` is the state while a single acquisition is armed.
        item(
            "running",
            "",
            "ACQ:STAT",
            Kind::Acquisition("RUN", &["RUN", "STOP"]),
        ),
        item(
            "single",
            "",
            "ACQ:STAT",
            Kind::Acquisition("SING", &["STOP"]),
        ),
    ]
}

static OF_CHANNEL: [Item; 19] = [
    item("enabled", "", "CHAN#:STAT", Kind::Switch("1", "0")),
    item("scale", "V", "CHAN#:SCAL", Kind::Number),
    // In divisions.
    item("position", "", "CHAN#:POS", Kind::Number),
    item(
        "coupling",
        "",
        "CHAN#:COUP",
        Kind::Choice(&[("DC", "DCL"), ("AC", "ACL"), ("GND", "GND")]),
    ),
    item(
        "bandwidth_limit",
        "",
        "CHAN#:BAND",
        Kind::Switch("B20", "FULL"),
    ),
    item("inverted", "", "CHAN#:POL", Kind::Switch("INV", "NORM")),
    item("probe", "", "PROB#:SET:ATT:MAN", Kind::Number),
    measurement("frequency", "Hz", "FREQ"),
    measurement("period", "s", "PER"),
    measurement("peak_to_peak", "V", "PEAK"),
    measurement("maximum", "V", "UPE"),
    measurement("minimum", "V", "LPE"),
    measurement("amplitude", "V", "AMPL"),
    measurement("mean", "V", "MEAN"),
    measurement("rms", "V", "RMS"),
    measurement("rise_time", "s", "RTIM"),
    measurement("fall_time", "s", "FTIM"),
    measurement("pulse_width", "s", "PPW"),
    measurement("duty_cycle", "%", "PDCY"),
];

/// Also returns the channel, from 1. It does not matter for [`common`] items.
fn find(model: &'static Model, name: &str) -> Result<(Item, usize), ParameterError> {
    if let Some(item) = common(model).into_iter().find(|item| item.name == name) {
        return Ok((item, 1));
    }
    let of_channel = || {
        let (prefix, name) = name.split_once('.')?;
        let channel = (1..=model.channels).find(|channel| prefix == format!("ch{channel}"))?;
        Some((*OF_CHANNEL.iter().find(|item| item.name == name)?, channel))
    };
    of_channel().ok_or(ParameterError::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    static FOUR: Model = Model {
        channels: 4,
        trigger_sources: &[("ch1", "CH1"), ("external", "EXT")],
        trigger_types: &[("edge", "EDGE")],
    };

    #[test]
    fn commands() {
        assert_eq!(
            Command::number("TIM:SCAL", 2e-5).text(),
            "TIM:SCAL 2.000000E-5"
        );
        assert_eq!(Command::set("CHAN1:STAT", "1").text(), "CHAN1:STAT 1");
        assert_eq!(Command::action("RUN").text(), "RUN");
    }

    #[test]
    fn places_are_the_last_ones() {
        assert_eq!(place(&FOUR, 1), "MEAS3");
        assert_eq!(place(&FOUR, 4), "MEAS6");
    }

    #[test]
    fn levels_belong_to_sources() {
        assert_eq!(level_of(&FOUR, "CH4").as_deref(), Some("TRIG:A:LEV4"));
        assert_eq!(level_of(&FOUR, "EXT").as_deref(), Some("TRIG:A:LEV5"));
        for none in ["CH5", "CH0", "LINE", "SBUS1"] {
            assert_eq!(level_of(&FOUR, none), None, "{none}");
        }
    }

    #[test]
    fn parameters_of_all_channels() {
        let requests = Requests::new(&FOUR);
        let names: Vec<_> = requests.parameters().into_iter().map(|p| p.name).collect();
        assert!(names.contains(&"ch4.frequency".to_owned()));
        assert!(!names.contains(&"ch5.frequency".to_owned()));
        assert!(names.contains(&"trigger.type".to_owned()));
        assert!(matches!(find(&FOUR, "ch3.scale"), Ok((_, 3))));
        assert!(find(&FOUR, "ch5.scale").is_err());
    }

    #[test]
    fn nothing_waits_after_the_end() {
        let requests = Requests::new(&FOUR);
        requests.finish();
        let read = requests.read("time.scale", &Cancel::default());
        assert_eq!(read, Err(ParameterError::Lost));
    }
}
