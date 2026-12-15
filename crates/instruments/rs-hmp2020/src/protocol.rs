// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Commands and replies. See `PROTOCOL.md`.

pub const CHANNELS: usize = 2;

/// Values are fixed point numbers, so that what we send, read back and show
/// never differs by rounding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quantity {
    /// In 1 mV
    Voltage,
    /// In 0.1 mA
    Current,
}

impl Quantity {
    fn decimals(self) -> usize {
        match self {
            Quantity::Voltage => 3,
            Quantity::Current => 4,
        }
    }

    /// Value of 1 V or 1 A.
    pub fn unit(self) -> u32 {
        10_u32.pow(self.decimals() as u32)
    }

    /// Measured values may be slightly negative, which the supply does not
    /// show either.
    pub fn parse(self, reply: &str) -> Option<u32> {
        let value: f64 = reply.trim().parse().ok()?;
        (value.abs() < 1000.0).then(|| (value * f64::from(self.unit())).round().max(0.0) as u32)
    }

    pub fn command(self, value: u32) -> String {
        let name = match self {
            Quantity::Voltage => "VOLT",
            Quantity::Current => "CURR",
        };
        let unit = self.unit();
        let decimals = self.decimals();
        format!("{name} {}.{:0decimals$}", value / unit, value % unit)
    }
}

/// Reply to `STAT:QUES:INST:ISUM<n>:COND?`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Condition(pub u16);

impl Condition {
    pub fn constant_current(self) -> bool {
        self.0 & 1 != 0
    }

    pub fn ovp_tripped(self) -> bool {
        self.0 & 1 << 9 != 0
    }

    pub fn fuse_tripped(self) -> bool {
        self.0 & 1 << 10 != 0
    }
}

pub fn parse_flag(reply: &str) -> Option<bool> {
    match reply.trim() {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

/// "ROHDE&SCHWARZ,HMP2020,...", or "HAMEG" from before the company changed.
pub fn is_hmp2020(identification: &str) -> bool {
    identification.split(',').nth(1).map(str::trim) == Some("HMP2020")
}

#[cfg(test)]
mod tests {
    use super::*;
    use Quantity::*;

    #[test]
    fn formats_settings() {
        assert_eq!(Voltage.command(5), "VOLT 0.005");
        assert_eq!(Voltage.command(28_000), "VOLT 28.000");
        assert_eq!(Current.command(5), "CURR 0.0005");
        assert_eq!(Current.command(100_100), "CURR 10.0100");
    }

    /// Replies recorded from a HMP2020 with firmware 2.70.
    #[test]
    fn parses_recorded_replies() {
        assert!(is_hmp2020("ROHDE&SCHWARZ,HMP2020,102565,HW50010003/SW2.70"));
        assert_eq!(Voltage.parse("28.000"), Some(28_000));
        assert_eq!(Current.parse("2.8670"), Some(28_670));
        assert_eq!(Current.parse("10.0100"), Some(100_100));
        assert_eq!(parse_flag("0"), Some(false));
        assert_eq!(parse_flag("1"), Some(true));
    }

    #[test]
    fn rejects_damaged_replies() {
        for reply in ["", "OUTP1", "nan", "inf", "28.000\n3.0000", "9999"] {
            assert_eq!(Voltage.parse(reply), None, "{reply:?}");
        }
        assert_eq!(Voltage.parse("-0.002"), Some(0));
        assert_eq!(parse_flag("2"), None);
        assert!(!is_hmp2020("ROHDE&SCHWARZ,HMP4040,1,2"));
        assert!(!is_hmp2020(""));
    }
}
