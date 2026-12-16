// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Commands and replies. See `PROTOCOL.md`.

use labman_core::{ParameterError, to_fixed_point};

/// Values are fixed point numbers in the resolution of the display, so that
/// what we send, read back and show never differs by rounding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quantity {
    /// In 10 mV
    Voltage,
    /// In 1 mA
    Current,
}

impl Quantity {
    pub fn max(self) -> u32 {
        match self {
            Quantity::Voltage => 30_00,
            Quantity::Current => 5_000,
        }
    }

    fn decimals(self) -> usize {
        match self {
            Quantity::Voltage => 2,
            Quantity::Current => 3,
        }
    }

    fn unit(self) -> u32 {
        10_u32.pow(self.decimals() as u32)
    }

    /// In V or A.
    pub fn value(self, value: u32) -> f64 {
        f64::from(value) / f64::from(self.unit())
    }

    /// The reverse of [`Self::value`], rounded.
    pub fn from_value(self, value: f64) -> Result<u32, ParameterError> {
        to_fixed_point(value, self.unit(), (0, self.max()))
    }

    /// As displayed and transmitted: `12.34` or `1.234`.
    pub fn format(self, value: u32) -> String {
        let decimals = self.decimals();
        let digits = format!("{value:04}");
        let (integer, fraction) = digits.split_at(digits.len() - decimals);
        format!("{integer}.{fraction}")
    }

    /// Anything after the five expected characters is ignored, since firmware
    /// 2.0 appends a stray byte to the current setting.
    pub fn parse(self, reply: &[u8]) -> Option<u32> {
        let text = std::str::from_utf8(reply.get(..5)?).ok()?;
        let (integer, fraction) = text.split_once('.')?;
        if fraction.len() != self.decimals() {
            return None;
        }
        let digits = [integer, fraction].concat();
        // `parse` alone would accept a sign.
        digits
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| digits.parse().ok())?
    }

    pub fn set_command(self, value: u32) -> String {
        let name = match self {
            Quantity::Voltage => "VSET1",
            Quantity::Current => "ISET1",
        };
        format!("{name}:{}", self.format(value))
    }
}

/// Reply to `STATUS?`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status(pub u8);

impl Status {
    pub fn output(self) -> bool {
        self.0 & 0x40 != 0
    }

    /// Constant voltage as opposed to constant current. Only meaningful while
    /// the output is on.
    pub fn constant_voltage(self) -> bool {
        self.0 & 0x01 != 0
    }

    pub fn constant_current(self) -> bool {
        self.output() && !self.constant_voltage()
    }

    pub fn beep(self) -> bool {
        self.0 & 0x10 != 0
    }
}

pub fn is_ka3005p(identification: &[u8]) -> bool {
    // "KORADKA3005PV2.0" or "KORAD KA3005P V5.8 SN:..."
    let text: String = String::from_utf8_lossy(identification)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    text.starts_with("KORADKA3005P")
}

/// Only newer supplies tell it.
pub fn serial_number(identification: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(identification);
    let (_, serial) = text.split_once("SN:")?;
    let serial = serial.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    (!serial.is_empty()).then(|| serial.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Quantity::*;

    #[test]
    fn formats_settings() {
        assert_eq!(Voltage.set_command(5), "VSET1:00.05");
        assert_eq!(Voltage.set_command(2800), "VSET1:28.00");
        assert_eq!(Current.set_command(5), "ISET1:0.005");
        assert_eq!(Current.set_command(5000), "ISET1:5.000");
    }

    #[test]
    fn limits_apply_after_rounding() {
        assert_eq!(Voltage.from_value(0.1 * 3.0), Ok(30));
        assert_eq!(Voltage.from_value(30.004), Ok(3000));
        assert_eq!(Current.value(1234), 1.234);
        for value in [-0.1, 30.01, f64::NAN] {
            assert!(Voltage.from_value(value).is_err(), "{value}");
        }
    }

    /// Replies recorded from a KA3005P with firmware 2.0.
    #[test]
    fn parses_recorded_replies() {
        assert!(is_ka3005p(b"KORADKA3005PV2.0\0"));
        assert_eq!(serial_number(b"KORADKA3005PV2.0\0"), None);
        assert_eq!(Voltage.parse(b"28.00"), Some(2800));
        assert_eq!(Current.parse(b"3.000K"), Some(3000));
        assert_eq!(Voltage.parse(b"00.00"), Some(0));
        assert!(!Status(0x10).output() && Status(0x10).beep());
    }

    /// Not recorded, see `PROTOCOL.md`.
    #[test]
    fn newer_supplies_tell_their_serial_number() {
        let reply = b"KORAD KA3005P V5.8 SN:01234567\0";
        assert!(is_ka3005p(reply));
        assert_eq!(serial_number(reply).as_deref(), Some("01234567"));
    }

    #[test]
    fn rejects_damaged_replies() {
        for reply in [
            &b""[..],
            b"28.0",
            b"2.800",
            b"-1.00",
            b"+1.00",
            b"ab.cd",
            b"\xff8.00",
        ] {
            assert_eq!(Voltage.parse(reply), None, "{reply:?}");
        }
        assert!(!is_ka3005p(b"KORADKA6003PV2.0"));
        assert!(!is_ka3005p(b""));
    }
}
