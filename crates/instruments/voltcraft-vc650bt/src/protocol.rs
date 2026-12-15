// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Frames exchanged with the meter, see `PROTOCOL.md`. No I/O here.

const HEADER: [u8; 2] = [0xAB, 0xCD];
/// Type and checksum, which the length byte includes.
const OVERHEAD: usize = 3;
/// More than the longest frame of the meter, to get out of garbage quickly.
const MAX_LENGTH: usize = 64;

const LIVE_DATA: u8 = 0x01;
const RESULT: u8 = 0xFF;

/// Remote equivalents of the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Command {
    /// Store a value every second.
    SeriesLog = 0x41,
    ExitMaxMin = 0x43,
    ClearMemory = 0x45,
    /// Switches to manual ranging, then to the next range.
    Range = 0x46,
    AutoRange = 0x47,
    Rel = 0x48,
    /// Max, min, average and around again.
    MaxMin = 0x49,
    Hold = 0x4A,
    Light = 0x4B,
    Shift = 0x4C,
    Comp = 0x4D,
    Save = 0x4E,
    ClearCompMemory = 0x4F,
    PassBeep = 0x5B,
    NgBeep = 0x5C,
}

impl Command {
    pub fn frame(self) -> Vec<u8> {
        frame(self as u8, &[])
    }
}

/// A complete frame with header, length and checksum.
pub fn frame(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut frame = HEADER.to_vec();
    frame.push((data.len() + OVERHEAD) as u8);
    frame.push(kind);
    frame.extend_from_slice(data);
    frame.extend(checksum(&frame).to_be_bytes());
    frame
}

fn checksum(bytes: &[u8]) -> u16 {
    bytes.iter().map(|b| u16::from(*b)).sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    Live(Reading),
    /// Answer to a command, 0 for success.
    Result(u8),
    /// Anything else, with its type.
    Other(u8),
}

/// Finds frames in the received bytes.
#[derive(Default)]
pub struct Parser {
    buffer: Vec<u8>,
}

impl Parser {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Message> {
        self.buffer.extend_from_slice(bytes);
        let mut messages = Vec::new();
        let mut rest = &self.buffer[..];
        while rest.len() > 2 {
            let length = usize::from(rest[2]);
            if rest[..2] != HEADER || !(OVERHEAD..=MAX_LENGTH).contains(&length) {
                rest = &rest[1..];
                continue;
            }
            let end = 3 + length;
            if rest.len() < end {
                break;
            }
            let (content, sum) = rest[..end].split_at(end - 2);
            if checksum(content).to_be_bytes() != sum {
                rest = &rest[1..];
                continue;
            }
            let data = &content[4..];
            messages.push(match (content[3], data) {
                (RESULT, [result]) => Message::Result(*result),
                (kind, _) => match Reading::new(data) {
                    Some(reading) if kind == LIVE_DATA => Message::Live(reading),
                    _ => Message::Other(kind),
                },
            });
            rest = &rest[end..];
        }
        self.buffer = rest.to_vec();
        messages
    }
}

/// Stops of the rotary switch, clockwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    VoltsAc,
    VoltsDc,
    Millivolts,
    Resistance,
    Capacitance,
    Frequency,
    MicroAmps,
    MilliAmps,
    Amps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    VoltsDc,
    VoltsAcDc,
    MillivoltsDc,
    Frequency,
    DutyCycle,
    VoltsAc,
    Resistance,
    Diode,
    Continuity,
    Capacitance,
    Celsius,
    Fahrenheit,
    MicroAmpsDc,
    MicroAmpsAc,
    MilliAmpsDc,
    MilliAmpsAc,
    AmpsDc,
    AmpsAc,
    VoltsAcLowPass,
}

impl Function {
    /// In the order of their codes.
    pub const ALL: [Function; 19] = [
        Function::VoltsDc,
        Function::VoltsAcDc,
        Function::MillivoltsDc,
        Function::Frequency,
        Function::DutyCycle,
        Function::VoltsAc,
        Function::Resistance,
        Function::Diode,
        Function::Continuity,
        Function::Capacitance,
        Function::Celsius,
        Function::Fahrenheit,
        Function::MicroAmpsDc,
        Function::MicroAmpsAc,
        Function::MilliAmpsDc,
        Function::MilliAmpsAc,
        Function::AmpsDc,
        Function::AmpsAc,
        Function::VoltsAcLowPass,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Function::VoltsDc => "DC voltage",
            Function::VoltsAcDc => "AC+DC voltage",
            Function::MillivoltsDc => "DC millivolts",
            Function::Frequency => "frequency",
            Function::DutyCycle => "duty cycle",
            Function::VoltsAc => "AC voltage",
            Function::Resistance => "resistance",
            Function::Diode => "diode",
            Function::Continuity => "continuity",
            Function::Capacitance => "capacitance",
            Function::Celsius | Function::Fahrenheit => "temperature",
            Function::MicroAmpsDc | Function::MilliAmpsDc | Function::AmpsDc => "DC current",
            Function::MicroAmpsAc | Function::MilliAmpsAc | Function::AmpsAc => "AC current",
            Function::VoltsAcLowPass => "AC voltage, low pass",
        }
    }

    pub fn position(self) -> Position {
        match self {
            Function::VoltsAc | Function::VoltsAcLowPass => Position::VoltsAc,
            Function::VoltsDc | Function::VoltsAcDc => Position::VoltsDc,
            Function::MillivoltsDc | Function::Celsius | Function::Fahrenheit => {
                Position::Millivolts
            }
            Function::Resistance | Function::Diode | Function::Continuity => Position::Resistance,
            Function::Capacitance => Position::Capacitance,
            Function::Frequency | Function::DutyCycle => Position::Frequency,
            Function::MicroAmpsDc | Function::MicroAmpsAc => Position::MicroAmps,
            Function::MilliAmpsDc | Function::MilliAmpsAc => Position::MilliAmps,
            Function::AmpsDc | Function::AmpsAc => Position::Amps,
        }
    }

    pub fn ac(self) -> bool {
        matches!(
            self,
            Function::VoltsAc
                | Function::VoltsAcDc
                | Function::VoltsAcLowPass
                | Function::MicroAmpsAc
                | Function::MilliAmpsAc
                | Function::AmpsAc
        )
    }

    pub fn dc(self) -> bool {
        matches!(
            self,
            Function::VoltsDc
                | Function::VoltsAcDc
                | Function::MillivoltsDc
                | Function::MicroAmpsDc
                | Function::MilliAmpsDc
                | Function::AmpsDc
        )
    }

    /// Full scale and unit of each range.
    fn ranges(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Function::VoltsDc
            | Function::VoltsAcDc
            | Function::VoltsAc
            | Function::VoltsAcLowPass => &[("4", "V"), ("40", "V"), ("400", "V"), ("1000", "V")],
            Function::MillivoltsDc => &[("400", "mV")],
            Function::Frequency => &[
                ("40", "Hz"),
                ("400", "Hz"),
                ("4", "kHz"),
                ("40", "kHz"),
                ("400", "kHz"),
                ("4", "MHz"),
                ("40", "MHz"),
                ("400", "MHz"),
            ],
            Function::DutyCycle => &[("", "%")],
            Function::Resistance => &[
                ("400", "Ω"),
                ("4", "kΩ"),
                ("40", "kΩ"),
                ("400", "kΩ"),
                ("4", "MΩ"),
                ("40", "MΩ"),
            ],
            Function::Diode => &[("4", "V")],
            Function::Continuity => &[("400", "Ω")],
            Function::Capacitance => &[
                ("40", "nF"),
                ("400", "nF"),
                ("4", "µF"),
                ("40", "µF"),
                ("400", "µF"),
                ("4000", "µF"),
                ("40", "mF"),
            ],
            Function::Celsius => &[("1000", "°C")],
            Function::Fahrenheit => &[("", "°F")],
            Function::MicroAmpsDc | Function::MicroAmpsAc => &[("400", "µA"), ("4000", "µA")],
            Function::MilliAmpsDc | Function::MilliAmpsAc => &[("40", "mA"), ("400", "mA")],
            Function::AmpsDc | Function::AmpsAc => &[("10", "A")],
        }
    }
}

/// What the meter shows: function, range, four display fields, status bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading([u8; 33]);

macro_rules! flags {
    ($($(#[$doc:meta])* $name:ident: $byte:literal $bit:literal;)*) => {
        $($(#[$doc])* pub fn $name(&self) -> bool { self.0[$byte] & 1 << $bit != 0 })*
    };
}

impl Reading {
    /// `None` if this cannot be what the protocol describes.
    pub fn new(data: &[u8]) -> Option<Self> {
        let data: [u8; 33] = data.try_into().ok()?;
        let valid = usize::from(data[0]) < Function::ALL.len()
            && (b'0'..=b'7').contains(&data[1])
            && data[2..26].iter().all(|c| (b' '..=b'~').contains(c))
            && data[26..32].iter().all(|status| status >> 4 == 3);
        valid.then_some(Self(data))
    }

    pub fn function(&self) -> Function {
        Function::ALL[usize::from(self.0[0])]
    }

    fn range(&self) -> Option<(&'static str, &'static str)> {
        let index = usize::from(self.0[1] - b'0');
        let ranges = self.function().ranges();
        // With only one range, the index has no documented meaning.
        match ranges {
            [only] => Some(*only),
            _ => ranges.get(index).copied(),
        }
    }

    /// Upper end of the range, in [`Self::unit`]. Empty if unknown.
    pub fn full_scale(&self) -> &'static str {
        self.range().map_or("", |(full_scale, _)| full_scale)
    }

    pub fn unit(&self) -> &'static str {
        self.range().map_or("", |(_, unit)| unit)
    }

    /// [`Self::unit`] without prefix, and the exponent of the prefix.
    fn split_unit(&self) -> (&'static str, i32) {
        let unit = self.unit();
        for (prefix, exponent) in [('n', -9), ('µ', -6), ('m', -3), ('k', 3), ('M', 6)] {
            if let Some(base) = unit.strip_prefix(prefix) {
                return (base, exponent);
            }
        }
        (unit, 0)
    }

    pub fn base_unit(&self) -> &'static str {
        self.split_unit().0
    }

    /// The large digits in [`Self::base_unit`], infinite if out of range.
    /// `None` if this is not a number or the unit is not known.
    pub fn value(&self) -> Option<f64> {
        let (unit, exponent) = self.split_unit();
        if unit.is_empty() {
            return None;
        }
        if self.overload() {
            let sign = if self.negative() { -1.0 } else { 1.0 };
            return Some(sign * f64::INFINITY);
        }
        let digits = self.main().trim();
        if !digits.ends_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        // Lets the parser do the rounding.
        let value: f64 = format!("{digits}e{exponent}").parse().ok()?;
        Some(value)
    }

    pub fn has_auto_range(&self) -> bool {
        self.function().ranges().len() > 1
    }

    fn text(&self, start: usize, length: usize) -> &str {
        // `new` only lets ASCII pass.
        std::str::from_utf8(&self.0[start..start + length]).unwrap_or_default()
    }

    /// The large digits, with leading sign.
    pub fn main(&self) -> &str {
        self.text(2, 7)
    }

    /// The small digits at the top right, with leading sign.
    pub fn second(&self) -> &str {
        self.text(9, 7)
    }

    /// The small digits at the top left, which count the stored values.
    pub fn counter(&self) -> &str {
        self.text(16, 7)
    }

    /// Length of the bar graph, 0 to 40. `None` if it is not used.
    pub fn bar(&self) -> Option<u8> {
        let length = self.text(24, 2).trim().parse().ok()?;
        self.bar_enabled().then_some(std::cmp::min(length, 40))
    }

    pub fn bar_negative(&self) -> bool {
        self.0[23] == b'-'
    }

    flags! {
        comp_max: 26 0;
        comp_min: 26 1;
        negative: 26 2;
        second_negative: 26 3;
        rel: 27 0;
        avg: 27 1;
        min: 27 2;
        max: 27 3;
        hold: 28 0;
        manual: 28 1;
        overload: 28 2;
        auto_power_off: 29 0;
        warning: 29 1;
        /// Always on at the tested meter, so it says nothing about the backlight.
        light: 29 2;
        low_battery: 29 3;
        /// Otherwise the threshold determination is "inner".
        comp_outer: 30 0;
        comp_pass: 30 1;
        comp: 30 2;
        wrong_jack: 30 3;
        memory: 31 0;
        memory_cleared: 31 2;
        setup: 32 1;
        bar_enabled: 32 3;
        pass_beep: 32 4;
        ng_beep: 32 5;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both received from a real VC650BT.
    const ZERO: &str = "ab cd 24 01 00 30 20 30 2e 30 30 30 30 20 20 20 20 20 20 20 20 20 20 30 30 30 30 20 30 30 30 30 30 35 30 31 08 06 b9";
    const NEGATIVE: &str = "ab cd 24 01 00 30 2d 30 2e 30 30 30 34 20 20 20 20 20 20 20 20 20 20 30 30 30 30 2d 30 30 34 30 30 35 30 31 08 06 db";

    fn real(hex: &str) -> Vec<u8> {
        hex.split(' ')
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect()
    }

    fn zero() -> Vec<u8> {
        real(ZERO)
    }

    fn one(bytes: &[u8]) -> Reading {
        match Parser::default().push(bytes)[..] {
            [Message::Live(reading)] => reading,
            ref other => panic!("{other:?}"),
        }
    }

    #[test]
    fn decodes_real_frames() {
        let r = one(&zero());
        assert_eq!(r.function(), Function::VoltsDc);
        assert_eq!(r.function().position(), Position::VoltsDc);
        assert_eq!((r.main(), r.second()), (" 0.0000", "       "));
        assert_eq!((r.counter(), r.bar()), ("   0000", Some(0)));
        assert_eq!((r.full_scale(), r.unit()), ("4", "V"));
        assert!(r.auto_power_off() && r.light() && r.memory());
        assert!(!r.negative() && !r.manual() && !r.hold() && !r.comp());

        let r = one(&real(NEGATIVE));
        assert_eq!(r.main(), "-0.0004");
        assert!(r.negative() && r.bar_negative());
    }

    #[test]
    fn finds_frames_in_pieces_and_garbage() {
        let mut stream = b"\x00\xab\xcd\xab".to_vec();
        stream.extend(zero());
        stream.extend(frame(RESULT, &[0]));
        let mut broken = zero();
        broken[10] ^= 1;
        stream.extend(broken);
        stream.extend(real(NEGATIVE));
        let mut parser = Parser::default();
        let messages: Vec<_> = stream.iter().flat_map(|b| parser.push(&[*b])).collect();
        assert_eq!(
            messages,
            [
                Message::Live(one(&zero())),
                Message::Result(0),
                Message::Live(one(&real(NEGATIVE))),
            ]
        );
    }

    #[test]
    fn rejects_impossible_values() {
        for (index, value) in [(0, 0x13), (1, b'8'), (3, 0x07), (26, 0x05)] {
            let mut data = zero()[4..37].to_vec();
            data[index] = value;
            assert_eq!(Reading::new(&data), None, "byte {index}");
        }
    }

    #[test]
    fn command_frames() {
        // This switched HOLD on at the real meter.
        assert_eq!(Command::Hold.frame(), real("ab cd 03 4a 01 c5"));
    }

    #[test]
    fn values_have_no_prefix() {
        assert_eq!(one(&real(NEGATIVE)).value(), Some(-0.0004));
        let reading = |function, range, digits: &[u8; 7], status| {
            let mut data = zero()[4..37].to_vec();
            data[0] = function;
            data[1] = range;
            data[2..9].copy_from_slice(digits);
            data[28] = status;
            let r = Reading::new(&data).unwrap();
            (r.value(), r.base_unit())
        };
        assert_eq!(reading(6, b'4', b" 1.2345", b'0'), (Some(1.2345e6), "Ω"));
        assert_eq!(reading(12, b'0', b"-123.45", b'0'), (Some(-123.45e-6), "A"));
        assert_eq!(
            reading(6, b'0', b"   OL  ", b'4'),
            (Some(f64::INFINITY), "Ω")
        );
        assert_eq!(
            reading(0, b'0', b"  ----  "[..7].try_into().unwrap(), b'0').0,
            None
        );
        assert_eq!(reading(6, b'6', b" 1.2345", b'0').0, None);
    }

    #[test]
    fn range_decides_unit() {
        let mut data = zero()[4..37].to_vec();
        data[..2].copy_from_slice(&[0x06, b'5']);
        let r = Reading::new(&data).unwrap();
        assert_eq!((r.full_scale(), r.unit()), ("40", "MΩ"));
        // Not documented for resistance.
        data[1] = b'6';
        assert_eq!(Reading::new(&data).unwrap().unit(), "");
    }
}
