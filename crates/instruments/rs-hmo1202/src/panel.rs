// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Front view of the oscilloscope, with working controls.

use dioxus::prelude::*;
use labman_ui::{InstrumentRef, Pressable, Views, use_knob};

use crate::{
    control::{Control, Key, Knob, Menu, Ui, handle},
    device::Scope,
    protocol::State,
    screen::{Active, Screen},
};

#[component]
pub(crate) fn Panel(instrument: InstrumentRef, collapsed: bool) -> Element {
    let mut state = use_signal(|| {
        let scope = instrument.downcast::<Scope>()?;
        Some(scope.state().borrow().clone())
    });
    let mut screen = use_signal(Screen::default);
    let mut ui = use_signal(Ui::default);

    let source = instrument.clone();
    use_future(move || {
        let updates = source.downcast::<Scope>().map(Scope::state);
        async move {
            let Some(mut updates) = updates else { return };
            loop {
                let current = updates.borrow_and_update().clone();
                state.set(Some(current));
                if updates.changed().await.is_err() {
                    break;
                }
            }
        }
    });
    let source = instrument.clone();
    use_future(move || {
        let updates = source.downcast::<Scope>().map(Scope::screen);
        async move {
            let Some(mut updates) = updates else { return };
            loop {
                let current = updates.borrow_and_update().clone();
                screen.set(current);
                if updates.changed().await.is_err() {
                    break;
                }
            }
        }
    });

    let oncontrol = move |control: Control| {
        let Some(scope) = instrument.downcast::<Scope>() else {
            return;
        };
        // Not those of the last rendering, which may be older.
        let state = scope.state().borrow().clone();
        let screen = scope.screen().borrow().clone();
        let (commands, active) = handle(control, &state, &screen, &mut ui.write());
        scope.send(commands, active);
    };

    rsx! {
        if let Some(state) = state() {
            Front { state, screen: screen(), ui: ui(), oncontrol, collapsed }
        }
    }
}

const INK: &str = "#2b2d33";
const LABEL: &str = "#4a4d58";
const BAND: &str = "#8288bd";
const UNLIT: &str = "#f3f3f6";
const WHITE: &str = "#ffffff";
const YELLOW: &str = "#fff27a";
const CYAN: &str = "#7fe9f2";
const RED: &str = "#ff8078";
const GREEN: &str = "#93e887";
const BLUE: &str = "#a9c6ff";

/// Lines of text on a key. A bar separates lines that are two functions.
type Text = (&'static str, &'static str, bool);

const fn one(text: &'static str) -> Text {
    (text, "", false)
}

const fn two(first: &'static str, second: &'static str) -> Text {
    (first, second, false)
}

const fn either(first: &'static str, second: &'static str) -> Text {
    (first, second, true)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Shape {
    Square,
    Oval,
    Round,
}
use Shape::{Oval, Round, Square};

/// Keys with their functions, `None` if there is no command for it.
const KEYS: &[(Option<Key>, Shape, i32, i32, Text)] = &[
    (
        Some(Key::CoarseFine),
        Square,
        1312,
        101,
        either("COARSE", "FINE"),
    ),
    (
        Some(Key::ScrollBar),
        Square,
        1312,
        238,
        two("SCROLL", "BAR"),
    ),
    (None, Square, 1521, 101, one("KEYPAD")),
    (
        Some(Key::Menu(Menu::Intensity)),
        Square,
        1521,
        170,
        either("INTENS", "PERSIST"),
    ),
    (
        Some(Key::Menu(Menu::Cursor)),
        Square,
        1521,
        238,
        two("CURSOR", "MEASURE"),
    ),
    (None, Square, 1638, 101, one("FFT")),
    (
        Some(Key::QuickView),
        Square,
        1638,
        170,
        two("QUICK", "VIEW"),
    ),
    (None, Square, 1638, 238, two("AUTO", "MEASURE")),
    (None, Square, 1756, 101, either("SAVE", "RECALL")),
    (None, Square, 1756, 170, one("SETUP")),
    (
        Some(Key::Menu(Menu::Display)),
        Square,
        1756,
        238,
        one("DISPLAY"),
    ),
    (Some(Key::AutoSet), Oval, 1866, 101, two("AUTO", "SET")),
    (None, Square, 1866, 170, one("HELP")),
    (None, Square, 1866, 238, either("FILE", "PRINT")),
    (Some(Key::Channel(1)), Square, 1458, 373, one("CH1")),
    (Some(Key::Channel(2)), Square, 1458, 463, one("CH2")),
    (None, Square, 1458, 554, one("POD")),
    (Some(Key::Math), Square, 1458, 645, one("MATH")),
    (None, Square, 1458, 735, one("REF")),
    (None, Square, 1458, 825, one("BUS")),
    (Some(Key::Menu(Menu::Util)), Square, 1341, 509, one("UTIL")),
    (
        Some(Key::Menu(Menu::Probe(1))),
        Square,
        1341,
        825,
        one("MENU"),
    ),
    (Some(Key::AutoNorm), Oval, 1555, 554, either("AUTO", "NORM")),
    (Some(Key::Single), Oval, 1646, 554, one("SINGLE")),
    (Some(Key::Menu(Menu::Type)), Square, 1556, 735, one("TYPE")),
    (Some(Key::Slope), Oval, 1646, 735, one("SLOPE")),
    (
        Some(Key::Menu(Menu::Source)),
        Square,
        1556,
        825,
        one("SOURCE"),
    ),
    (
        Some(Key::Menu(Menu::Filter)),
        Square,
        1646,
        825,
        one("FILTER"),
    ),
    (Some(Key::NextMarker), Square, 1742, 357, one("▶")),
    (Some(Key::SetMarker), Oval, 1742, 419, either("SET", "CLR")),
    (Some(Key::PreviousMarker), Square, 1742, 483, one("◀")),
    (None, Square, 1846, 509, one("MENU")),
    (Some(Key::RunStop), Oval, 1742, 555, either("RUN", "STOP")),
    (Some(Key::Zoom), Round, 1742, 783, one("ZOOM")),
    (
        Some(Key::Menu(Menu::Acquire)),
        Square,
        1846,
        825,
        one("ACQUIRE"),
    ),
];

const KNOBS: [(Knob, i32, i32, i32); Knob::ALL.len()] = [
    (Knob::Universal, 1418, 168, 52),
    (Knob::VerticalPosition, 1341, 420, 37),
    (Knob::Volts, 1341, 691, 66),
    (Knob::Level, 1602, 420, 37),
    (Knob::HorizontalPosition, 1849, 420, 37),
    (Knob::Time, 1849, 691, 66),
];

/// Centers of the soft keys
const SOFT_KEYS: [i32; 6] = [237, 327, 418, 508, 599, 690];

const SCREEN_X: f64 = 136.0;
const SCREEN_Y: f64 = 125.0;
const SCREEN_SCALE: f64 = 1.419;

/// Color of the light in a key
fn light(key: Key, state: &State, screen: &Screen, ui: &Ui) -> &'static str {
    let lit = |on, color| if on { color } else { UNLIT };
    let active = |active| screen.active == active;
    match key {
        Key::Channel(1) => lit(active(Active::Channel(1)) && state.on("CHAN1:STAT"), YELLOW),
        Key::Channel(_) => lit(active(Active::Channel(2)) && state.on("CHAN2:STAT"), CYAN),
        Key::Math => lit(active(Active::Math) && state.on("CALC:QMAT:STAT"), RED),
        Key::Menu(Menu::Cursor) => lit(state.on("CURS:STAT"), BLUE),
        Key::QuickView => lit(state.on("MEAS:ALL"), BLUE),
        Key::ScrollBar => lit(ui.scroll, BLUE),
        Key::AutoNorm => lit(state.is("TRIG:A:MODE", "NORM"), RED),
        Key::Single => lit(state.single(), GREEN),
        Key::RunStop if state.running() => GREEN,
        Key::RunStop => RED,
        Key::Zoom => lit(state.on("TIM:ZOOM:STAT"), BLUE),
        _ => UNLIT,
    }
}

const VIEWS: Views = Views {
    front: [0, 0, 1970, 1110],
    display: [130, 119, 922, 692],
};

#[component]
pub fn Front(
    state: State,
    screen: Screen,
    ui: Ui,
    oncontrol: EventHandler<Control>,
    #[props(default)] collapsed: bool,
) -> Element {
    let knobs = Knob::ALL.map(|knob| {
        use_knob(EventHandler::new(move |clicks| {
            oncontrol.call(Control::Turn(knob, clicks));
        }))
    });
    let slope = state.get("TRIG:A:EDGE:SLOP");
    let slope_color = |off| if slope == off { "#9a9ba6" } else { "#2f9e44" };

    rsx! {
        svg {
            class: "rs-hmo1202 landscape",
            view_box: VIEWS.view_box(collapsed),
            style: VIEWS.style(collapsed),
            font_family: "Arial Narrow, Liberation Sans Narrow, Arial, Helvetica, sans-serif",
            font_weight: "bold",
            onmousemove: move |e| knobs.iter().for_each(|knob| knob.mousemove(e.clone())),
            onmouseup: move |_| knobs.iter().for_each(|knob| knob.release()),
            onmouseleave: move |_| knobs.iter().for_each(|knob| knob.release()),
            style { ".rs-hmo1202 .key {{ cursor: pointer; }} .rs-hmo1202 .key:active .cap {{ filter: brightness(0.8); }} .rs-hmo1202 .knob {{ cursor: ns-resize; }}" }

            // Case
            rect { x: "4", y: "6", width: "1962", height: "1100", rx: "50", fill: "#dddee6", stroke: "#b9bac4", stroke_width: "4" }
            path { d: "M6 890 H1964 V1056 Q1964 1104 1916 1104 H54 Q6 1104 6 1056 Z", fill: "#cfd0da" }
            path { d: "M6 889 H1964", stroke: "#a3a4b0", stroke_width: "4" }
            rect { x: "1238", y: "290", width: "680", height: "578", fill: "none", stroke: "#b9bac4", stroke_width: "2" }
            rect { x: "1508", y: "290", width: "180", height: "570", fill: "#b3b4bf" }

            // Name
            rect { x: "65", y: "24", width: "727", height: "56", rx: "14", fill: "#e6e7ee", stroke: "#9c9dab", stroke_width: "2" }
            path { d: "M110 30 L133 52 L110 74 L87 52 Z", fill: "#5d94cf" }
            text { x: "110", y: "60", font_size: "22", text_anchor: "middle", fill: WHITE, "RS" }
            text { x: "146", y: "63", font_size: "32", text_length: "322", fill: "#5d94cf", "ROHDE & SCHWARZ" }
            text { x: "496", y: "52", font_size: "27", fill: LABEL, "HMO1202 Series" }
            text { x: "496", y: "73", font_size: "17", fill: LABEL, "2 GSa/s / 2 MB Oscilloscope" }

            // Screen
            g { class: "display",
                rect { x: "127", y: "116", width: "928", height: "698", rx: "4", fill: "#17191c" }
                g { transform: "translate({SCREEN_X} {SCREEN_Y}) scale({SCREEN_SCALE})",
                    if !screen.url.is_empty() {
                        image { href: "{screen.url}", width: "640", height: "480" }
                    }
                    if let Some(menu) = ui.menu {
                        SoftMenu { menu, state: state.clone() }
                    }
                }
            }

            // Keys beside the screen
            g { fill: "none", stroke: "#b1b2be", stroke_width: "3",
                for y in SOFT_KEYS {
                    path { key: "{y}", d: "M1058 {y} H1160" }
                }
            }
            g { opacity: "0.5",
                ellipse { cx: "1192", cy: "84", rx: "28", ry: "28", fill: UNLIT, stroke: "#70717c", stroke_width: "3" }
                path { d: "M1183 74 A13 13 0 1 0 1201 74 M1192 66 V82", fill: "none", stroke: INK, stroke_width: "4" }
                title { "Not available in the application" }
            }
            for (index, y) in SOFT_KEYS.into_iter().enumerate() {
                GrayKey { key: "{index}", id: Key::Soft(index), y, oncontrol }
            }
            text { x: "1192", y: "767", font_size: "18", text_anchor: "middle", fill: LABEL, "MENU" }
            text { x: "1192", y: "788", font_size: "18", text_anchor: "middle", fill: LABEL, "OFF" }
            GrayKey { id: Key::MenuOff, y: 825, oncontrol }

            // Sections
            g { fill: BAND,
                rect { x: "1238", y: "28", width: "336", height: "27" }
                rect { x: "1584", y: "28", width: "108", height: "27" }
                rect { x: "1702", y: "28", width: "242", height: "27" }
                rect { x: "1238", y: "292", width: "262", height: "27" }
                rect { x: "1510", y: "292", width: "176", height: "27" }
                rect { x: "1698", y: "292", width: "246", height: "27" }
            }
            g { fill: WHITE, font_size: "22", text_anchor: "middle",
                for (x, y, label) in [(1406, 49, "CURSOR/MENU"), (1638, 49, "ANALYZE"), (1823, 49, "GENERAL"), (1369, 313, "VERTICAL"), (1598, 313, "TRIGGER"), (1821, 313, "HORIZONTAL")] {
                    text { key: "{label}", x, y, "{label}" }
                }
            }
            g { fill: LABEL, font_size: "20", text_anchor: "middle",
                for (id, x, y, label) in [(0, 1341, 372, "POSITION"), (1, 1602, 372, "LEVEL"), (2, 1849, 372, "POSITION"), (3, 1341, 612, "VOLTS/DIV"), (4, 1849, 612, "TIME/DIV"), (5, 1646, 622, "SLOPE"), (6, 1418, 105, "SELECT")] {
                    text { key: "{id}", x, y, "{label}" }
                }
            }
            // Which cursor the universal knob moves
            if state.on("CURS:STAT") && !ui.scroll {
                circle { cx: "1312", cy: "169", r: "17", fill: "#e2502d" }
                text { x: "1312", y: "177", font_size: "23", text_anchor: "middle", fill: WHITE, if ui.second_cursor { "2" } else { "1" } }
            }

            // Lights
            rect { x: "1529", y: "624", width: "54", height: "40", rx: "5", fill: if state.triggered() { GREEN } else { "#a5a8ae" } }
            text { x: "1556", y: "650", font_size: "15", text_anchor: "middle", fill: LABEL, "TRIG'd" }
            g { fill: "none", stroke_width: "5",
                path { d: "M1622 656 H1630 L1640 634 H1643", stroke: slope_color("NEG") }
                path { d: "M1650 634 H1653 L1663 656 H1671", stroke: slope_color("POS") }
            }

            // Keys and knobs
            for (index, &(key, shape, x, y, text)) in KEYS.iter().enumerate() {
                if let Some(id) = key {
                    g { key: "{index}",
                        if id == Key::SetMarker {
                            Pressable {
                                onpress: move |()| oncontrol.call(Control::Press(id)),
                                onhold: move |()| oncontrol.call(Control::Press(Key::ClearMarkers)),
                                Cap { shape, x, y, text, fill: UNLIT }
                                title { "Set a marker, hold for 2 seconds to delete all" }
                            }
                        } else {
                            Pressable { onpress: move |()| oncontrol.call(Control::Press(id)),
                                Cap { shape, x, y, text, fill: light(id, &state, &screen, &ui) }
                            }
                        }
                    }
                } else {
                    g { key: "{index}", opacity: "0.5",
                        Cap { shape, x, y, text, fill: UNLIT }
                        title { "Not available in the application" }
                    }
                }
            }
            for (index, (_, x, y, r)) in KNOBS.into_iter().enumerate() {
                g {
                    key: "{index}",
                    class: "knob",
                    onmousedown: move |e| knobs[index].mousedown(e),
                    onwheel: move |e| knobs[index].wheel(e),
                    circle { cx: x, cy: y, r, fill: "#fafafc", stroke: "#a9aab6", stroke_width: "4" }
                    g { transform: "translate({x} {y}) rotate({ui.turned[index] * 15 % 360})", stroke: "#c3c4cf", stroke_width: "4",
                        for angle in (0..360).step_by(45) {
                            path { key: "{angle}", transform: "rotate({angle})", d: "M0 {3 - r} v{r / 5}" }
                        }
                        path { d: "M0 {3 - r} v{r / 3}", stroke: "#7d7e8b", stroke_width: "5" }
                    }
                    title { "Scroll, or drag up and down" }
                }
            }

            Sockets {}
        }
    }
}

/// In the pixels of the screen. Looks like the menus of the oscilloscope.
#[component]
fn SoftMenu(menu: Menu, state: State) -> Element {
    rsx! {
        rect { x: "518", y: "0", width: "122", height: "480", fill: "#171317" }
        text { x: "526", y: "28", font_size: "16", font_weight: "normal", fill: "#ffff00", {menu.title()} }
        for (index, item) in menu.items().into_iter().enumerate() {
            g { key: "{item.label}", transform: "translate(522 {48 + index * 64})",
                rect { width: "118", height: "60", fill: if item.selected(&state) { "#0b3c9c" } else { "#3a383b" } }
                text { x: "6", y: "35", font_size: "16", font_weight: "normal", fill: if item.selected(&state) { "#8fd0ff" } else { "#e6e6e6" }, "{item.label}" }
            }
        }
    }
}

#[component]
fn GrayKey(id: Key, y: i32, oncontrol: EventHandler<Control>) -> Element {
    rsx! {
        Pressable { onpress: move |()| oncontrol.call(Control::Press(id)),
            rect { class: "cap", x: "1163", y: "{y - 22}", width: "58", height: "44", rx: "7", fill: "#b7b8c0", stroke: "#70717c", stroke_width: "3" }
        }
    }
}

#[component]
fn Cap(shape: Shape, x: i32, y: i32, text: Text, fill: &'static str) -> Element {
    let (first, second, bar) = text;
    let long = first.len().max(second.len()) > 6;
    let size = if long { 14 } else { 16 };
    rsx! {
        match shape {
            Square => {
                // The keys of the channels, for example, are narrower.
                let half = if first.len() > 4 || !second.is_empty() { 40 } else { 29 };
                rsx! {
                    rect { class: "cap", x: "{x - half}", y: "{y - 22}", width: "{2 * half}", height: "44", rx: "7", fill, stroke: "#70717c", stroke_width: "3" }
                }
            }
            Oval => rsx! {
                ellipse { class: "cap", cx: x, cy: y, rx: "36", ry: "25", fill, stroke: "#70717c", stroke_width: "3" }
            },
            Round => rsx! {
                circle { class: "cap", cx: x, cy: y, r: "31", fill, stroke: "#70717c", stroke_width: "3" }
            },
        }
        g { font_size: size, text_anchor: "middle", fill: INK,
            if second.is_empty() {
                text { x, y: "{y + 6}", "{first}" }
            } else {
                text { x, y: "{y - 5}", "{first}" }
                text { x, y: "{y + 14}", "{second}" }
            }
        }
        if bar {
            path { d: "M{x - 24} {y - 1}h48", stroke: INK, stroke_width: "1.5" }
        }
    }
}

/// Only drawn
#[component]
fn Sockets() -> Element {
    rsx! {
        g { fill: BAND,
            for (x, width) in [(24, 178), (211, 193), (413, 297), (719, 756), (1484, 218), (1711, 233)] {
                rect { key: "{x}", x, y: "894", width, height: "27" }
            }
        }
        g { fill: WHITE, font_size: "22", text_anchor: "middle",
            for (x, label) in [(113, "USB"), (308, "AUX OUT"), (558, "LOGIC CHANNEL POD"), (842, "PATTERN GENERATOR"), (1365, "EXT TRIG IN"), (1593, "CH1"), (1822, "CH2")] {
                text { key: "{label}", x, y: "915", "{label}" }
            }
        }
        rect { x: "1484", y: "921", width: "460", height: "168", fill: "#b3b4bf" }
        rect { x: "719", y: "921", width: "111", height: "168", fill: "#b3b4bf" }

        rect { x: "68", y: "990", width: "103", height: "48", rx: "3", fill: "#e9e9ee", stroke: "#4d4e57", stroke_width: "5" }
        rect { x: "84", y: "1016", width: "71", height: "14", fill: "#33343a" }

        path { d: "M419 985 H495 V993 H622 V985 H705 V1052 H419 Z", fill: "#c3c4cd", stroke: "#73747f", stroke_width: "3" }
        rect { x: "432", y: "998", width: "260", height: "42", fill: "#9d9eaa" }
        g { stroke: "#d9b63c", stroke_width: "5", stroke_dasharray: "5 14.5",
            path { d: "M455 1010 H675" }
            path { d: "M455 1028 H675" }
        }

        g { fill: "#e4e5ea", stroke: "#8b8c97", stroke_width: "2",
            for x in [746, 809, 851, 882, 913] {
                rect { key: "{x}", x: "{x - 5}", y: "982", width: "10", height: "40", rx: "3" }
            }
        }
        path { d: "M746 1028 v14 M734 1042 h24 M738 1042 l-5 10 M746 1042 l-5 10 M754 1042 l-5 10 M798 1052 h6 v-14 h10 v14 h8", fill: "none", stroke: LABEL, stroke_width: "2.5" }

        g { fill: LABEL, font_size: "16", text_anchor: "middle",
            for (x, y, label) in [(562, 1080, "USE RECOMMENDED PROBE ONLY"), (775, 945, "PROBE COMP."), (809, 971, "S0"), (851, 971, "S1"), (882, 971, "S2"), (913, 971, "S3"), (1365, 1080, "1 MΩ   16 pF max. 100 Vp"), (1708, 1080, "1 MΩ   16 pF max. 200 Vp"), (1708, 993, "50 Ω"), (1708, 1013, "≤ 5 VRMS")] {
                text { key: "{label}", x, y, "{label}" }
            }
        }
        for x in [308, 1365, 1593, 1822] {
            g { key: "{x}", transform: "translate({x} 992)",
                circle { r: "67", fill: "#8f909b" }
                rect { x: "-48", y: "-8", width: "96", height: "16", rx: "5", fill: "#b39a3d" }
                circle { r: "40", fill: "#d8bf58", stroke: "#8e7a2c", stroke_width: "3" }
                circle { r: "25", fill: "#f1ecd9", stroke: "#8e7a2c", stroke_width: "3" }
                circle { r: "6", fill: "#c8a93c", stroke: "#6d5d20", stroke_width: "2" }
            }
        }
    }
}
