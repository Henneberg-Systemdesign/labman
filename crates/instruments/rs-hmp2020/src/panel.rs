// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Front view of the supply, with working controls.

use std::time::Duration;

use dioxus::prelude::*;
use labman_ui::{InstrumentRef, Pressable, Views, use_knob};

use crate::{
    device::{Channel, State, Supply},
    lcd::Lcd,
    protocol::{CHANNELS, Quantity},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// From 0
    Channel(usize),
    Output,
    Voltage,
    Current,
    Fuse,
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Press(Key),
    /// Clicks of the knob, positive for clockwise.
    Turn(i32),
}

/// What the knob and the channel keys do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Channel keys select which channels are switched by the output key.
    #[default]
    Normal,
    /// The knob changes a setting, channel keys select of which channel.
    Adjust(Quantity),
    /// Channel keys switch their fuse.
    Fuse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Edit {
    pub mode: Mode,
    pub channel: usize,
    /// 0 to 4, from tens to thousandths.
    pub digit: usize,
}

const LAST_DIGIT: usize = 4;

impl Edit {
    /// Change of a setting by one at the selected digit.
    fn step(&self, quantity: Quantity) -> i32 {
        (10 * quantity.unit() / 10_u32.pow(self.digit as u32)) as i32
    }
}

/// Like the key fallback time of the supply.
const FALLBACK_TIME: Duration = Duration::from_secs(10);

#[component]
pub(crate) fn Panel(instrument: InstrumentRef, collapsed: bool) -> Element {
    let mut state = use_signal(|| instrument.downcast::<Supply>().map(|s| *s.state().borrow()));
    let mut edit = use_signal(|| Edit {
        digit: 1,
        ..Edit::default()
    });
    let mut edits = use_signal(|| 0_u32);
    let mut turned = use_signal(|| 0_i32);

    let source = instrument.clone();
    use_future(move || {
        let updates = source.downcast::<Supply>().map(Supply::state);
        async move {
            let Some(mut updates) = updates else { return };
            loop {
                let current = *updates.borrow_and_update();
                state.set(Some(current));
                if updates.changed().await.is_err() {
                    break;
                }
            }
        }
    });

    let oncontrol = move |control: Control| {
        let Some(supply) = instrument.downcast::<Supply>() else {
            return;
        };
        let now = *supply.state().borrow();
        let mut next = edit();
        let mut toggle = |mode| {
            next.mode = if next.mode == mode {
                Mode::Normal
            } else {
                mode
            };
        };
        match control {
            Control::Press(Key::Output) => supply.set_output(!now.output),
            Control::Press(Key::Voltage) => toggle(Mode::Adjust(Quantity::Voltage)),
            Control::Press(Key::Current) => toggle(Mode::Adjust(Quantity::Current)),
            Control::Press(Key::Fuse) => toggle(Mode::Fuse),
            Control::Press(Key::Channel(channel)) => match next.mode {
                Mode::Normal => supply.set_selected(channel, !now.channels[channel].selected),
                Mode::Adjust(_) => next.channel = channel,
                Mode::Fuse => supply.set_fuse(channel, !now.channels[channel].fuse),
            },
            Control::Press(Key::Left) => next.digit = next.digit.saturating_sub(1),
            Control::Press(Key::Right) => next.digit = (next.digit + 1).min(LAST_DIGIT),
            Control::Press(Key::Up | Key::Down) | Control::Turn(_) => {
                let clicks = match control {
                    Control::Turn(clicks) => clicks,
                    Control::Press(Key::Up) => 1,
                    _ => -1,
                };
                if let Mode::Adjust(quantity) = next.mode {
                    supply.adjust(next.channel, quantity, clicks * next.step(quantity));
                    if matches!(control, Control::Turn(_)) {
                        turned += clicks;
                    }
                }
            }
        }
        edit.set(next);
        edits += 1;
        let this = edits();
        if next.mode != Mode::Normal {
            spawn(async move {
                tokio::time::sleep(FALLBACK_TIME).await;
                if edits() == this {
                    edit.write().mode = Mode::Normal;
                }
            });
        }
    };

    rsx! {
        if let Some(state) = state() {
            Front { state, edit: edit(), turned: turned(), oncontrol, collapsed }
        }
    }
}

const INK: &str = "#25282b";
const BLUE: &str = "#6db7ff";
const GREEN: &str = "#7fe89a";
const RED: &str = "#ff7a70";
const UNLIT: &str = "#c9cccf";
const WHITE: &str = "#ffffff";

const VIEWS: Views = Views {
    front: [-2, 2, 2012, 568],
    display: [194, 124, 728, 214],
};

#[component]
pub fn Front(
    state: State,
    edit: Edit,
    /// Knob position in clicks.
    turned: i32,
    oncontrol: EventHandler<Control>,
    /// Show only the display.
    #[props(default)]
    collapsed: bool,
) -> Element {
    let knob = use_knob(EventHandler::new(move |clicks| {
        oncontrol.call(Control::Turn(clicks));
    }));
    let adjusting = matches!(edit.mode, Mode::Adjust(_));
    let arrow = if adjusting { WHITE } else { UNLIT };
    let lit = |on| if on { WHITE } else { UNLIT };
    let channel_color = |index: usize| {
        let channel = &state.channels[index];
        if adjusting && edit.channel == index || edit.mode == Mode::Fuse && channel.fuse {
            BLUE
        } else if !channel.selected {
            UNLIT
        } else if state.output && channel.condition.constant_current() {
            RED
        } else {
            GREEN
        }
    };

    rsx! {
        svg {
            class: "rs-hmp2020 landscape",
            view_box: VIEWS.view_box(collapsed),
            style: VIEWS.style(collapsed),
            font_family: "Arial Narrow, Liberation Sans Narrow, Arial, Helvetica, sans-serif",
            font_weight: "bold",
            onmousemove: move |e| knob.mousemove(e),
            onmouseup: move |_| knob.release(),
            onmouseleave: move |_| knob.release(),
            style { ".rs-hmp2020 .key {{ cursor: pointer; }} .rs-hmp2020 .key:active .cap {{ filter: brightness(0.8); }} .rs-hmp2020 .knob {{ cursor: ns-resize; }} .rs-hmp2020 .blink {{ animation: hmp2020-blink 0.8s steps(1) infinite; }} @keyframes hmp2020-blink {{ 50% {{ opacity: 0.2; }} }}" }

            // Case
            rect { x: "4", y: "8", width: "2000", height: "556", rx: "52", fill: "#f1f2f2", stroke: "#cfd2d3", stroke_width: "3" }
            path { d: "M38 66 Q38 44 60 44 H1948 Q1970 44 1970 66 V346 H38 Z", fill: "#53575d" }
            path { d: "M38 350 H1970 V502 Q1970 524 1948 524 H60 Q38 524 38 502 Z", fill: "#c6c8ca" }

            // Mains switch, only drawn
            g { fill: "none", stroke: "white", stroke_width: "3",
                path { d: "M90 82 h6 v-12 h10 v12 h8 M114 82 v-20 h10 v20 M98 88 v10" }
                circle { cx: "119", cy: "93", r: "5" }
                path { d: "M107 160 L126 191 H88 Z M107 171 V181 M107 184 V187" }
            }
            rect { x: "78", y: "108", width: "62", height: "40", rx: "4", fill: "#dd1f26", stroke: "#8d1015", stroke_width: "3" }

            // Labels
            g { fill: "white",
                text { x: "196", y: "97", font_size: "36", text_length: "398", "ROHDE & SCHWARZ" }
                text { x: "625", y: "80", font_size: "32", text_length: "144", "HMP2020" }
                text { x: "982", y: "80", font_size: "32", text_anchor: "end", "188 W" }
                text { x: "625", y: "106", font_size: "22", text_length: "356", "Programmable Power Supply" }
                text { x: "940", y: "200", font_size: "27", "Ch1" }
                text { x: "940", y: "277", font_size: "27", "Ch2" }
            }

            // Display
            g { class: "display",
                rect { x: "194", y: "124", width: "728", height: "214", rx: "8", fill: "#3b3f44" }
                rect { x: "198", y: "128", width: "720", height: "206", rx: "5", fill: "#b9c4ca" }
                g { transform: "translate(203 130) scale(2.78)", fill: "none", stroke: "#1f3b7a", stroke_width: "1.7",
                    for index in 0..CHANNELS {
                        Row { key: "{index}", index, channel: state.channels[index], output: state.output, edit }
                    }
                }
            }

            // Knob and arrow keys
            g {
                ArrowKey { id: Key::Up, cx: 1197, cy: 94, angle: 0, fill: arrow, oncontrol }
                ArrowKey { id: Key::Right, cx: 1305, cy: 200, angle: 90, fill: arrow, oncontrol }
                ArrowKey { id: Key::Down, cx: 1197, cy: 307, angle: 180, fill: arrow, oncontrol }
                ArrowKey { id: Key::Left, cx: 1089, cy: 200, angle: 270, fill: arrow, oncontrol }
            }
            g {
                class: "knob",
                onmousedown: move |e| knob.mousedown(e),
                onwheel: move |e| knob.wheel(e),
                circle { cx: "1197", cy: "201", r: "69", fill: "#f4f4f4", stroke: "#b9bcbf", stroke_width: "4" }
                g { transform: "rotate({turned * 15 % 360} 1197 201)", stroke: "#d5d7d8", stroke_width: "4",
                    for angle in (0..360).step_by(45) {
                        path { key: "{angle}", transform: "rotate({angle} 1197 201)", d: "M1197 136 v16" }
                    }
                    path { d: "M1197 136 v30", stroke: "#8f9396", stroke_width: "5" }
                }
                title { "After Voltage or Current: scroll, or drag up and down" }
            }

            // Keys
            for (index, x) in [1477, 1611].into_iter().enumerate() {
                RoundKey { key: "{index}", id: Key::Channel(index), x, label: "Ch{index + 1}", fill: channel_color(index), oncontrol }
            }
            RoundKey { id: Key::Output, x: 1880, label: "Output", fill: lit(state.output), oncontrol }
            path { d: "M1436 157 H1920", stroke: "#a9acb0", stroke_width: "3" }
            SquareKey { id: Key::Voltage, x: 1477, y: 212, label: "Voltage", fill: lit(edit.mode == Mode::Adjust(Quantity::Voltage)), oncontrol }
            SquareKey { id: Key::Current, x: 1477, y: 298, label: "Current", fill: lit(edit.mode == Mode::Adjust(Quantity::Current)), oncontrol }
            SquareKey { id: Key::Fuse, x: 1611, y: 298, label: "Fuse", fill: lit(edit.mode == Mode::Fuse), oncontrol }
            for (x, y, label) in [(1611, 212, "Track"), (1745, 212, "Store"), (1880, 212, "Menu"), (1745, 298, "Recall"), (1880, 298, "Remote")] {
                g { key: "{label}", opacity: "0.5",
                    SquareCap { x, y, label, fill: UNLIT }
                    title { "Not available in the application" }
                }
            }

            // Sockets
            rect { x: "68", y: "404", width: "77", height: "114", fill: "#5b8fcb" }
            circle { cx: "106", cy: "443", r: "30", fill: "#d9dadb", stroke: "#8b8f92", stroke_width: "3" }
            circle { cx: "106", cy: "443", r: "15", fill: "#3b3a38" }
            path { d: "M106 476 v12 M90 488 h34 M94 488 l-6 12 M107 488 l-6 12 M120 488 l-6 12", fill: "none", stroke: "white", stroke_width: "3" }
            for (index, x, rating) in [(1, 246, "0 … 32 V / 0 … 10 A / 160 W max."), (2, 862, "0 … 32 V / 0 … 5 A / 80 W max.")] {
                g { key: "{index}", transform: "translate({x} 0)", fill: INK, text_anchor: "middle", font_size: "19",
                    for (cx, color, label) in [(0, "#2b2b2c", "Sense"), (135, "#45b1ec", "−"), (269, "#e8404c", "+"), (404, "#2b2b2c", "Sense")] {
                        g { key: "{cx}",
                            text { x: cx, y: "378", font_size: if label.len() > 3 { "19" } else { "32" }, "{label}" }
                            circle { cx, cy: "444", r: "49", fill: color }
                            circle { cx, cy: "444", r: "34", fill: "#111113" }
                            circle { cx, cy: "444", r: "20", fill: "none", stroke: color, stroke_width: "6" }
                        }
                    }
                    text { x: "200", y: "379", font_size: "25", "Ch{index}" }
                    text { x: "202", y: "514", font_size: "16", "{rating}" }
                    text { x: "476", y: "466", font_size: "14", "max." }
                    text { x: "476", y: "482", font_size: "14", "150 Vpk" }
                    path { d: "M476 487 v13 M458 500 h36 M464 505 h24 M470 510 h12 M509 374 V500", fill: "none", stroke: INK, stroke_width: "3" }
                }
            }
        }
    }
}

/// Below 1 A, the supply shows milliamperes. `padded` keeps every digit at its
/// place, for selecting one.
fn format(quantity: Quantity, value: u32, padded: bool) -> String {
    let value_f = f64::from(value) / f64::from(quantity.unit());
    match quantity {
        Quantity::Voltage if padded => format!("{value_f:06.3} V"),
        Quantity::Voltage => format!("{value_f:.3} V"),
        Quantity::Current if padded => {
            // Tenths of milliamperes do not fit and must not round up.
            format!("{:02}.{:03} A", value / 10_000, value % 10_000 / 10)
        }
        Quantity::Current if value < quantity.unit() => format!("{:.1} mA", value_f * 1000.0),
        Quantity::Current => format!("{value_f:.3} A"),
    }
}

/// Measured values while the output is on, otherwise the settings.
#[component]
fn Row(index: usize, channel: Channel, output: bool, edit: Edit) -> Element {
    let y = 13.0 + 28.0 * index as f64;
    let on = output && channel.selected;
    let shown = |quantity: Quantity, measured: u32| {
        let editing = edit.mode == Mode::Adjust(quantity) && edit.channel == index;
        let value = if on && !editing {
            measured
        } else {
            channel.setting(quantity)
        };
        let text = format(quantity, value, editing);
        (value, text, editing.then_some(edit.digit))
    };
    let (volts, voltage, voltage_digit) = shown(Quantity::Voltage, channel.measured_voltage);
    let (amps, current, current_digit) = shown(Quantity::Current, channel.measured_current);
    // In 1 mV and 0.1 mA
    let watts = f64::from(volts) * f64::from(amps) / 1e7;
    let tripped = channel.condition.ovp_tripped() || channel.condition.fuse_tripped();
    let note = if channel.condition.ovp_tripped() {
        "OVP"
    } else if channel.fuse || tripped {
        "FUSE"
    } else {
        ""
    };
    rsx! {
        Lcd { text: voltage, right: 94.0, y, selected: voltage_digit }
        Lcd { text: current, right: 209.0, y, selected: current_digit }
        Lcd { text: "{watts:.1} W", right: 249.0, y: y + 10.5, scale: 0.42 }
        if !note.is_empty() {
            Lcd { text: note, right: 249.0, y: y - 1.0, scale: 0.42, blink: tripped }
        }
    }
}

#[component]
fn RoundKey(
    id: Key,
    x: i32,
    label: String,
    fill: &'static str,
    oncontrol: EventHandler<Control>,
) -> Element {
    rsx! {
        Pressable { onpress: move |()| oncontrol.call(Control::Press(id)),
            ellipse { class: "cap", cx: x, cy: "106", rx: "44", ry: "24", fill, stroke: "#2f3236", stroke_width: "3" }
            text { x, y: "113", font_size: "21", text_anchor: "middle", fill: INK, "{label}" }
        }
    }
}

#[component]
fn SquareKey(
    id: Key,
    x: i32,
    y: i32,
    label: &'static str,
    fill: &'static str,
    oncontrol: EventHandler<Control>,
) -> Element {
    rsx! {
        Pressable { onpress: move |()| oncontrol.call(Control::Press(id)),
            SquareCap { x, y, label, fill }
        }
    }
}

#[component]
fn SquareCap(x: i32, y: i32, label: &'static str, fill: &'static str) -> Element {
    rsx! {
        rect { class: "cap", x: "{x - 41}", y: "{y - 25}", width: "82", height: "50", rx: "7", fill, stroke: "#2f3236", stroke_width: "3" }
        text { x, y: "{y + 7}", font_size: "20", text_anchor: "middle", fill: INK, "{label}" }
    }
}

#[component]
fn ArrowKey(
    id: Key,
    cx: i32,
    cy: i32,
    angle: i32,
    fill: &'static str,
    oncontrol: EventHandler<Control>,
) -> Element {
    rsx! {
        Pressable { onpress: move |()| oncontrol.call(Control::Press(id)),
            g { transform: "translate({cx} {cy}) rotate({angle})",
                path { class: "cap", d: "M-52 -12 Q0 -36 52 -12 L38 22 Q0 8 -38 22 Z", fill, stroke: "#2f3236", stroke_width: "3", stroke_linejoin: "round" }
                path { d: "M0 -14 L7 0 H-7 Z", fill: INK }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Quantity::*;

    #[test]
    fn shows_values_like_the_supply() {
        assert_eq!(format(Voltage, 28_000, false), "28.000 V");
        assert_eq!(format(Voltage, 5_600, false), "5.600 V");
        assert_eq!(format(Current, 28_670, false), "2.867 A");
        assert_eq!(format(Current, 8_740, false), "874.0 mA");
        assert_eq!(format(Current, 100_000, false), "10.000 A");
    }

    #[test]
    fn digits_match_their_steps() {
        assert_eq!(format(Voltage, 5_600, true), "05.600 V");
        assert_eq!(format(Current, 8_749, true), "00.874 A");
        let step = |quantity, digit| {
            let edit = Edit {
                digit,
                ..Edit::default()
            };
            edit.step(quantity)
        };
        assert_eq!((step(Voltage, 0), step(Voltage, LAST_DIGIT)), (10_000, 1));
        assert_eq!((step(Current, 1), step(Current, LAST_DIGIT)), (10_000, 10));
    }
}
