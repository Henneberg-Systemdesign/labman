// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! The settings of the oscilloscope, by the headers of their SCPI commands.

use labman_core::scpi::{parse_bool, parse_number};

/// Everything the front needs to know. All of it is read with one query.
const HEADERS: &[&str] = &[
    "CHAN1:STAT",
    "CHAN1:SCAL",
    "CHAN1:POS",
    "CHAN1:COUP",
    "CHAN1:BAND",
    "CHAN1:POL",
    "PROB1:SET:ATT:MAN",
    "CHAN2:STAT",
    "CHAN2:SCAL",
    "CHAN2:POS",
    "CHAN2:COUP",
    "CHAN2:BAND",
    "CHAN2:POL",
    "PROB2:SET:ATT:MAN",
    // These two are common to all channels.
    "CHAN:ARIT",
    "CHAN:TYPE",
    "CALC:QMAT:STAT",
    "CALC:QMAT:OPER",
    "CALC:QMAT:SCAL",
    "CALC:QMAT:POS",
    "TIM:SCAL",
    "TIM:POS",
    "TIM:ZOOM:STAT",
    "TIM:ZOOM:SCAL",
    "TIM:ZOOM:POS",
    "TRIG:A:MODE",
    "TRIG:A:SOUR",
    "TRIG:A:TYPE",
    "TRIG:A:LEV1",
    "TRIG:A:LEV2",
    "TRIG:A:LEV5",
    "TRIG:A:EDGE:SLOP",
    "TRIG:A:EDGE:COUP",
    "TRIG:A:EDGE:FILT:LPAS",
    "TRIG:A:EDGE:FILT:NREJ",
    "ACQ:STAT",
    "ACQ:TYPE",
    "STAT:OPER:COND",
    "DISP:MODE",
    "DISP:STYL",
    "DISP:INT:WAV",
    "DISP:PERS:STAT",
    "DISP:PERS:INF",
    "DISP:VSCR:ENAB",
    "DISP:VSCR:POS",
    "CURS:STAT",
    "CURS:FUNC",
    "CURS:SOUR",
    "CURS:X1P",
    "CURS:X2P",
    "CURS:Y1P",
    "CURS:Y2P",
    "MEAS:ALL",
];

/// Bit of `STAT:OPER:COND`.
const WAITING_FOR_TRIGGER: u16 = 1 << 3;

/// Replies to all [`HEADERS`], in the same order.
#[derive(Debug, Clone, PartialEq)]
pub struct State(Vec<String>);

impl State {
    pub fn query() -> String {
        format!("{}?", HEADERS.join("?;:"))
    }

    /// `None` if the reply is not complete.
    pub fn parse(reply: &str) -> Option<Self> {
        let values: Vec<_> = reply.split(';').map(|v| v.trim().to_owned()).collect();
        (values.len() == HEADERS.len()).then_some(Self(values))
    }

    /// Empty if the state does not have this setting.
    pub fn get(&self, header: &str) -> &str {
        index(header).map_or("", |index| &self.0[index])
    }

    pub fn number(&self, header: &str) -> Option<f64> {
        parse_number(self.get(header))
    }

    pub fn on(&self, header: &str) -> bool {
        parse_bool(self.get(header)).unwrap_or(false)
    }

    /// Whether the setting has this value, no matter how numbers are written.
    pub fn is(&self, header: &str, value: &str) -> bool {
        let current = self.get(header);
        current == value
            || matches!((parse_number(current), parse_number(value)), (Some(a), Some(b)) if a == b)
    }

    /// Nothing changes if the state does not have this setting.
    pub fn set(&mut self, header: &str, value: &str) {
        if let Some(index) = index(header) {
            self.0[index] = value.into();
        }
    }

    /// Also while a single acquisition is armed, which is reported as `STOP`.
    /// Afterwards it is `COMP`, or `BRE` if interrupted.
    pub fn running(&self) -> bool {
        matches!(self.get("ACQ:STAT"), "RUN" | "STOP")
    }

    pub fn single(&self) -> bool {
        self.get("ACQ:STAT") == "STOP"
    }

    /// Only known in normal mode. In auto mode, the oscilloscope does not tell
    /// whether there was a trigger or just no signal.
    pub fn triggered(&self) -> bool {
        let condition: Option<u16> = self.get("STAT:OPER:COND").parse().ok();
        self.get("ACQ:STAT") == "RUN"
            && self.get("TRIG:A:MODE") == "NORM"
            && condition.is_some_and(|c| c & WAITING_FOR_TRIGGER == 0)
    }
}

fn index(header: &str) -> Option<usize> {
    HEADERS.iter().position(|h| *h == header)
}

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

/// The value `clicks` further in the sequence 1, 2, 5, 10. Values in between,
/// which are possible with fine adjustment, go to the next one.
pub fn step_scale(mut scale: f64, clicks: i32) -> f64 {
    for _ in 0..clicks.unsigned_abs() {
        let decade = 10_f64.powf((scale.log10() + 1e-6).floor());
        let steps = [0.5, 1.0, 2.0, 5.0, 10.0].map(|step| step * decade);
        let next = if clicks > 0 {
            steps.into_iter().find(|step| *step > scale * 1.001)
        } else {
            steps.into_iter().rfind(|step| *step < scale * 0.999)
        };
        scale = next.unwrap_or(scale);
    }
    scale
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As received from a HMO1202.
    const REPLY: &str = "1;1.00E+00;-3.0400E+00;DCL;FULL;NORM;1.0000E+01;0;2.00E+00;8.400E-01;DCL;FULL;NORM;1.0000E+01;OFF;SAMP;0;SUB;9.91E+37;-1.8800E+00;1.00E-05;2.5600E-05;0;5.00E-06;7.13E+01;NORM;CH1;EDGE;1.4900E+00;8.00E-02;4.90E-01;NEG;DC;0;0;RUN;REFR;8;YT;VECT;60;0;0;1;0.00E+00;0;HOR;CH1;-0.00E+00;0.00E+00;0.00E+00;3.3600E+00;0";

    #[test]
    fn reads_state() {
        let mut state = State::parse(REPLY).unwrap();
        assert!(state.on("CHAN1:STAT") && !state.on("CHAN2:STAT"));
        assert_eq!(state.number("CHAN1:POS"), Some(-3.04));
        assert_eq!(state.number("CALC:QMAT:SCAL"), None);
        assert_eq!(state.get("TRIG:A:SOUR"), "CH1");
        assert_eq!(state.number("CURS:Y2P"), Some(3.36));
        assert!(state.is("PROB1:SET:ATT:MAN", "10"));
        assert!(state.running() && !state.triggered());
        state.set("STAT:OPER:COND", "0");
        assert!(state.triggered());
        assert_eq!(State::parse("1;2"), None);
    }

    #[test]
    fn scales_are_steps_of_1_2_5() {
        let near = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 1e-9, "{a} {b}");
        for decade in [1e-9, 1e-3, 1.0, 10.0] {
            near(step_scale(decade, 1), 2.0 * decade);
            near(step_scale(decade, 3), 10.0 * decade);
            near(step_scale(decade, -1), 0.5 * decade);
            near(step_scale(5.0 * decade, 1), 10.0 * decade);
            near(step_scale(3.0 * decade, 1), 5.0 * decade);
            near(step_scale(3.0 * decade, -1), 2.0 * decade);
        }
    }
}
