// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Front view of the supply, with working controls.

use std::time::Duration;

use dioxus::prelude::*;
use labman_ui::{InstrumentRef, Pressable, SevenSegments, segments_of};

use crate::{
    device::{State, Supply},
    protocol::Quantity,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// 1 to 4
    Memory(u8),
    Lock,
    Ocp,
    Ovp,
    Output,
    Left,
    Right,
    VoltageCurrent,
}

impl Key {
    /// Has a second function when held for 2 seconds.
    fn can_hold(self) -> bool {
        matches!(self, Key::Memory(_) | Key::Lock | Key::Ocp)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Press(Key),
    Hold(Key),
    /// One click of the knob, positive for clockwise.
    Turn(i32),
}

/// What the knob changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edit {
    pub quantity: Quantity,
    /// 0 to 3, from the left.
    pub digit: usize,
    /// Show the setting instead of the measured value.
    pub active: bool,
}

const EDIT_TIME: Duration = Duration::from_secs(5);

#[component]
pub(crate) fn Panel(instrument: InstrumentRef) -> Element {
    let mut state = use_signal(|| instrument.downcast::<Supply>().map(|s| *s.state().borrow()));
    let mut edit = use_signal(|| Edit {
        quantity: Quantity::Voltage,
        digit: 1,
        active: false,
    });
    let mut edits = use_signal(|| 0_u32);
    let mut locked = use_signal(|| false);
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

    let mut start_edit = move || {
        edit.write().active = true;
        edits += 1;
        let this = edits();
        spawn(async move {
            tokio::time::sleep(EDIT_TIME).await;
            if edits() == this {
                edit.write().active = false;
            }
        });
    };

    let oncontrol = move |control: Control| {
        let Some(supply) = instrument.downcast::<Supply>() else {
            return;
        };
        let now = *supply.state().borrow();
        let output = now.status.output();
        // Switching off must always work.
        let allowed = match control {
            Control::Hold(Key::Lock) => true,
            Control::Press(Key::Output) => !locked() || output,
            _ => !locked(),
        };
        if !allowed {
            return;
        }
        match control {
            Control::Press(Key::Output) => supply.set_output(!output),
            Control::Press(Key::Lock) => locked.set(true),
            Control::Hold(Key::Lock) => locked.set(false),
            Control::Press(Key::Ocp) => supply.set_ocp(now.ocp != Some(true)),
            Control::Hold(Key::Ocp) => supply.set_beep(!now.status.beep()),
            Control::Press(Key::Ovp) => supply.set_ovp(now.ovp != Some(true)),
            Control::Press(Key::Memory(m)) => supply.recall(m),
            Control::Hold(Key::Memory(m)) => supply.save(m),
            Control::Press(Key::VoltageCurrent) => {
                let quantity = match edit().quantity {
                    Quantity::Voltage => Quantity::Current,
                    Quantity::Current => Quantity::Voltage,
                };
                edit.write().quantity = quantity;
                start_edit();
            }
            Control::Press(Key::Left) => {
                let digit = edit().digit.saturating_sub(1);
                edit.write().digit = digit;
                start_edit();
            }
            Control::Press(Key::Right) => {
                let digit = (edit().digit + 1).min(3);
                edit.write().digit = digit;
                start_edit();
            }
            Control::Turn(clicks) => {
                let step = [1000, 100, 10, 1][edit().digit];
                supply.adjust(edit().quantity, clicks * step);
                turned += clicks;
                start_edit();
            }
            Control::Hold(_) => {}
        }
    };

    rsx! {
        if let Some(state) = state() {
            Front { state, edit: edit(), locked: locked(), turned: turned(), oncontrol }
        }
    }
}

const CASE: &str = "#e6e5da";
const INK: &str = "#4a4d50";
const LED_ON: &str = "#ff3b4e";
const LED_OFF: &str = "#3a1a1c";

/// Vertical mouse movement that counts as one click of the knob, in pixels.
const DRAG_STEP: f64 = 12.0;
/// Likewise for scrolling. One notch of a mouse wheel is more than this.
const SCROLL_STEP: f64 = 30.0;

#[component]
pub fn Front(
    state: State,
    edit: Edit,
    locked: bool,
    /// Knob position in clicks.
    turned: i32,
    oncontrol: EventHandler<Control>,
) -> Element {
    let mut drag = use_signal(|| None::<f64>);
    let mut scrolled = use_signal(|| 0.0);

    let output = state.status.output();
    let shown = |quantity: Quantity, measured: u32| {
        let editing = edit.active && edit.quantity == quantity;
        let value = if output && !editing {
            Some(measured)
        } else {
            state.setting(quantity)
        };
        let text = value.map_or_else(String::new, |v| quantity.format(v));
        (text, editing.then_some(edit.digit))
    };
    let (voltage, voltage_digit) = shown(Quantity::Voltage, state.measured_voltage);
    let (current, current_digit) = shown(Quantity::Current, state.measured_current);

    let cv = state.status.constant_voltage();
    let leds = [
        (577, 137, "OVP", state.ovp == Some(true)),
        (577, 187, "OCP", state.ocp == Some(true)),
        (577, 238, "C.C", output && !cv),
        (577, 288, "C.V", output && cv),
        (577, 338, "OUT", output),
        (727, 137, "M1", state.memory == Some(1)),
        (727, 187, "M2", state.memory == Some(2)),
        (727, 238, "M3", state.memory == Some(3)),
        (727, 288, "M4", state.memory == Some(4)),
        (727, 338, "M5", state.memory == Some(5)),
    ];

    rsx! {
        svg {
            class: "korad-ka3005p",
            view_box: "160 12 704 1000",
            font_family: "Arial, Helvetica, sans-serif",
            font_weight: "bold",
            onmousemove: move |e| {
                if let Some(start) = drag() {
                    let y = e.client_coordinates().y;
                    let clicks = ((start - y) / DRAG_STEP).trunc();
                    if clicks != 0.0 {
                        drag.set(Some(start - clicks * DRAG_STEP));
                        oncontrol.call(Control::Turn(clicks as i32));
                    }
                }
            },
            onmouseup: move |_| drag.set(None),
            onmouseleave: move |_| drag.set(None),
            style { ".korad-ka3005p .key {{ cursor: pointer; }} .korad-ka3005p .key:active rect {{ fill: #a3aaa8; }} .korad-ka3005p .knob {{ cursor: ns-resize; }} .korad-ka3005p .selected {{ animation: korad-blink 0.8s steps(1) infinite; }} @keyframes korad-blink {{ 50% {{ opacity: 0.25; }} }}" }

            rect { x: "166", y: "18", width: "692", height: "988", rx: "14", fill: CASE, stroke: "#b5b4a8", stroke_width: "3" }
            // Display
            rect { x: "186", y: "38", width: "652", height: "366", fill: "#0c0c0e" }
            g { fill: "#c9ccd0",
                text { x: "214", y: "86", font_size: "32", letter_spacing: "2", "KORAD" }
                text { x: "626", y: "84", font_size: "17", "KA3005P   30V 5A" }
                text { x: "214", y: "177", font_size: "24", "V" }
                text { x: "213", y: "318", font_size: "24", "A" }
                text { x: "498", y: "384", font_size: "13.5", "PROGRAMMABLE DC LAB POWER SUPPLY" }
                for (x, y, label, on) in leds {
                    g { key: "{label}", class: if on { "led on" } else { "led" },
                        circle { cx: x, cy: y, r: "9", fill: if on { LED_ON } else { LED_OFF } }
                        text { x: "{x + 29}", y: "{y + 8}", font_size: "23", "{label}" }
                    }
                }
            }
            Digits { y: 117, text: voltage, selected: voltage_digit }
            Digits { y: 258, text: current, selected: current_digit }

            // Frames and labels
            g { fill: "none", stroke: "#7a7d80", stroke_width: "2",
                path { d: "M264 455 H254 V815 H396 V455 H386" }
                path { d: "M636 436 H596 Q586 436 586 446 V812 Q586 822 596 822 H818 Q828 822 828 812 V446 Q828 436 818 436 H778" }
            }
            g { fill: INK, text_anchor: "middle", font_size: "17",
                text { x: "323", y: "442", "MEMORY" }
                text { x: "325", y: "460", font_size: "13", "RECALL / SAVE" }
                text { x: "464", y: "458", "UNLOCK" }
                text { x: "464", y: "551", text_decoration: "underline", "BEEP" }
                text { x: "706", y: "443", font_size: "20", "ADJUST" }
            }

            PushKey { id: Key::Memory(1), x: 282, y: 475, label: "M1", oncontrol }
            PushKey { id: Key::Memory(2), x: 282, y: 568, label: "M2", oncontrol }
            PushKey { id: Key::Memory(3), x: 282, y: 661, label: "M3", oncontrol }
            PushKey { id: Key::Memory(4), x: 282, y: 754, label: "M4", oncontrol }
            PushKey { id: Key::Lock, x: 425, y: 475, label: "Lock", lit: locked, oncontrol }
            PushKey { id: Key::Ocp, x: 425, y: 568, label: "OCP", oncontrol }
            PushKey { id: Key::Ovp, x: 425, y: 661, label: "OVP", oncontrol }
            rect { x: "416", y: "745", width: "98", height: "66", rx: "5", fill: "#7d8587" }
            PushKey { id: Key::Output, x: 425, y: 754, label: "Off/On", lit: output, oncontrol }
            PushKey { id: Key::Left, x: 633, y: 678, w: 60, h: 41, label: "<", oncontrol }
            PushKey { id: Key::Right, x: 713, y: 678, w: 60, h: 41, label: ">", oncontrol }
            PushKey { id: Key::VoltageCurrent, x: 639, y: 754, w: 128, label: "Volt / Curr", oncontrol }

            // Knob
            g {
                class: "knob",
                onmousedown: move |e| {
                    e.prevent_default();
                    drag.set(Some(e.client_coordinates().y));
                },
                onwheel: move |e| {
                    e.prevent_default();
                    let total = scrolled() + e.delta().strip_units().y;
                    if total.abs() < SCROLL_STEP {
                        scrolled.set(total);
                    } else {
                        scrolled.set(0.0);
                        // Scrolling up increases.
                        oncontrol.call(Control::Turn(if total < 0.0 { 1 } else { -1 }));
                    }
                },
                circle { cx: "706", cy: "555", r: "92", fill: "#cfcec3", stroke: "#a9a89d", stroke_width: "3", stroke_dasharray: "4 3" }
                circle { cx: "706", cy: "555", r: "86", fill: "#efeee5" }
                g { transform: "rotate({turned * 15 % 360} 706 555)",
                    circle { cx: "746", cy: "518", r: "26", fill: "#dddcd0", stroke: "#bdbcb0", stroke_width: "2" }
                }
                title { "Scroll, or drag up and down" }
            }

            // Only drawn, the mains switch cannot be operated remotely.
            rect { x: "184", y: "856", width: "656", height: "116", fill: "#d9d8ce", stroke: "#b5b4a8" }
            text { x: "187", y: "882", font_size: "15", fill: INK, "POWER" }
            circle { cx: "290", cy: "921", r: "48", fill: "#f1f0e8", stroke: "#a9a89d", stroke_width: "3" }
            for (x, color, label) in [(488, "#b5232b", "+"), (613, "#26292b", "−"), (742, "#1f8a4c", "⏚")] {
                g { key: "{label}",
                    text { x: "{x - 60}", y: "886", font_size: "24", text_anchor: "middle", fill: INK, "{label}" }
                    circle { cx: x, cy: "926", r: "43", fill: color }
                    circle { cx: x, cy: "926", r: "33", fill: "#e9e8de" }
                    circle { cx: x, cy: "926", r: "15", fill: "#55585a" }
                }
            }
        }
    }
}

#[component]
fn Digits(y: i32, text: String, selected: Option<usize>) -> Element {
    // "12.34" as digits with a flag for the point after them.
    let mut digits: Vec<(char, bool)> = Vec::new();
    for c in text.chars() {
        match digits.last_mut() {
            Some(last) if c == '.' => last.1 = true,
            _ => digits.push((c, false)),
        }
    }
    rsx! {
        rect { x: "270", y, width: "254", height: "104", fill: "#1d0a0c" }
        g { fill: LED_ON,
            for (i, (c, point)) in digits.into_iter().enumerate() {
                g {
                    key: "{i}",
                    class: if selected == Some(i) { "selected" },
                    transform: "translate({279 + i as i32 * 62} {y + 15}) scale(0.78) skewX(-5)",
                    SevenSegments { on: segments_of(c), point }
                }
            }
        }
    }
}

#[component]
fn PushKey(
    id: Key,
    x: i32,
    y: i32,
    #[props(default = 78)] w: i32,
    #[props(default = 49)] h: i32,
    label: &'static str,
    #[props(default)] lit: bool,
    oncontrol: EventHandler<Control>,
) -> Element {
    let onhold = EventHandler::new(move |()| oncontrol.call(Control::Hold(id)));
    rsx! {
        Pressable {
            onpress: move |()| oncontrol.call(Control::Press(id)),
            onhold: id.can_hold().then_some(onhold),
            rect { x, y, width: w, height: h, rx: "5", fill: if lit { "#f2b8a0" } else { "#c3c9c6" }, stroke: "#5e6466", stroke_width: "3" }
            text { x: "{x + w / 2}", y: "{y + h / 2 + 7}", font_size: "20", text_anchor: "middle", fill: "#33373a", "{label}" }
        }
    }
}
