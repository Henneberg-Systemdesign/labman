// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Decoding of the meter's LCD dump. See `PROTOCOL.md`.

pub const FRAME_LEN: usize = 10;
const SYNC: u8 = 0xA5;

/// Segments of one digit, in the bit order used by the meter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Digit(u8);

impl Digit {
    /// Segments a to g.
    pub fn segments(self) -> [bool; 7] {
        [0x10, 0x01, 0x04, 0x08, 0x40, 0x20, 0x02].map(|bit| self.0 & bit != 0)
    }

    pub fn to_char(self) -> Option<char> {
        Some(match self.0 {
            0x00 => ' ',
            0x7D => '0',
            0x05 => '1',
            0x5B => '2',
            0x1F => '3',
            0x27 => '4',
            0x3E => '5',
            0x7E => '6',
            0x15 => '7',
            0x7F => '8',
            0x3F => '9',
            0x68 => 'L',
            0x02 => '-',
            _ => return None,
        })
    }
}

/// Position of the rotary switch, clockwise from `10A`. Both OFF positions are
/// the same to us.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Amps10,
    MilliAmps,
    MicroAmps,
    HzDuty,
    DiodeContinuity,
    Capacitance,
    Resistance,
    Temperature,
    VoltsDc,
    VoltsAc,
    Off,
}

/// One copy of the meter's display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Display([u8; FRAME_LEN]);

macro_rules! symbols {
    ($($name:ident = $byte:literal, $mask:literal;)*) => {
        $(pub fn $name(&self) -> bool { self.0[$byte] & $mask != 0 })*
    };
}

impl Display {
    symbols! {
        negative   = 2, 0x80;
        ac         = 2, 0x08;
        dc         = 2, 0x04;
        auto       = 2, 0x02;
        farad      = 6, 0x80;
        ohm        = 6, 0x40;
        rel        = 6, 0x20;
        hold       = 6, 0x10;
        milli      = 7, 0x80;
        percent    = 7, 0x40;
        mega       = 7, 0x20;
        continuity = 7, 0x10;
        micro      = 7, 0x08;
        nano       = 7, 0x04;
        kilo       = 7, 0x02;
        diode      = 7, 0x01;
        fahrenheit = 8, 0x80;
        celsius    = 8, 0x40;
        ampere     = 8, 0x08;
        volt       = 8, 0x04;
        hertz      = 8, 0x02;
        battery    = 8, 0x01;
        min        = 9, 0x04;
        max        = 9, 0x02;
    }

    pub fn digits(&self) -> [Digit; 4] {
        std::array::from_fn(|i| Digit(self.0[i + 2] & 0x70 | self.0[i + 3] & 0x0F))
    }

    /// Decimal point after digit 0, 1 or 2.
    pub fn point_after(&self, digit: usize) -> bool {
        digit < 3 && self.0[digit + 3] & 0x80 != 0
    }

    /// Displayed number without decimal point, `None` for "OL" and the like.
    pub fn counts(&self) -> Option<u32> {
        let mut counts = None;
        for digit in self.digits() {
            match digit.to_char()? {
                ' ' if counts.is_none() => {}
                c => counts = Some(counts.unwrap_or(0) * 10 + c.to_digit(10)?),
            }
        }
        counts
    }

    pub fn overload(&self) -> bool {
        self.digits().iter().any(|d| d.to_char() == Some('L'))
    }

    /// Number of bar graph segments that are on, of 60. Calculated, since the
    /// meter does not transmit it. `None` if the meter shows no bar graph, or
    /// if it cannot be known because the digits are not the live reading.
    pub fn bar(&self) -> Option<u32> {
        let has_bar = (self.volt() && !self.diode()) || self.ampere() || self.ohm();
        let live = !(self.hold() || self.rel() || self.min() || self.max());
        if !has_bar || !live {
            None
        } else if self.overload() {
            Some(60)
        } else {
            self.counts().map(|counts| (counts / 100).min(60))
        }
    }

    /// Switch position these symbols belong to.
    pub fn position(&self) -> Option<Position> {
        Some(if self.celsius() || self.fahrenheit() {
            Position::Temperature
        } else if self.farad() {
            Position::Capacitance
        } else if self.hertz() || self.percent() {
            Position::HzDuty
        } else if self.diode() || self.continuity() {
            Position::DiodeContinuity
        } else if self.ohm() {
            Position::Resistance
        } else if self.ampere() {
            if self.micro() {
                Position::MicroAmps
            } else if self.milli() {
                Position::MilliAmps
            } else {
                Position::Amps10
            }
        } else if self.volt() && self.ac() {
            Position::VoltsAc
        } else if self.volt() && self.dc() {
            Position::VoltsDc
        } else {
            return None;
        })
    }

    /// The digits as shown, without sign. Unknown ones are question marks.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for (index, digit) in self.digits().into_iter().enumerate() {
            text.push(digit.to_char().unwrap_or('?'));
            if self.point_after(index) {
                text.push('.');
            }
        }
        text
    }

    /// What is measured, in the same words as for other meters.
    pub fn function(&self) -> Option<&'static str> {
        Some(match self.position()? {
            Position::Temperature => "temperature",
            Position::Capacitance => "capacitance",
            Position::HzDuty if self.percent() => "duty cycle",
            Position::HzDuty => "frequency",
            Position::DiodeContinuity if self.diode() => "diode",
            Position::DiodeContinuity => "continuity",
            Position::Resistance => "resistance",
            Position::VoltsDc => "DC voltage",
            Position::VoltsAc => "AC voltage",
            Position::MicroAmps | Position::MilliAmps | Position::Amps10 => {
                if self.ac() {
                    "AC current"
                } else if self.dc() {
                    "DC current"
                } else {
                    return None;
                }
            }
            Position::Off => return None,
        })
    }

    /// Without prefix.
    pub fn base_unit(&self) -> Option<&'static str> {
        [
            (self.celsius(), "°C"),
            (self.fahrenheit(), "°F"),
            (self.farad(), "F"),
            (self.percent(), "%"),
            (self.hertz(), "Hz"),
            (self.ohm(), "Ω"),
            (self.ampere(), "A"),
            (self.volt(), "V"),
        ]
        .into_iter()
        .find_map(|(shown, unit)| shown.then_some(unit))
    }

    /// The reading in [`Self::base_unit`], infinite if out of range. `None` if
    /// this is not a number or there is no unit.
    pub fn value(&self) -> Option<f64> {
        self.base_unit()?;
        let sign = if self.negative() { "-" } else { "" };
        if self.overload() {
            return format!("{sign}inf").parse().ok();
        }
        let exponent = [
            (self.nano(), -9),
            (self.micro(), -6),
            (self.milli(), -3),
            (self.kilo(), 3),
            (self.mega(), 6),
        ]
        .into_iter()
        .find_map(|(shown, exponent)| shown.then_some(exponent))
        .unwrap_or(0);
        // Lets the parser do the rounding.
        let text = self.text();
        format!("{sign}{}e{exponent}", text.trim()).parse().ok()
    }

    /// Could this really be a display, or is it noise that happens to start
    /// with the sync bytes?
    pub fn is_plausible(&self) -> bool {
        self.digits().iter().all(|d| d.to_char().is_some())
    }
}

/// Finds frames in the received byte stream.
#[derive(Default)]
pub struct Parser {
    buffer: Vec<u8>,
}

impl Parser {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Display> {
        self.buffer.extend_from_slice(bytes);
        let mut frames = Vec::new();
        let mut rest = self.buffer.as_slice();
        loop {
            match rest {
                [SYNC, SYNC, ..] => {
                    let Some((frame, tail)) = rest.split_first_chunk() else {
                        break;
                    };
                    frames.push(Display(*frame));
                    rest = tail;
                }
                [] | [SYNC] => break,
                [_, tail @ ..] => rest = tail,
            }
        }
        self.buffer = rest.to_vec();
        frames
    }

    /// Forget a partial frame. To be called in the pause between two frames,
    /// which guarantees that the parser finds back to the frame start.
    pub fn reset(&mut self) {
        self.buffer.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// +12.34 V DC, AUTO. Assembled by hand from the table in PROTOCOL.md.
    const DC_12_34: [u8; 10] = [0xA5, 0xA5, 0x06, 0x55, 0x9B, 0x2F, 0x07, 0x00, 0x04, 0x00];

    /// Blank digits with the given symbol bytes.
    fn symbols(b2: u8, b6: u8, b7: u8, b8: u8) -> Display {
        Display([SYNC, SYNC, b2, 0, 0, 0, b6, b7, b8, 0])
    }

    #[test]
    fn decodes_reading() {
        let d = Display(DC_12_34);
        assert_eq!(d.text(), "12.34");
        assert_eq!(d.counts(), Some(1234));
        assert_eq!(d.bar(), Some(12));
        assert_eq!(d.position(), Some(Position::VoltsDc));
        assert!(d.dc() && d.auto() && d.volt());
        assert!(!d.negative() && !d.ac() && !d.hold() && !d.battery());
    }

    #[test]
    fn decodes_overload() {
        // Blank, 0, L, blank with MΩ.
        let d = Display([0xA5, 0xA5, 0x02, 0x70, 0x6D, 0x08, 0x40, 0x20, 0, 0]);
        assert_eq!(d.text(), " 0L ");
        assert!(d.overload() && d.is_plausible());
        assert_eq!(d.counts(), None);
        assert_eq!(d.bar(), Some(60));
        assert_eq!(d.position(), Some(Position::Resistance));
    }

    /// Recorded from a real meter with open leads in the Ω position.
    #[test]
    fn decodes_recorded_frame() {
        let d = Display([0xA5, 0xA5, 0x03, 0x70, 0xED, 0x08, 0x40, 0x20, 0x00, 0x00]);
        assert_eq!(d.text(), " 0.L ");
        assert!(d.is_plausible() && d.overload());
        assert!(d.auto() && d.mega() && d.ohm());
        assert_eq!(d.position(), Some(Position::Resistance));
    }

    #[test]
    fn derives_every_switch_position() {
        use Position::*;
        let cases = [
            (symbols(0x08, 0, 0, 0x04), VoltsAc),
            (symbols(0x04, 0, 0x80, 0x04), VoltsDc),
            (symbols(0, 0, 0, 0x40), Temperature),
            (symbols(0, 0, 0, 0x80), Temperature),
            (symbols(0, 0x40, 0x02, 0), Resistance),
            (symbols(0, 0x80, 0x04, 0), Capacitance),
            (symbols(0x04, 0, 0x01, 0x04), DiodeContinuity),
            (symbols(0, 0x40, 0x10, 0), DiodeContinuity),
            (symbols(0, 0, 0x02, 0x02), HzDuty),
            (symbols(0, 0, 0x40, 0), HzDuty),
            (symbols(0x04, 0, 0x08, 0x08), MicroAmps),
            (symbols(0x08, 0, 0x80, 0x08), MilliAmps),
            (symbols(0x04, 0, 0, 0x08), Amps10),
        ];
        for (display, position) in cases {
            assert_eq!(display.position(), Some(position), "{display:02x?}");
        }
        assert_eq!(symbols(0, 0, 0, 0).position(), None);
    }

    #[test]
    fn values_have_no_prefix() {
        let frame = |b: [u8; 8]| {
            let d = Display([&[SYNC, SYNC], &b[..]].concat().try_into().unwrap());
            (d.value(), d.base_unit(), d.function())
        };
        for (bytes, value, unit, function) in [
            (
                [0x06, 0x55, 0x9B, 0x2F, 0x07, 0x00, 0x04, 0x00],
                12.34,
                "V",
                "DC voltage",
            ),
            (
                [0xA6, 0x17, 0x3F, 0xFF, 0x0D, 0x80, 0x04, 0x00],
                -0.439,
                "V",
                "DC voltage",
            ),
            (
                [0x5A, 0x1B, 0x7F, 0x8D, 0x05, 0x00, 0x04, 0x00],
                230.1,
                "V",
                "AC voltage",
            ),
            (
                [0x00, 0x00, 0x50, 0x1B, 0x0F, 0x00, 0x40, 0x00],
                23.0,
                "°C",
                "temperature",
            ),
            (
                [0x00, 0x55, 0x9B, 0x2F, 0x87, 0x04, 0x00, 0x00],
                12.34e-9,
                "F",
                "capacitance",
            ),
            (
                [0x06, 0x55, 0x1B, 0xAF, 0x07, 0x08, 0x08, 0x00],
                123.4e-6,
                "A",
                "DC current",
            ),
            (
                [0x02, 0x70, 0x6D, 0x08, 0x40, 0x20, 0x00, 0x00],
                f64::INFINITY,
                "Ω",
                "resistance",
            ),
        ] {
            let expected = (Some(value), Some(unit), Some(function));
            assert_eq!(frame(bytes), expected, "{bytes:02x?}");
        }
        // Blank digits, and digits without unit.
        assert_eq!(symbols(0x04, 0, 0, 0x04).value(), None);
        assert_eq!(
            frame([0, 0x55, 0x9B, 0x2F, 0x07, 0, 0, 0]),
            (None, None, None)
        );
    }

    #[test]
    fn bar_only_for_live_readings() {
        let mut held = DC_12_34;
        held[6] |= 0x10;
        assert_eq!(Display(held).bar(), None);
    }

    #[test]
    fn parser_handles_any_split() {
        let stream = [&[0x00, 0xA5, 0x12][..], &DC_12_34, &DC_12_34].concat();
        for size in 1..stream.len() {
            let mut parser = Parser::default();
            let frames: Vec<_> = stream.chunks(size).flat_map(|c| parser.push(c)).collect();
            assert_eq!(frames, [Display(DC_12_34); 2], "chunk size {size}");
        }
    }

    #[test]
    fn parser_recovers_after_pause() {
        let mut parser = Parser::default();
        assert!(parser.push(&DC_12_34[..7]).is_empty());
        parser.reset();
        assert_eq!(parser.push(&DC_12_34), [Display(DC_12_34)]);
    }
}
