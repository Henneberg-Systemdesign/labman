// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Where the keys, knobs and lights are, as the remote front panel of the
//! oscilloscope describes them at `/sfp`, in its pixels. The screen is at
//! [`SCREEN`].

/// Left, top, width and height.
pub type Area = [i32; 4];

pub const SCREEN: Area = [55, 41, 1280, 800];
/// Of the front.
pub const SIZE: [i32; 2] = [2110, 900];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Key,
    /// Pressing a knob.
    Push,
    Knob,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Control {
    /// As the oscilloscope calls it.
    pub id: &'static str,
    pub shape: Shape,
    /// For knobs a square around them.
    pub area: Area,
    /// A slash separates two lines.
    pub label: &'static str,
}

const fn control(id: &'static str, shape: Shape, area: Area, label: &'static str) -> Control {
    Control {
        id,
        shape,
        area,
        label,
    }
}

pub static CONTROLS: [Control; 43] = [
    control("ZOOM", Shape::Key, [1448, 68, 75, 50], "ZOOM"),
    control("HORIZONTAL", Shape::Key, [1448, 169, 75, 50], "HORIZ."),
    control("AQUIRE", Shape::Key, [1448, 269, 75, 50], "ACQUIRE"),
    control("HPOS", Shape::Knob, [1606, 74, 68, 68], ""),
    control("HPOSBTN", Shape::Push, [1623, 91, 34, 34], ""),
    control("HSCALE", Shape::Knob, [1594, 238, 92, 92], ""),
    control("HFINE", Shape::Push, [1617, 261, 46, 46], ""),
    control("CH1", Shape::Key, [1448, 396, 75, 50], "CH1"),
    control("CH2", Shape::Key, [1448, 499, 75, 50], "CH2"),
    control("CH3", Shape::Key, [1448, 601, 75, 50], "CH3"),
    control("CH4", Shape::Key, [1448, 704, 75, 50], "CH4"),
    control("LOGIC", Shape::Key, [1448, 806, 75, 50], "LOGIC"),
    control("REF", Shape::Key, [1553, 806, 75, 50], "REF"),
    control("MATH", Shape::Key, [1659, 806, 75, 50], "MATH"),
    control("VPOS", Shape::Knob, [1606, 439, 68, 68], ""),
    control("VPOSBTN", Shape::Push, [1623, 456, 34, 34], ""),
    control("VSCALE", Shape::Knob, [1594, 655, 92, 92], ""),
    control("VFINE", Shape::Push, [1617, 678, 46, 46], ""),
    control("TRIG_TYPE", Shape::Key, [1778, 68, 75, 50], "TYPE"),
    control("RUN_STOP", Shape::Key, [1989, 68, 75, 50], "RUN/STOP"),
    control("TRIG_SOURCE", Shape::Key, [1778, 142, 75, 50], "SOURCE"),
    control("TRIG_SINGLE", Shape::Key, [1989, 142, 75, 50], "SINGLE"),
    control(
        "TRIG_AUTO_NORM",
        Shape::Key,
        [1778, 215, 75, 50],
        "AUTO/NORM",
    ),
    control("TRIG_FORCE", Shape::Key, [1989, 215, 75, 50], "FORCE"),
    control("TLEVEL", Shape::Knob, [1887, 133, 68, 68], ""),
    control("TLEVELBTN", Shape::Push, [1904, 150, 34, 34], ""),
    control("FILE_PRINT", Shape::Key, [1778, 343, 75, 50], "FILE/PRINT"),
    control("SAVE_LOAD", Shape::Key, [1884, 343, 75, 50], "SAVE/LOAD"),
    control("AUTOSET", Shape::Key, [1989, 343, 75, 50], "AUTOSET"),
    control("TOUCH_LOCK", Shape::Key, [1778, 416, 75, 50], "TOUCH/LOCK"),
    control(
        "CLEAR_SCREEN",
        Shape::Key,
        [1884, 416, 75, 50],
        "CLEAR/SCREEN",
    ),
    control("PRESET", Shape::Key, [1989, 416, 75, 50], "PRESET"),
    control("UNI", Shape::Knob, [1875, 544, 92, 92], ""),
    control("SELECT", Shape::Push, [1898, 567, 46, 46], ""),
    control(
        "CURSORMEASURE",
        Shape::Key,
        [1778, 660, 75, 50],
        "CURSOR/MEAS.",
    ),
    control("AUTOMEASURE", Shape::Key, [1884, 660, 75, 50], "AUTO MEAS."),
    control(
        "INTENS_PERSIST",
        Shape::Key,
        [1989, 660, 75, 50],
        "INTENS./PERSIST",
    ),
    control("QUICKVIEW", Shape::Key, [1778, 733, 75, 50], "QUICK VIEW"),
    control("SEARCH", Shape::Key, [1884, 733, 75, 50], "SEARCH"),
    control("FFT", Shape::Key, [1989, 733, 75, 50], "FFT"),
    control("PROTOCOL", Shape::Key, [1778, 806, 75, 50], "PROTOCOL"),
    control("GENERATOR", Shape::Key, [1884, 806, 75, 50], "GEN."),
    control("APPLICATION", Shape::Key, [1989, 806, 75, 50], "APPS"),
];

/// Lights, with the area that they light up. Most of them are in keys.
pub static LIGHTS: [(&str, Area); 18] = [
    ("TRIGGERED", [1900, 65, 43, 21]),
    ("RUN_STOP", [1984, 63, 85, 60]),
    ("TRIGGERSOURCE", [1773, 137, 85, 60]),
    ("SINGLE", [1984, 137, 85, 60]),
    ("AUTO_NORM", [1773, 210, 85, 60]),
    ("CH1", [1443, 391, 85, 60]),
    ("CH2", [1443, 494, 85, 60]),
    ("CH3", [1443, 596, 85, 60]),
    ("CH4", [1443, 699, 85, 60]),
    ("LOGIC", [1443, 801, 85, 60]),
    ("REF", [1548, 801, 85, 60]),
    ("MATH", [1654, 801, 85, 60]),
    ("VERTPOS", [1585, 418, 110, 110]),
    ("VERTSCALE", [1578, 640, 125, 125]),
    ("TOUCH_LOCK", [1773, 411, 85, 60]),
    ("SCROLLBAR", [1773, 560, 85, 60]),
    ("PROTOCOL", [1773, 801, 85, 60]),
    ("GEN", [1879, 801, 85, 60]),
];

/// The key that a light is in, if it is in one.
pub fn key_of_light(light: &str) -> Option<&'static str> {
    let key = match light {
        "TRIGGERSOURCE" => "TRIG_SOURCE",
        "SINGLE" => "TRIG_SINGLE",
        "AUTO_NORM" => "TRIG_AUTO_NORM",
        "GEN" => "GENERATOR",
        "TRIGGERED" | "VERTPOS" | "VERTSCALE" | "SCROLLBAR" => return None,
        _ => light,
    };
    CONTROLS.iter().find(|c| c.id == key).map(|c| c.id)
}

/// Numbers of the controls and lights in the requests of the remote front
/// panel, read from its description, so that another firmware may order them
/// differently.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Numbers {
    /// Of [`CONTROLS`], and for knobs the steps of a full turn.
    controls: Vec<Option<(usize, u32)>>,
    /// Places of [`LIGHTS`] in the screenshots.
    lights: Vec<Option<usize>>,
}

impl Numbers {
    /// From the reply to `/sfp`, which is JSON with the arrays `buttons` and
    /// `leds` of objects with an `id`.
    pub fn parse(description: &str) -> Self {
        let objects = |name: &str| -> Vec<&str> {
            let Some(start) = description.find(&format!("\"{name}\"")) else {
                return Vec::new();
            };
            let rest = &description[start..];
            let end = rest.find(']').unwrap_or(rest.len());
            rest[..end].split('{').skip(1).collect()
        };
        let field = |object: &str, name: &str| -> Option<String> {
            let start = object.find(&format!("\"{name}\""))? + name.len() + 2;
            let value = object[start..].trim_start().strip_prefix(':')?.trim_start();
            let end = value.find([',', '}']).unwrap_or(value.len());
            Some(value[..end].trim().trim_matches('"').to_owned())
        };
        let buttons = objects("buttons");
        let leds = objects("leds");
        let position = |list: &[&str], id: &str| {
            list.iter()
                .position(|object| field(object, "id").as_deref() == Some(id))
        };
        Self {
            controls: CONTROLS
                .iter()
                .map(|control| {
                    let index = position(&buttons, control.id)?;
                    let steps = field(buttons[index], "h").and_then(|h| h.parse().ok());
                    Some((index, steps.unwrap_or(0)))
                })
                .collect(),
            lights: LIGHTS.iter().map(|(id, _)| position(&leds, id)).collect(),
        }
    }

    /// Of a control in [`CONTROLS`], and for knobs the steps of a full turn.
    pub fn control(&self, id: &str) -> Option<(usize, u32)> {
        let index = CONTROLS.iter().position(|c| c.id == id)?;
        *self.controls.get(index)?
    }

    /// How many lights the screenshots report.
    pub fn light_count(&self) -> usize {
        self.lights
            .iter()
            .flatten()
            .map(|n| n + 1)
            .max()
            .unwrap_or(0)
    }

    /// For each of [`LIGHTS`], where it is in the screenshots.
    pub fn lights(&self) -> &[Option<usize>] {
        &self.lights
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESCRIPTION: &str = include_str!("../tests/data/sfp.json");

    #[test]
    fn numbers_from_the_description() {
        let numbers = Numbers::parse(DESCRIPTION);
        assert_eq!(numbers.control("ZOOM"), Some((0, 50)));
        assert_eq!(numbers.control("CH1"), Some((7, 50)));
        assert_eq!(numbers.control("VSCALE"), Some((16, 15)));
        assert_eq!(numbers.control("VPOS"), Some((14, 180)));
        assert_eq!(numbers.control("APPLICATION"), Some((42, 50)));
        assert_eq!(numbers.control("NONE"), None);
        assert_eq!(numbers.light_count(), 18);
        assert_eq!(numbers.lights()[17], Some(17));
        assert!(CONTROLS.iter().all(|c| numbers.control(c.id).is_some()));
    }

    #[test]
    fn missing_ones_are_left_out() {
        let numbers = Numbers::parse(r#"{ "buttons": [ { "id":"CH2" } ], "leds": [] }"#);
        assert_eq!(numbers.control("CH2"), Some((0, 0)));
        assert_eq!(numbers.control("CH1"), None);
        assert_eq!(numbers.light_count(), 0);
        assert_eq!(Numbers::parse("").control("CH1"), None);
    }

    #[test]
    fn lights_in_keys() {
        assert_eq!(key_of_light("CH3"), Some("CH3"));
        assert_eq!(key_of_light("GEN"), Some("GENERATOR"));
        assert_eq!(key_of_light("VERTPOS"), None);
        for (light, _) in &LIGHTS {
            let known = key_of_light(light).is_some()
                || ["TRIGGERED", "VERTPOS", "VERTSCALE", "SCROLLBAR"].contains(light);
            assert!(known, "{light}");
        }
    }
}
