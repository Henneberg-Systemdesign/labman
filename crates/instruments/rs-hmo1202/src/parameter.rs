// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Settings and measured values by name, for example for scripts.

use std::time::{Duration, Instant};

use labman_core::{
    Cancel, Parameter, ParameterError, Value,
    scpi::{parse_bool, parse_number},
};

use crate::{device::Scope, protocol::Command};

pub const CHANNELS: usize = 2;

/// After selecting what to measure, so that the result is not that of something
/// else.
const SETTLE_TIME: Duration = Duration::from_millis(300);
/// Until there has to be a valid result.
const RESULT_TIME: Duration = Duration::from_secs(2);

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
    /// Names, and what the oscilloscope calls them.
    Choice(&'static [(&'static str, &'static str)]),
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

static ITEMS: [Item; 11] = [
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
        Kind::Choice(&[
            ("edge", "EDGE"),
            ("pulse", "WIDT"),
            ("logic", "LOG"),
            ("video", "TV"),
        ]),
    ),
    item(
        "trigger.source",
        "",
        "TRIG:A:SOUR",
        Kind::Choice(&[
            ("ch1", "CH1"),
            ("ch2", "CH2"),
            ("external", "EXT"),
            ("line", "LINE"),
        ]),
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
];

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

/// Also returns the channel, from 1. It does not matter for [`ITEMS`].
fn find(name: &str) -> Result<(&'static Item, usize), ParameterError> {
    if let Some(item) = ITEMS.iter().find(|item| item.name == name) {
        return Ok((item, 1));
    }
    let of_channel = || {
        let (prefix, name) = name.split_once('.')?;
        let channel = (1..=CHANNELS).find(|channel| prefix == format!("ch{channel}"))?;
        Some((OF_CHANNEL.iter().find(|item| item.name == name)?, channel))
    };
    of_channel().ok_or(ParameterError::Unknown)
}

pub fn list() -> Vec<Parameter> {
    let parameter = |name, item: &Item| Parameter {
        name,
        unit: item.unit,
        writable: !matches!(item.kind, Kind::Measurement(_)),
    };
    let common = ITEMS.iter().map(|item| parameter(item.name.into(), item));
    let of_channel = (1..=CHANNELS).flat_map(|channel| {
        OF_CHANNEL
            .iter()
            .map(move |item| parameter(format!("ch{channel}.{}", item.name), item))
    });
    common.chain(of_channel).collect()
}

pub fn read(scope: &Scope, name: &str, cancel: &Cancel) -> Result<Value, ParameterError> {
    let (item, channel) = find(name)?;
    let header = item.header.replace('#', &channel.to_string());
    let number = |header: &str| {
        let reply = scope.ask(format!("{header}?"), cancel)?;
        parse_number(&reply)
            .map(Value::Number)
            .ok_or_else(|| unexpected(&reply))
    };
    match item.kind {
        Kind::Number => number(&header),
        Kind::Level => number(&level(scope, cancel)?),
        Kind::Switch(on, off) => {
            let reply = scope.ask(format!("{header}?"), cancel)?;
            match reply.as_str() {
                reply if reply == on => Ok(Value::Bool(true)),
                reply if reply == off => Ok(Value::Bool(false)),
                // High resolution instead of peak detect, for example.
                _ if on != "1" => Ok(Value::Bool(false)),
                _ => Err(unexpected(&reply)),
            }
        }
        Kind::Choice(choices) => {
            let reply = scope.ask(format!("{header}?"), cancel)?;
            let choice = choices.iter().find(|(_, scpi)| *scpi == reply);
            // Something that can only be selected at the oscilloscope.
            let name = choice.map_or(reply.as_str(), |(name, _)| name);
            Ok(Value::Text(name.into()))
        }
        Kind::Acquisition(_, states) => {
            let reply = scope.ask(format!("{header}?"), cancel)?;
            Ok(Value::Bool(states.contains(&reply.as_str())))
        }
        Kind::Measurement(kind) => measure(scope, channel, kind, cancel).map(Value::Number),
    }
}

pub fn set(
    scope: &Scope,
    name: &str,
    value: &Value,
    cancel: &Cancel,
) -> Result<(), ParameterError> {
    let (item, channel) = find(name)?;
    let header = item.header.replace('#', &channel.to_string());
    let command = match item.kind {
        Kind::Number => Command::number(header, value.number()?),
        Kind::Level => {
            let value = value.number()?;
            Command::number(level(scope, cancel)?, value)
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
        Kind::Acquisition(start, _) => Command::action(if value.bool()? { start } else { "STOP" }),
        Kind::Measurement(_) => return Err(ParameterError::ReadOnly),
    };
    scope.tell(command, cancel)
}

fn unexpected(reply: &str) -> ParameterError {
    ParameterError::Failed(format!("the oscilloscope returned {reply:?}"))
}

/// Header of the level that is used now.
fn level(scope: &Scope, cancel: &Cancel) -> Result<String, ParameterError> {
    let source = scope.ask("TRIG:A:SOUR?".into(), cancel)?;
    let number = match source.as_str() {
        "CH1" => 1,
        "CH2" => 2,
        "EXT" => 5,
        _ => {
            let error = format!("the trigger source {source} has no level");
            return Err(ParameterError::Failed(error));
        }
    };
    Ok(format!("TRIG:A:LEV{number}"))
}

fn measure(
    scope: &Scope,
    channel: usize,
    kind: &'static str,
    cancel: &Cancel,
) -> Result<f64, ParameterError> {
    let reply = scope.ask(format!("CHAN{channel}:STAT?"), cancel)?;
    if parse_bool(&reply) != Some(true) {
        let error = format!("channel {channel} is switched off");
        return Err(ParameterError::Failed(error));
    }
    if scope.select_measurement(channel, kind, cancel)? {
        cancel.sleep(SETTLE_TIME)?;
    }
    let query = format!("{}:RES? {kind}", place(channel));
    let deadline = Instant::now() + RESULT_TIME;
    loop {
        let reply = scope.ask(query.clone(), cancel)?;
        if let Some(result) = parse_number(&reply) {
            return Ok(result);
        }
        if Instant::now() >= deadline {
            let error = "the oscilloscope cannot measure this, at least one period has to be \
                         visible for most measurements";
            return Err(ParameterError::Failed(error.into()));
        }
        cancel.sleep(Duration::from_millis(50))?;
    }
}

/// Where the oscilloscope measures for a channel. These are the last two of
/// six, and least likely to be used by somebody else.
pub fn place(channel: usize) -> String {
    format!("MEAS{}", 4 + channel)
}
