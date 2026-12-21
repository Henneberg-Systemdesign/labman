// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Front view of the meter, after the drawing in its manual. Wider than the real
//! one, to have room for all labels.

use dioxus::prelude::*;
use labman_ui::{InstrumentRef, Pressable, SevenSegments, Views, segments_of};

use crate::{
    device::Meter,
    protocol::{Command, Function, Position, Reading},
};

/// The keys that can be operated remotely.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Range,
    Rel,
    MaxMin,
    Hold,
    Save,
    Comp,
    Up,
    Down,
    Shift,
}

impl Key {
    fn pressed(self) -> Command {
        match self {
            Key::Range => Command::Range,
            Key::Rel => Command::Rel,
            Key::MaxMin => Command::MaxMin,
            Key::Hold => Command::Hold,
            Key::Save => Command::Save,
            Key::Comp => Command::Comp,
            Key::Up => Command::PassBeep,
            Key::Down => Command::NgBeep,
            Key::Shift => Command::Shift,
        }
    }

    /// Second function, when held for 2 seconds. Holding REL/PC would end the
    /// connection, and only the key on the meter could restore it.
    fn held(self, comparing: bool) -> Option<Command> {
        match self {
            Key::Range => Some(Command::AutoRange),
            Key::MaxMin => Some(Command::ExitMaxMin),
            Key::Hold => Some(Command::Light),
            Key::Save => Some(Command::SeriesLog),
            Key::Comp if comparing => Some(Command::ClearCompMemory),
            Key::Comp => Some(Command::ClearMemory),
            _ => None,
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Key::Range => "Next range. Hold for 2 seconds: automatic range",
            Key::Rel => "Relative measurement",
            Key::MaxMin => "Maximum, minimum, average. Hold for 2 seconds: off",
            Key::Hold => "Hold the value. Hold the key for 2 seconds: light",
            Key::Save => "Store the value. Hold for 2 seconds: store one every second",
            Key::Comp => "Compare. Hold for 2 seconds: delete all stored values",
            Key::Up => "Beep on PASS",
            Key::Down => "Beep on NG",
            Key::Shift => "Second function of the switch position",
        }
    }
}

#[component]
pub(crate) fn Panel(instrument: InstrumentRef, collapsed: bool) -> Element {
    let mut reading = use_signal(|| None::<Reading>);
    let mut position = use_signal(|| None::<Position>);

    let source = instrument.clone();
    use_future(move || {
        let updates = source.downcast::<Meter>().map(Meter::reading);
        async move {
            let Some(mut updates) = updates else { return };
            loop {
                let shown = *updates.borrow_and_update();
                reading.set(shown);
                // The switch has no off position, so it stays where it was.
                if let Some(r) = shown {
                    position.set(Some(r.function().position()));
                }
                if updates.changed().await.is_err() {
                    break;
                }
            }
        }
    });

    rsx! {
        Front {
            reading: reading(),
            position: position(),
            collapsed,
            oncommand: move |command| {
                if let Some(meter) = instrument.downcast::<Meter>() {
                    meter.send(command);
                }
            },
        }
        if reading().is_none() {
            p { class: "hint",
                "No data. The meter is off, or its USB interface is not activated: hold REL/PC on the meter for 2 seconds until it beeps."
            }
        }
    }
}

const BODY: &str = "#eceded";
const EDGE: &str = "#b9bcbe";
const INK: &str = "#3d4043";
const BLUE: &str = "#1f8ec9";
const RED: &str = "#e0452f";

const VIEWS: Views = Views {
    front: [92, 265, 2074, 736],
    display: [235, 405, 538, 334],
};

/// The complete front. Pure function of what the meter reports.
#[component]
pub fn Front(
    reading: Option<Reading>,
    position: Option<Position>,
    oncommand: EventHandler<Command>,
    /// Show only the display.
    #[props(default)]
    collapsed: bool,
) -> Element {
    let comparing = reading.is_some_and(|r| r.comp());
    rsx! {
        svg {
            class: "voltcraft-vc650bt landscape",
            view_box: VIEWS.view_box(collapsed),
            style: VIEWS.style(collapsed),
            font_family: "Arial, Helvetica, sans-serif",
            style { ".voltcraft-vc650bt .key {{ cursor: pointer; }} .voltcraft-vc650bt .key:active .cap {{ filter: brightness(0.8); }} .voltcraft-vc650bt .blink {{ animation: vc650bt-blink 1s steps(1) infinite; }} @keyframes vc650bt-blink {{ 50% {{ opacity: 0; }} }}" }

            // Body
            rect { x: "98", y: "271", width: "2062", height: "724", rx: "46", fill: "#f6f7f7", stroke: EDGE, stroke_width: "4" }
            rect { x: "148", y: "330", width: "1962", height: "606", rx: "18", fill: BODY, stroke: EDGE, stroke_width: "3" }
            rect { x: "875", y: "288", width: "507", height: "34", fill: "#6f7478" }
            g { fill: "white", font_weight: "bold",
                text { x: "897", y: "315", font_size: "28", font_style: "italic", "VOLTCRAFT" }
                text { x: "1372", y: "315", font_size: "28", text_anchor: "end", letter_spacing: "2", "VC650BT" }
            }

            // Display
            rect { x: "198", y: "369", width: "613", height: "407", rx: "40", fill: "#f8f9f9", stroke: EDGE, stroke_width: "3" }
            g { class: "display",
                rect {
                    x: "235", y: "405", width: "538", height: "334", rx: "5",
                    fill: "#8fc3ea",
                    stroke: "#56799a", stroke_width: "3",
                }
                if let Some(reading) = reading {
                    g { transform: "translate(235 407) scale(0.746)", Lcd { reading } }
                }
            }

            Jacks {}
            g { transform: "translate(125 0)", Keys { comparing, oncommand } }
            g { transform: "translate(300 0)", Dial { position } }
            text { x: "1226", y: "911", font_size: "34", text_anchor: "middle", letter_spacing: "2", word_spacing: "8", fill: INK, "40000 Counts True RMS Multimeter" }
        }
    }
}

const SEGMENT: &str = "#10253f";

/// Splits into digits with a flag for the point after them, and fits them into
/// `width` places. The sign in front must already be removed.
fn places(text: &str, width: usize) -> Vec<(char, bool)> {
    let mut places: Vec<(char, bool)> = Vec::new();
    for c in text.chars() {
        match places.last_mut() {
            Some((_, point @ false)) if c == '.' => *point = true,
            _ if c == '.' => places.push((' ', true)),
            _ => places.push((c, false)),
        }
    }
    let blank = (' ', false);
    while places.len() > width && places.first() == Some(&blank) {
        places.remove(0);
    }
    places.truncate(width);
    while places.len() < width {
        places.insert(0, blank);
    }
    places
}

/// One of the number fields. `step` is the distance of the digits.
#[component]
fn Number(
    text: String,
    count: usize,
    x: f64,
    y: f64,
    scale: f64,
    step: f64,
    #[props(default)] negative: bool,
) -> Element {
    let digits = text.strip_prefix(['-', ' ']).unwrap_or(&text);
    let negative = negative || text.starts_with('-');
    rsx! {
        if negative {
            rect { class: "minus", x: "{x - 46.0 * scale}", y: "{y + 43.0 * scale}", width: "{32.0 * scale}", height: "{10.0 * scale}" }
        }
        for (i, (c, point)) in places(digits, count).into_iter().enumerate() {
            g { key: "{i}", transform: "translate({x + i as f64 * step} {y}) scale({scale}) skewX(-4)",
                SevenSegments { on: segments_of(c), point }
            }
        }
    }
}

/// Drawn 720 wide and 440 high.
#[component]
fn Lcd(reading: Reading) -> Element {
    let r = reading;
    let function = r.function();
    // Lit, x, y, size, text.
    let symbols = [
        (r.setup(), 14, 34, 18, "SETUP"),
        (r.memory(), 14, 56, 18, "MEM"),
        (r.rel(), 296, 58, 28, "△"),
        (r.avg(), 324, 58, 18, "AVG"),
        (r.max() || r.comp_max(), 336, 34, 18, "MAX"),
        (r.min() || r.comp_min(), 336, 82, 18, "MIN"),
        (r.memory_cleared(), 286, 82, 18, "CLR"),
        (function.ac() && function.dc(), 176, 118, 26, "AC+DC"),
        (function.ac() && !function.dc(), 176, 118, 26, "AC"),
        (function.dc() && !function.ac(), 220, 118, 26, "DC"),
        (function.ac(), 290, 118, 26, "TrueRMS"),
        (r.comp() && !r.comp_outer(), 636, 108, 18, "◦ inner"),
        (r.comp() && r.comp_outer(), 636, 126, 18, "◦ outer"),
        (r.has_auto_range() && !r.manual(), 176, 334, 26, "AUTO"),
        (r.manual(), 276, 334, 26, "MANUAL"),
    ];
    let boxed = [
        (r.comp(), 420, 78, "COMP"),
        (r.comp() && !r.comp_pass(), 506, 40, "NG"),
        (r.comp() && r.comp_pass(), 554, 66, "PASS"),
    ];
    rsx! {
        g { fill: SEGMENT, color: SEGMENT, font_weight: "bold",
            for (_, x, y, size, label) in symbols.into_iter().filter(|(lit, ..)| *lit) {
                text { key: "{label}", x, y, font_size: "{size}", "{label}" }
            }
            for (_, x, width, label) in boxed.into_iter().filter(|(lit, ..)| *lit) {
                g { key: "{label}",
                    rect { x, y: "97", width, height: "26", rx: "3", fill: "none", stroke: SEGMENT, stroke_width: "2" }
                    text { x: "{x + width / 2}", y: "118", font_size: "22", text_anchor: "middle", "{label}" }
                }
            }
            if r.warning() || r.wrong_jack() {
                text { class: "blink", x: "14", y: "118", font_size: "26", "WARNING!" }
            }
            Number { text: r.counter().to_owned(), count: 4_usize, x: 88.0, y: 14.0, scale: 0.72, step: 49.0 }
            Number { text: r.second().to_owned(), count: 5_usize, x: 398.0, y: 14.0, scale: 0.72, step: 51.0, negative: r.second_negative() }
            Number { text: r.main().to_owned(), count: 5_usize, x: 82.0, y: 140.0, scale: 1.62, step: 108.0, negative: r.negative() }

            if r.auto_power_off() {
                g { fill: "none", stroke: SEGMENT, stroke_width: "3",
                    path { d: "M42 146 A14 14 0 1 0 47 160" }
                    path { d: "M33 160 L46 147" }
                }
            }
            if r.hold() {
                rect { x: "14", y: "236", width: "34", height: "26", rx: "3", fill: "none", stroke: SEGMENT, stroke_width: "3" }
                text { x: "31", y: "257", font_size: "22", text_anchor: "middle", "H" }
            }
            // Transmitting implies that this is on.
            g { fill: "none", stroke: SEGMENT, stroke_width: "3",
                rect { x: "16", y: "270", width: "30", height: "22", rx: "3" }
                path { d: "M10 299 H52" }
            }
            text { x: "31", y: "288", font_size: "18", text_anchor: "middle", "S" }
            if r.low_battery() {
                path { d: "M20 318 h6 v-5 h8 v5 h10 v-5 h8 v5 h6 v22 h-38 Z", fill: "none", stroke: SEGMENT, stroke_width: "3" }
            }
            text { x: "706", y: "272", font_size: "40", text_anchor: "end", "{r.unit()}" }
            if function == Function::VoltsAcLowPass {
                rect { x: "92", y: "312", width: "58", height: "27", rx: "3", fill: "none", stroke: SEGMENT, stroke_width: "2" }
                g { transform: "translate(104 333)", LowPassSymbol {} }
            }
            if r.manual() {
                text { x: "402", y: "334", font_size: "26", letter_spacing: "3", "{r.full_scale()}" }
            }
            if function == Function::Diode {
                g { transform: "translate(612 326) scale(1.7)", DiodeSymbol {} }
            }
            if function == Function::Continuity {
                g { transform: "translate(668 326) scale(1.7)", SoundSymbol {} }
            }
            if let Some(bar) = r.bar() {
                BarGraph { bar, negative: r.bar_negative(), overload: r.overload() }
            }
        }
    }
}

#[component]
fn BarGraph(bar: u8, negative: bool, overload: bool) -> Element {
    rsx! {
        g { transform: "translate(52 358)",
            if negative {
                rect { x: "-28", y: "15", width: "16", height: "5" }
            }
            for i in 0..=bar {
                rect {
                    key: "{i}",
                    class: "bar",
                    x: "{f64::from(i) * 13.8}",
                    y: if i % 10 == 0 { "0" } else if i % 5 == 0 { "5" } else { "10" },
                    width: "6",
                    height: if i % 10 == 0 { "34" } else if i % 5 == 0 { "29" } else { "24" },
                }
            }
            if overload {
                path { d: "M570 4 L590 17 L570 30 Z" }
                text { x: "598", y: "27", font_size: "26", "OL" }
            }
            for i in 0..=8 {
                text { key: "{i}", x: "{i * 69 + 3}", y: "60", font_size: "20", text_anchor: "middle",
                    if i % 2 == 0 { "{i * 5}" } else { "·" }
                }
            }
        }
    }
}

#[component]
fn Keys(comparing: bool, oncommand: EventHandler<Command>) -> Element {
    let boxes = [
        (Key::Range, 894, 418, "RANGE", ""),
        (Key::Rel, 1004, 418, "REL/PC", ""),
        (Key::MaxMin, 1115, 418, "MAX", "/MIN"),
        (Key::Hold, 1225, 418, "H", "LIGHT"),
        (Key::Save, 906, 519, "SAVE", ""),
        (Key::Comp, 1213, 519, "COMP", ""),
    ];
    let arrows = [
        (
            Key::Up,
            "M1060 521 Q1101 517 1143 521 Q1152 524 1150 533 L1134 580 Q1131 587 1123 586 Q1101 583 1080 586 Q1072 587 1069 580 L1053 533 Q1051 524 1060 521 Z",
            "M1101 538 L1119 570 H1083 Z",
        ),
        (
            Key::Down,
            "M1080 742 Q1101 745 1123 742 Q1131 741 1134 748 L1150 795 Q1152 804 1143 807 Q1101 811 1060 807 Q1051 804 1053 795 L1069 748 Q1072 741 1080 742 Z",
            "M1101 792 L1119 760 H1083 Z",
        ),
    ];
    const CAP: &str = "#cfd1d1";
    const RIM: &str = "#8f9496";
    rsx! {
        rect { x: "841", y: "388", width: "520", height: "476", rx: "8", fill: "#e4e6e6", stroke: "#cfd2d3", stroke_width: "3" }
        g { fill: BLUE, font_size: "21", font_weight: "bold", text_anchor: "middle",
            text { x: "948", y: "512", "SERIES LOG" }
            text { x: "1101", y: "512", "PASS BEEP" }
            text { x: "1254", y: "512", "CLEAR" }
            text { x: "1101", y: "834", "NG BEEP" }
            text { x: "1254", y: "742", "Low Imp.400kΩ" }
            text { x: "1254", y: "855", "MAX 1000V 3S" }
            text { x: "948", y: "853", fill: INK, "SLEEP" }
            text { x: "904", y: "677", font_size: "42", "+" }
            text { x: "1293", y: "677", font_size: "42", "−" }
        }
        g { font_size: "20", font_weight: "bold", text_anchor: "middle", fill: "white",
            for (id, x, y, first, second) in boxes {
                ActiveKey { key: "{first}", id, comparing, oncommand,
                    rect { class: "cap", x, y, width: "83", height: "52", rx: "8", fill: "#a9adae", stroke: RIM, stroke_width: "3" }
                    if second.is_empty() {
                        text { x: "{x + 42}", y: "{y + 33}", "{first}" }
                    } else {
                        text { x: "{x + 42}", y: "{y + 23}", "{first}" }
                        text { x: "{x + 42}", y: "{y + 43}", "{second}" }
                    }
                }
            }
            for (id, cap, arrow) in arrows {
                ActiveKey { key: "{cap}", id, comparing, oncommand,
                    path { class: "cap", d: cap, fill: CAP, stroke: RIM, stroke_width: "3" }
                    path { d: arrow }
                }
            }
            ActiveKey { id: Key::Shift, comparing, oncommand,
                circle { class: "cap", cx: "948", cy: "792", r: "40", fill: RED, stroke: "#b3321f", stroke_width: "3" }
                text { x: "948", y: "799", "SHIFT" }
            }

            // No commands exist for these, or they need a menu that the meter
            // disables while it is connected.
            g { class: "inoperative",
                path { d: "M943 622 L990 634 Q1000 637 998 645 Q994 664 998 684 Q1000 692 990 695 L943 707 Q937 708 935 700 Q927 664 935 629 Q937 621 943 622 Z", fill: CAP, stroke: RIM, stroke_width: "3" }
                path { d: "M942 664 L975 648 V680 Z" }
                path { d: "M1260 622 L1213 634 Q1203 637 1205 645 Q1209 664 1205 684 Q1203 692 1213 695 L1260 707 Q1266 708 1268 700 Q1276 664 1268 629 Q1266 621 1260 622 Z", fill: CAP, stroke: RIM, stroke_width: "3" }
                path { d: "M1253 664 L1220 648 V680 Z" }
                ellipse { cx: "1101", cy: "664", rx: "69", ry: "42", fill: CAP, stroke: RIM, stroke_width: "3" }
                text { x: "1101", y: "658", "LOAD" }
                path { d: "M1062 664 H1140", stroke: "white", stroke_width: "2" }
                text { x: "1101", y: "687", "SETUP" }
                circle { cx: "1254", cy: "792", r: "40", fill: CAP, stroke: RIM, stroke_width: "3" }
                g { transform: "translate(1254 795)", WarningSign {} }
            }
        }
    }
}

#[component]
fn ActiveKey(
    id: Key,
    comparing: bool,
    oncommand: EventHandler<Command>,
    children: Element,
) -> Element {
    let held = id.held(comparing);
    let onhold = EventHandler::new(move |()| {
        if let Some(command) = held {
            oncommand.call(command);
        }
    });
    rsx! {
        Pressable {
            onpress: move |()| oncommand.call(id.pressed()),
            onhold: held.is_some().then_some(onhold),
            title { "{id.hint()}" }
            {children}
        }
    }
}

const DIAL: (f64, f64) = (1538.0, 634.0);

/// Clockwise from 12 o'clock, in degrees.
fn angle_of(position: Position) -> f64 {
    position as u8 as f64 * 22.5 - 90.0
}

#[component]
fn Dial(position: Option<Position>) -> Element {
    // Position, anchor, place relative to the dot, black and red label.
    let labels = [
        (Position::VoltsAc, "end", -12, 24, "V~", ""),
        (Position::VoltsDc, "end", -12, 14, "V⎓", ""),
        (Position::Millivolts, "end", -10, 6, "mV⎓", ""),
        (Position::Resistance, "middle", -8, -12, "Ω", ""),
        (Position::Capacitance, "middle", 0, 0, "", ""),
        (Position::Frequency, "start", -4, -14, "Hz ", "%"),
        (Position::MicroAmps, "start", 10, -4, "µA⎓ ", "~"),
        (Position::MilliAmps, "start", 12, -2, "mA⎓ ", "~"),
        (Position::Amps, "start", 12, 6, "A⎓ ", "~"),
    ];
    let (cx, cy) = DIAL;
    rsx! {
        g { font_size: "25", font_weight: "bold",
            for (stop, anchor, tx, ty, black, red) in labels {
                {
                    let angle = angle_of(stop).to_radians();
                    let (x, y) = (cx + 157.0 * angle.sin(), cy - 157.0 * angle.cos());
                    rsx! {
                        g { key: "{stop:?}", transform: "translate({x:.1} {y:.1})", text_anchor: anchor,
                            circle { r: "5.5", fill: INK }
                            text { x: tx, y: ty, fill: INK,
                                "{black}"
                                tspan { fill: RED, "{red}" }
                            }
                            if stop == Position::VoltsDc {
                                text { x: -12, y: -10, font_size: "21", fill: RED, "AC+DC" }
                            }
                            if stop == Position::Millivolts {
                                text { x: -14, y: -19, fill: RED, "°C°F" }
                            }
                            if stop == Position::VoltsAc {
                                g { transform: "translate(-52 -1)", fill: RED, color: RED, LowPassSymbol {} }
                            }
                            if stop == Position::Resistance {
                                g { transform: "translate(-32 -42) scale(1.3)", fill: RED, color: RED, DiodeSymbol {} }
                                g { transform: "translate(2 -42) scale(1.3)", fill: RED, color: RED, SoundSymbol {} }
                            }
                            if stop == Position::Capacitance {
                                path { d: "M-13 -22 h9 M-4 -33 v22 M4 -33 v22 M4 -22 h9", stroke: INK, stroke_width: "3.5" }
                            }
                        }
                    }
                }
            }
        }
        circle { cx, cy, r: "144", fill: "#f4f5f5", stroke: "#8f9496", stroke_width: "3" }
        circle { cx, cy, r: "137", fill: "#e9eaea", stroke: "#c3c6c8", stroke_width: "2" }
        if let Some(position) = position {
            g { class: "pointer", transform: "rotate({angle_of(position)} {cx} {cy})",
                path { d: "M1515 499 Q1523 634 1515 769 Q1538 773 1561 769 Q1553 634 1561 499 Q1538 495 1515 499 Z", fill: "#d3d6d7", stroke: "#8f9496", stroke_width: "2" }
                rect { x: "{cx - 3.0}", y: "503", width: "6", height: "52", rx: "3", fill: INK }
            }
        }
        text { x: "1392", y: "795", font_size: "46", font_weight: "bold", text_anchor: "middle", fill: INK, "CE" }
    }
}

#[component]
fn Jacks() -> Element {
    let jacks = [(230, RED), (410, RED), (590, "#1c1c1c"), (770, "#c22a22")];
    rsx! {
        g { fill: INK, text_anchor: "middle", font_weight: "bold", font_size: "24",
            for (x, color) in jacks {
                g { key: "{x}",
                    circle { cx: x, cy: "840", r: "40", fill: "#232323" }
                    circle { cx: x, cy: "840", r: "31", fill: color }
                    circle { cx: x, cy: "840", r: "20", fill: "#0c0c0c" }
                    circle { cx: x, cy: "840", r: "11", fill: "#8b8f91" }
                }
            }
            text { x: "230", y: "797", "10A" }
            text { x: "410", y: "797", "mAµA" }
            text { x: "590", y: "797", "COM" }
            g { transform: "translate(712 789) scale(1.3)", DiodeSymbol {} }
            path { d: "M735 789 h8 M743 780 v18 M750 780 v18 M750 789 h8", stroke: INK, stroke_width: "3" }
            text { x: "786", y: "797", "VΩ" }
            g { transform: "translate(814 797)", color: INK, LowPassSymbol {} }
            text { x: "846", y: "828", font_size: "24", "°CHz" }
            g { transform: "translate(320 836)", WarningSign {} }
            g { transform: "translate(680 836)", WarningSign {} }
            g { font_size: "16", font_weight: "normal",
                text { x: "320", y: "876", "FUSED" }
                text { x: "320", y: "896", "10A max" }
                text { x: "500", y: "876", "FUSED" }
                text { x: "500", y: "896", "400mA max" }
                text { x: "409", y: "920", "MAX 10s EACH 10min" }
                text { x: "680", y: "896", "CAT II 600V" }
            }
            path { d: "M230 884 V914 H318 M500 914 H586 V884 M594 884 V908 H770 V884 M680 908 V914 M667 914 H693 M672 920 H688 M677 926 H683", fill: "none", stroke: INK, stroke_width: "2" }
        }
    }
}

/// Drawn around the origin, about 18 wide.
#[component]
fn DiodeSymbol() -> Element {
    rsx! {
        path { d: "M-9 0 h18 M4 -6 v12", stroke: "currentColor", stroke_width: "2" }
        path { d: "M-4 -6 L4 0 L-4 6 Z" }
    }
}

/// Drawn around the origin, about 16 wide.
#[component]
fn SoundSymbol() -> Element {
    rsx! {
        circle { cx: "-6", cy: "0", r: "2" }
        path { d: "M-2 -3 q3 3 0 6 M2 -5 q5 5 0 10 M6 -7 q7 7 0 14", fill: "none", stroke: "currentColor", stroke_width: "2" }
    }
}

/// 34 wide, standing on the origin.
#[component]
fn LowPassSymbol() -> Element {
    rsx! {
        path { d: "M0 -17 H20 L34 0", fill: "none", stroke: "currentColor", stroke_width: "2.5" }
        text { x: "0", y: "0", font_size: "15", font_weight: "bold", text_anchor: "start", "Lo" }
    }
}

#[component]
fn WarningSign() -> Element {
    rsx! {
        path { d: "M0 -18 L19 14 H-19 Z", fill: "#f7c21d", stroke: "#d99a00", stroke_width: "2", stroke_linejoin: "round" }
        path { d: "M0 -8 V3 M0 7 V10", stroke: "#4a3b00", stroke_width: "3.5" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_fit_their_places() {
        let text = |t, n| -> String {
            places(t, n)
                .into_iter()
                .flat_map(|(c, point)| [Some(c), point.then_some('.')])
                .flatten()
                .collect()
        };
        assert_eq!(text("0.0004", 5), "0.0004");
        assert_eq!(text("0000.0", 5), "0000.0");
        assert_eq!(text("  0000", 4), "0000");
        assert_eq!(text("  OL  ", 5), " OL  ");
        assert_eq!(text("   .OL", 5), "   .OL");
        assert_eq!(text("", 5), "     ");
    }

    #[test]
    fn clearing_depends_on_comparison() {
        assert_eq!(Key::Comp.held(false), Some(Command::ClearMemory));
        assert_eq!(Key::Comp.held(true), Some(Command::ClearCompMemory));
        assert_eq!(Key::Rel.held(false), None);
    }
}
