// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! What the keys and knobs do.
//!
//! The oscilloscope cannot be told to press a key. So this has the functions of
//! the keys, as far as there are commands for them, and replacements for the
//! menus they open.

use crate::{
    protocol::{Command, State, step_scale},
    screen::{Active, Screen},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Gray keys beside the screen, from 0
    Soft(usize),
    MenuOff,
    CoarseFine,
    ScrollBar,
    /// Opens or closes it. The channel of [`Menu::Probe`] does not matter.
    Menu(Menu),
    QuickView,
    AutoSet,
    /// 1 or 2
    Channel(usize),
    Math,
    AutoNorm,
    Single,
    Slope,
    NextMarker,
    SetMarker,
    ClearMarkers,
    PreviousMarker,
    RunStop,
    Zoom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Knob {
    Universal,
    VerticalPosition,
    Volts,
    Level,
    HorizontalPosition,
    Time,
}

impl Knob {
    pub const ALL: [Self; 6] = [
        Self::Universal,
        Self::VerticalPosition,
        Self::Volts,
        Self::Level,
        Self::HorizontalPosition,
        Self::Time,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Press(Key),
    /// Clicks of the knob, positive for clockwise.
    Turn(Knob, i32),
}

/// Menus shown over the picture of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Intensity,
    Display,
    Cursor,
    Util,
    Probe(usize),
    Type,
    Source,
    Filter,
    Acquire,
}

/// What the oscilloscope does not know about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ui {
    pub menu: Option<Menu>,
    /// The universal knob moves the virtual screen.
    pub scroll: bool,
    /// The universal knob moves the second cursor.
    pub second_cursor: bool,
    /// Positions of [`Knob::ALL`] in clicks.
    pub turned: [i32; Knob::ALL.len()],
}

pub struct Item {
    pub label: &'static str,
    pub header: String,
    action: Action,
}

enum Action {
    Set(&'static str),
    /// Values for on and off.
    Switch(&'static str, &'static str),
    Do,
}

impl Item {
    pub fn selected(&self, state: &State) -> bool {
        match self.action {
            Action::Set(value) | Action::Switch(value, _) => state.is(&self.header, value),
            Action::Do => false,
        }
    }

    fn command(&self, state: &State) -> Command {
        match self.action {
            Action::Set(value) => Command::set(&self.header, value),
            Action::Switch(on, off) => switch(state, &self.header, on, off),
            Action::Do => Command::action(&self.header),
        }
    }
}

impl Menu {
    pub fn title(self) -> &'static str {
        match self {
            Menu::Intensity => "PERSISTENCE",
            Menu::Display => "DISPLAY",
            Menu::Cursor => "CURSOR",
            Menu::Util => "UTILITIES",
            Menu::Probe(1) => "CH1 PROBE",
            Menu::Probe(_) => "CH2 PROBE",
            Menu::Type => "TRIG. TYPE",
            Menu::Source => "TRIG. SOURCE",
            Menu::Filter => "TRIG. FILTER",
            Menu::Acquire => "ACQUIRE",
        }
    }

    /// At most one for each of the six soft keys.
    pub fn items(self) -> Vec<Item> {
        let item = |label, header: &str, action| Item {
            label,
            header: header.into(),
            action,
        };
        let set = |label, header: &str, value| item(label, header, Action::Set(value));
        let on_off = |label, header: &str| item(label, header, Action::Switch("1", "0"));
        match self {
            Menu::Intensity => vec![
                on_off("PERSISTENCE", "DISP:PERS:STAT"),
                on_off("INFINITE", "DISP:PERS:INF"),
                item("CLEAR", "DISP:PERS:CLE", Action::Do),
            ],
            Menu::Display => vec![
                on_off("VIRT. SCREEN", "DISP:VSCR:ENAB"),
                item("DOTS ONLY", "DISP:STYL", Action::Switch("DOTS", "VECT")),
            ],
            Menu::Cursor => vec![
                set("VOLTAGE", "CURS:FUNC", "HOR"),
                set("TIME", "CURS:FUNC", "VERT"),
                set("V-MARKER", "CURS:FUNC", "PAIR"),
                on_off("CURSORS", "CURS:STAT"),
            ],
            Menu::Util => vec![item("XY", "DISP:MODE", Action::Switch("XY", "YT"))],
            Menu::Probe(channel) => {
                let header = format!("PROB{channel}:SET:ATT:MAN");
                vec![
                    set("x1", &header, "1"),
                    set("x10", &header, "10"),
                    set("x100", &header, "100"),
                    set("x1000", &header, "1000"),
                ]
            }
            Menu::Type => vec![
                set("EDGE", "TRIG:A:TYPE", "EDGE"),
                set("PULSE", "TRIG:A:TYPE", "WIDT"),
                set("LOGIC", "TRIG:A:TYPE", "LOG"),
                set("VIDEO", "TRIG:A:TYPE", "TV"),
            ],
            Menu::Source => vec![
                set("CH1", "TRIG:A:SOUR", "CH1"),
                set("CH2", "TRIG:A:SOUR", "CH2"),
                set("EXTERN", "TRIG:A:SOUR", "EXT"),
                set("LINE", "TRIG:A:SOUR", "LINE"),
            ],
            Menu::Filter => vec![
                set("DC", "TRIG:A:EDGE:COUP", "DC"),
                set("AC", "TRIG:A:EDGE:COUP", "AC"),
                set("HF", "TRIG:A:EDGE:COUP", "HF"),
                on_off("LP 5 kHz", "TRIG:A:EDGE:FILT:LPAS"),
                on_off("NOISE REJ.", "TRIG:A:EDGE:FILT:NREJ"),
            ],
            Menu::Acquire => vec![
                set("REFRESH", "CHAN:ARIT", "OFF"),
                set("AVERAGE", "CHAN:ARIT", "AVER"),
                set("ENVELOPE", "CHAN:ARIT", "ENV"),
                set("FILTER", "CHAN:ARIT", "FILT"),
                item("ROLL", "ACQ:TYPE", Action::Switch("ROLL", "REFR")),
                item("PEAK DETECT", "CHAN:TYPE", Action::Switch("PDET", "SAMP")),
            ],
        }
    }
}

fn switch(state: &State, header: &str, on: &str, off: &str) -> Command {
    let value = if state.is(header, on) { off } else { on };
    Command::set(header, value)
}

fn toggle(state: &State, header: &str) -> Command {
    switch(state, header, "1", "0")
}

/// Returns what to send, and what is active then.
pub fn handle(
    control: Control,
    state: &State,
    screen: &Screen,
    ui: &mut Ui,
) -> (Vec<Command>, Active) {
    let mut active = screen.active;
    let commands = match control {
        Control::Press(key) => press(key, state, screen, &mut active, ui),
        Control::Turn(knob, clicks) => {
            if let Some(turned) = ui.turned.get_mut(knob as usize) {
                *turned += clicks;
            }
            turn(knob, clicks, state, active, ui).into_iter().collect()
        }
    };
    (commands, active)
}

fn press(
    key: Key,
    state: &State,
    screen: &Screen,
    active: &mut Active,
    ui: &mut Ui,
) -> Vec<Command> {
    let mut open = |menu| {
        ui.menu = (ui.menu != Some(menu)).then_some(menu);
        ui.menu.is_some()
    };
    let command = match key {
        Key::Soft(index) => {
            return match ui.menu {
                Some(menu) => {
                    let items = menu.items();
                    items.get(index).map(|i| i.command(state))
                }
                None if screen.short_menu => short_menu(index, state, *active),
                None => None,
            }
            .into_iter()
            .collect();
        }
        Key::MenuOff => {
            ui.menu = None;
            return Vec::new();
        }
        Key::CoarseFine => {
            ui.second_cursor = !ui.second_cursor;
            return Vec::new();
        }
        Key::ScrollBar => {
            ui.scroll = !ui.scroll;
            return Vec::new();
        }
        Key::Menu(Menu::Cursor) => {
            let opened = open(Menu::Cursor);
            if !opened || state.on("CURS:STAT") {
                return Vec::new();
            }
            Command::set("CURS:STAT", "1")
        }
        Key::Menu(Menu::Probe(_)) => {
            if let Active::Channel(channel) = *active {
                open(Menu::Probe(channel));
            }
            return Vec::new();
        }
        Key::Menu(menu) => {
            open(menu);
            return Vec::new();
        }
        Key::Channel(_) | Key::Math => {
            // Like on the oscilloscope, this switches something on or selects
            // it, and only switches off what is selected already.
            let (this, header) = match key {
                Key::Channel(n) => (Active::Channel(n), format!("CHAN{n}:STAT")),
                _ => (Active::Math, "CALC:QMAT:STAT".into()),
            };
            if matches!(ui.menu, Some(Menu::Probe(_))) {
                ui.menu = None;
            }
            let off = state.on(&header) && *active == this;
            *active = this;
            Command::set(header, if off { "0" } else { "1" })
        }
        Key::QuickView if state.on("MEAS:ALL") => Command::action("MEAS:AOFF"),
        Key::QuickView => Command::action("MEAS:AON"),
        Key::AutoSet => Command::action("AUT"),
        Key::AutoNorm => switch(state, "TRIG:A:MODE", "NORM", "AUTO"),
        Key::Single => Command::action("SING"),
        Key::RunStop if state.running() => Command::action("STOP"),
        Key::RunStop => Command::action("RUN"),
        Key::Slope => {
            let next = match state.get("TRIG:A:EDGE:SLOP") {
                "POS" => "NEG",
                "NEG" => "EITH",
                _ => "POS",
            };
            Command::set("TRIG:A:EDGE:SLOP", next)
        }
        Key::Zoom => toggle(state, "TIM:ZOOM:STAT"),
        Key::NextMarker => Command::action("TST:NEXT"),
        Key::PreviousMarker => Command::action("TST:PREV"),
        Key::SetMarker => Command::action("TST:SET"),
        Key::ClearMarkers => Command::action("TST:ACL"),
    };
    vec![command]
}

/// The oscilloscope shows this menu itself, see `Screen::short_menu`.
fn short_menu(index: usize, state: &State, active: Active) -> Option<Command> {
    let Active::Channel(channel) = active else {
        let next = match state.get("CALC:QMAT:OPER") {
            "ADD" => "SUB",
            "SUB" => "MUL",
            "MUL" => "DIV",
            _ => "ADD",
        };
        return (index == 1).then(|| Command::set("CALC:QMAT:OPER", next));
    };
    let header = |name| format!("CHAN{channel}:{name}");
    Some(match index {
        0 => switch(state, &header("COUP"), "DCL", "ACL"),
        1 => switch(state, &header("COUP"), "GND", "DCL"),
        // 2 is the termination of 50 Ω, which has no command.
        3 => switch(state, &header("BAND"), "B20", "FULL"),
        4 => switch(state, &header("POL"), "INV", "NORM"),
        _ => return None,
    })
}

/// Parts of a division per click, for positions and levels.
const FINE: f64 = 0.1;
/// For cursors.
const FINER: f64 = 0.04;

fn turn(knob: Knob, clicks: i32, state: &State, active: Active, ui: &Ui) -> Option<Command> {
    let change = |header: &str, step: f64| {
        let value = state.number(header)? + f64::from(clicks) * step;
        Some(Command::number(header, value))
    };
    // Clockwise is towards smaller scales.
    let scale = |header: &str| {
        let value = step_scale(state.number(header)?, -clicks);
        Some(Command::number(header, value))
    };
    let vertical = |name: &str| {
        let prefix = match active {
            Active::Channel(channel) => format!("CHAN{channel}"),
            Active::Math => "CALC:QMAT".into(),
        };
        let on = state.on(&format!("{prefix}:STAT"));
        on.then(|| format!("{prefix}:{name}"))
    };
    let zoom = state.on("TIM:ZOOM:STAT");
    match knob {
        Knob::VerticalPosition => change(&vertical("POS")?, FINE),
        Knob::Volts => scale(&vertical("SCAL")?),
        Knob::Level => match state.get("TRIG:A:SOUR") {
            "CH1" => change("TRIG:A:LEV1", FINE * state.number("CHAN1:SCAL")?),
            "CH2" => change("TRIG:A:LEV2", FINE * state.number("CHAN2:SCAL")?),
            "EXT" => change("TRIG:A:LEV5", FINE),
            _ => None,
        },
        Knob::HorizontalPosition if zoom => change("TIM:ZOOM:POS", 1.0),
        // The position is the time from the trigger to the reference point, so
        // the picture moves to the right when it decreases.
        Knob::HorizontalPosition => change("TIM:POS", -FINE * state.number("TIM:SCAL")?),
        Knob::Time if zoom => scale("TIM:ZOOM:SCAL"),
        Knob::Time => scale("TIM:SCAL"),
        Knob::Universal if ui.scroll => {
            let position = state.number("DISP:VSCR:POS")? + 0.5 * f64::from(clicks);
            Some(Command::number("DISP:VSCR:POS", position.clamp(-10.0, 2.0)))
        }
        Knob::Universal if state.on("CURS:STAT") => {
            let number = 1 + u8::from(ui.second_cursor);
            if state.is("CURS:FUNC", "HOR") {
                let scale = match state.get("CURS:SOUR") {
                    "CH2" => state.number("CHAN2:SCAL")?,
                    "QMA" => state.number("CALC:QMAT:SCAL")?,
                    _ => state.number("CHAN1:SCAL")?,
                };
                change(&format!("CURS:Y{number}P"), FINER * scale)
            } else {
                let scale = if zoom { "TIM:ZOOM:SCAL" } else { "TIM:SCAL" };
                change(&format!("CURS:X{number}P"), FINER * state.number(scale)?)
            }
        }
        Knob::Universal => {
            let intensity = state.number("DISP:INT:WAV")? + 2.0 * f64::from(clicks);
            let intensity = intensity.clamp(0.0, 100.0);
            Some(Command::set("DISP:INT:WAV", format!("{intensity:.0}")))
        }
    }
}
