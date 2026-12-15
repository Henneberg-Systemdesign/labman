// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Commands and replies. See `PROTOCOL.md`.

use labman_core::{ParameterError, scpi::parse_number};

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

    /// In V or A.
    pub fn value(self, value: u32) -> f64 {
        f64::from(value) / f64::from(self.unit())
    }

    /// The reverse of [`Self::value`], rounded. Must be within the limits.
    pub fn within(self, value: f64, (min, max): (u32, u32)) -> Result<u32, ParameterError> {
        let rounded = (value * f64::from(self.unit())).round();
        if (f64::from(min)..=f64::from(max)).contains(&rounded) {
            return Ok(rounded as u32);
        }
        let (min, max) = (self.value(min), self.value(max));
        let error = format!("{value} is not between {min} and {max}");
        Err(ParameterError::Invalid(error))
    }

    /// Measured values may be slightly negative, which the supply does not
    /// show either.
    pub fn parse(self, reply: &str) -> Option<u32> {
        let value = parse_number(reply)?;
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
        assert_eq!(Voltage.parse("28.000"), Some(28_000));
        assert_eq!(Current.parse("2.8670"), Some(28_670));
        assert_eq!(Current.parse("10.0100"), Some(100_100));
    }

    #[test]
    fn limits_apply_after_rounding() {
        let limits = (0, 32_050);
        assert_eq!(Voltage.within(0.1 * 3.0, limits), Ok(300));
        assert_eq!(Voltage.within(32.0504, limits), Ok(32_050));
        for value in [-0.1, 32.051, 1e300, f64::NAN] {
            assert!(Voltage.within(value, limits).is_err(), "{value}");
        }
        assert_eq!(Current.value(28_670), 2.867);
    }

    #[test]
    fn rejects_damaged_replies() {
        for reply in ["", "OUTP1", "nan", "inf", "28.000\n3.0000", "9999"] {
            assert_eq!(Voltage.parse(reply), None, "{reply:?}");
        }
        assert_eq!(Voltage.parse("-0.002"), Some(0));
    }
}
