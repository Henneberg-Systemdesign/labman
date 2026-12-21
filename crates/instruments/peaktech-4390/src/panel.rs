// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Front view of the meter, drawn in units of 0.2 mm.

use dioxus::prelude::*;
use labman_ui::{InstrumentRef, SevenSegments, Views};

use crate::{
    device::Meter,
    protocol::{Display, Position},
};

#[component]
pub(crate) fn Panel(instrument: InstrumentRef, collapsed: bool) -> Element {
    let mut display = use_signal(|| None::<Display>);
    let mut position = use_signal(|| Position::Off);

    use_future(move || {
        let updates = instrument.downcast::<Meter>().map(Meter::display);
        async move {
            let Some(mut updates) = updates else { return };
            loop {
                let shown = *updates.borrow_and_update();
                display.set(shown);
                match shown {
                    // Maybe only the USB mode is off, but we cannot tell.
                    None => position.set(Position::Off),
                    // Keep the last position if the symbols do not tell.
                    Some(d) => {
                        if let Some(p) = d.position() {
                            position.set(p);
                        }
                    }
                }
                if updates.changed().await.is_err() {
                    break;
                }
            }
        }
    });

    rsx! {
        Front { display: display(), position: position(), collapsed }
        if display().is_none() {
            p { class: "hint",
                "No data. The meter is off, or its USB mode is not enabled: hold REL/USB for 2 seconds until USB appears on the display."
            }
        }
    }
}

const BLUE: &str = "#2f56b0";
const BODY: &str = "#dcdcd6";
const INK: &str = "#33363b";
const PRINT_BLUE: &str = "#4a63b5";

const VIEWS: Views = Views {
    front: [0, 0, 430, 925],
    display: [58, 76, 314, 194],
};

/// The complete front. Pure function of what the meter reports.
#[component]
pub fn Front(
    display: Option<Display>,
    position: Position,
    #[props(default)] collapsed: bool,
) -> Element {
    rsx! {
        svg {
            class: "peaktech-4390",
            view_box: VIEWS.view_box(collapsed),
            style: VIEWS.style(collapsed),
            font_family: "Arial, Helvetica, sans-serif",
            // Holster and body
            path {
                d: "M40 14 Q215 -8 390 14 Q420 18 420 50 L412 420 L426 870 Q426 905 390 911 Q215 932 40 911 Q4 905 4 870 L18 420 L10 50 Q10 18 40 14 Z",
                fill: BLUE, stroke: "#1f3c80", stroke_width: "3",
            }
            path {
                d: "M52 34 Q215 14 378 34 Q398 37 398 60 L391 420 L402 862 Q402 885 378 889 Q215 906 52 889 Q28 885 28 862 L39 420 L32 60 Q32 37 52 34 Z",
                fill: BODY, stroke: "#a9a9a2", stroke_width: "2",
            }
            // Display
            rect { x: "48", y: "46", width: "334", height: "234", rx: "8", fill: "#c9cbc9", stroke: "#8f9290" }
            text { x: "60", y: "67", font_size: "17", font_weight: "bold", font_style: "italic", fill: PRINT_BLUE, "PeakTech®" }
            text { x: "370", y: "67", font_size: "14", font_weight: "bold", text_anchor: "end", fill: PRINT_BLUE, "4390 USB DMM" }
            g { class: "display",
                rect { x: "58", y: "76", width: "314", height: "194", rx: "4", fill: "#b9c2ac", stroke: "#6d7367", stroke_width: "2" }
                if let Some(display) = display {
                    g { transform: "translate(58 76)", Lcd { display } }
                }
            }
            Buttons {}
            Dial { position }
            Jacks {}
        }
    }
}

#[component]
fn Lcd(display: Display) -> Element {
    let d = display;
    // Annunciators of the top row: lit, x, text.
    let top = [
        (d.auto(), 8, "AUTO"),
        (d.rel(), 49, "△"),
        (d.celsius(), 63, "°C"),
        (d.fahrenheit(), 82, "°F"),
        (d.percent(), 101, "%"),
        (d.mega(), 117, "M"),
        (d.kilo(), 130, "k"),
        (d.ohm(), 139, "Ω"),
        (d.hertz(), 152, "Hz"),
        (d.milli(), 174, "m"),
        (d.micro(), 178, "µ"),
        (d.ampere(), 188, "A"),
        (d.volt(), 199, "V"),
        (d.nano(), 210, "n"),
        (d.farad(), 219, "F"),
        (d.min(), 245, "MIN"),
        (d.max(), 274, "MAX"),
    ];
    let bar = d.bar();
    rsx! {
        g { fill: "#1b1f1a", font_size: "13", font_weight: "bold",
            for (_, x, label) in top.into_iter().filter(|(lit, ..)| *lit) {
                text { key: "{label}", x, y: "18", "{label}" }
            }
            if d.ac() {
                text { x: "8", y: "36", "TRMS" }
            }
            // Transmitting implies that this is on.
            text { x: "8", y: "54", "USB" }
            if d.diode() {
                g { transform: "translate(95 31)", DiodeSymbol {} }
            }
            if d.continuity() {
                g { transform: "translate(165 31)", SoundSymbol {} }
            }
            if d.hold() {
                rect { x: "232", y: "24", width: "15", height: "14", rx: "2" }
                text { x: "239.5", y: "35.5", font_size: "12", text_anchor: "middle", fill: "#b9c2ac", "H" }
            }
            if d.battery() {
                path { d: "M282 27 h4 v-3 h5 v3 h6 v-3 h5 v3 h4 v13 h-24 Z", fill: "none", stroke: "#1b1f1a", stroke_width: "2" }
                path { d: "M286 33.5 h6 M297 33.5 h6 M300 30.5 v6", stroke: "#1b1f1a", stroke_width: "1.5" }
            }
            if d.dc() {
                path { d: "M10 70 h24 M10 77 h6 M19 77 h6 M28 77 h6", stroke: "#1b1f1a", stroke_width: "3" }
            }
            if d.negative() {
                rect { x: "10", y: "96", width: "24", height: "7" }
            }
            if d.ac() {
                path { d: "M10 124 q6 -13 12 -3 t12 -3", fill: "none", stroke: "#1b1f1a", stroke_width: "4" }
            }
            for (i, digit) in d.digits().into_iter().enumerate() {
                g { key: "{i}", transform: "translate({48 + i * 65} 52) skewX(-4)",
                    SevenSegments { on: digit.segments(), point: d.point_after(i) }
                }
            }
            if let Some(bar) = bar {
                BarGraph { bar, negative: d.negative() }
            }
        }
    }
}

#[component]
fn BarGraph(bar: u32, negative: bool) -> Element {
    rsx! {
        g { transform: "translate(22 162)",
            if negative {
                rect { x: "-12", y: "5", width: "8", height: "3" }
            }
            for i in 0..=bar {
                rect {
                    key: "{i}",
                    x: "{f64::from(i) * 4.5}",
                    y: if i % 10 == 0 { "0" } else if i % 5 == 0 { "3" } else { "6" },
                    width: "2.5",
                    height: if i % 10 == 0 { "12" } else if i % 5 == 0 { "9" } else { "6" },
                }
            }
            for i in 0..=6 {
                text { key: "{i}", x: "{i * 45 + 1}", y: "23", font_size: "9", text_anchor: "middle", "{i * 10}" }
            }
        }
    }
}

/// The meter cannot be controlled remotely, so these are only drawn.
#[component]
fn Buttons() -> Element {
    // Four wedges around (118, 375), then Range and Select.
    let wedges = [
        (
            118,
            340,
            "M80 331 Q118 303 156 331 L124 361 Q118 366 112 361 Z",
            "Hz",
            "Duty",
        ),
        (
            83,
            375,
            "M74 337 Q46 375 74 413 L104 381 Q109 375 104 369 Z",
            "Hold",
            "Light",
        ),
        (
            153,
            375,
            "M162 337 Q190 375 162 413 L132 381 Q127 375 132 369 Z",
            "Rel",
            "USB",
        ),
        (
            118,
            412,
            "M80 419 Q118 447 156 419 L124 389 Q118 384 112 389 Z",
            "Max",
            "Min",
        ),
    ];
    rsx! {
        g { fill: "white", font_size: "12", text_anchor: "middle",
            for (x, y, shape, upper, lower) in wedges {
                g { key: "{upper}",
                    path { d: shape, fill: BLUE, stroke: "#22418c", stroke_width: "2", stroke_linejoin: "round" }
                    text { x, y: "{y - 3}", "{upper}" }
                    line { x1: "{x - 11}", x2: "{x + 11}", y1: "{y}", y2: "{y}", stroke: "white" }
                    text { x, y: "{y + 12}", "{lower}" }
                }
            }
            g { transform: "translate(262 346) rotate(38)",
                ellipse { rx: "31", ry: "21", fill: BLUE, stroke: "#22418c", stroke_width: "2" }
                text { y: "4", "Range" }
            }
            g { transform: "translate(346 346) rotate(38)",
                ellipse { rx: "31", ry: "21", fill: "#e8862a", stroke: "#b8621a", stroke_width: "2" }
                text { y: "4", "Select" }
            }
        }
    }
}

const DIAL: (f64, f64) = (262.0, 578.0);

/// Clockwise from 12 o'clock, in degrees. Twelve stops, counted anticlockwise
/// from the upper OFF to the lower OFF.
fn stop_angle(stop: u8) -> f64 {
    21.0 - 16.2 * f64::from(stop)
}

fn on_circle(angle: f64, radius: f64) -> (f64, f64) {
    let a = angle.to_radians();
    (DIAL.0 + radius * a.sin(), DIAL.1 - radius * a.cos())
}

fn stop_of(position: Position) -> u8 {
    match position {
        Position::Off => 0,
        Position::VoltsAc => 1,
        Position::VoltsDc => 2,
        Position::Temperature => 3,
        Position::Resistance => 4,
        Position::Capacitance => 5,
        Position::DiodeContinuity => 6,
        Position::HzDuty => 7,
        Position::MicroAmps => 8,
        Position::MilliAmps => 9,
        Position::Amps10 => 10,
    }
}

#[component]
fn Dial(position: Position) -> Element {
    let labels = [
        "OFF", "V~", "V⎓", "TEMP", "Ω", "", "", "Hz/Duty", "µA≂", "mA≂", "10A≂", "OFF",
    ];
    let blue = |stop: usize| !matches!(stop, 0 | 3 | 5 | 7 | 11);
    let (cx, cy) = DIAL;
    rsx! {
        for (stop, label) in labels.into_iter().enumerate() {
            {
                let angle = stop_angle(stop as u8);
                let (x, y) = on_circle(angle, 106.0);
                let (tx, ty) = on_circle(angle, 119.0);
                let color = if blue(stop) { PRINT_BLUE } else { INK };
                let anchor = match stop {
                    0 => "start",
                    1 | 2 | 11 => "middle",
                    _ => "end",
                };
                let ty = if stop == 11 { ty + 12.0 } else { ty + 4.0 };
                rsx! {
                    g { key: "{stop}", fill: color, color,
                        circle { cx: "{x:.1}", cy: "{y:.1}", r: "3.5" }
                        text { x: "{tx:.1}", y: "{ty:.1}", font_size: "14", font_weight: "bold", text_anchor: anchor, "{label}" }
                        if stop == 5 {
                            path { transform: "translate({tx - 18.0:.1} {ty - 4.0:.1})", d: "M0 0 h6 M6 -7 v14 M11 -7 v14 M11 0 h6", stroke: color, stroke_width: "2.5" }
                        }
                        if stop == 6 {
                            g { transform: "translate({tx - 20.0:.1} {ty - 4.0:.1})", DiodeSymbol {} }
                            g { transform: "translate({tx - 42.0:.1} {ty - 4.0:.1})", SoundSymbol {} }
                        }
                    }
                }
            }
        }
        circle { cx, cy, r: "96", fill: "#c4c4be", stroke: "#9b9b95", stroke_width: "2" }
        circle { cx, cy, r: "86", fill: "#e6e6e1" }
        g { transform: "rotate({stop_angle(stop_of(position)):.1} {cx} {cy})",
            rect { x: "{cx - 17.0}", y: "{cy - 92.0}", width: "34", height: "184", rx: "12", fill: "#f4f4f0", stroke: "#8f8f89", stroke_width: "2" }
            circle { cx, cy: "{cy - 78.0}", r: "6", fill: "white", stroke: "#6b6b66", stroke_width: "2" }
        }
        g { fill: INK, font_size: "14", font_weight: "bold",
            text { x: "52", y: "706", "TRUE RMS" }
            text { x: "52", y: "724", "AUTO POWER OFF" }
        }
    }
}

#[component]
fn Jacks() -> Element {
    let jacks = [
        (70, "10A", "#c8202c"),
        (166, "µA/mA", "#c8202c"),
        (264, "COM", "#222222"),
        (360, "VΩHz", "#c8202c"),
    ];
    rsx! {
        g { fill: INK, font_weight: "bold", text_anchor: "middle",
            for (x, label, ring) in jacks {
                g { key: "{label}",
                    text { x, y: "778", font_size: "15", "{label}" }
                    circle { cx: x, cy: "812", r: "25", fill: ring }
                    circle { cx: x, cy: "812", r: "19", fill: "#3a3a3a" }
                    circle { cx: x, cy: "812", r: "9", fill: "#101010" }
                }
            }
            path { d: "M190 772 v-16 h12 M240 772 v-16 h-12", fill: "none", stroke: INK, stroke_width: "1.5" }
            text { x: "215", y: "761", font_size: "14", "T" }
            g { font_size: "10",
                text { x: "118", y: "852", "FUSED 10A MAX." }
                text { x: "215", y: "866", "FUSED 600mA MAX." }
                text { x: "312", y: "852", "CAT III 600V" }
            }
        }
    }
}

/// Drawn around the origin, about 18 wide.
#[component]
fn DiodeSymbol() -> Element {
    rsx! {
        path { d: "M-9 0 h18 M4 -6 v12", stroke: INK, stroke_width: "2" }
        path { d: "M-4 -6 L4 0 L-4 6 Z" }
    }
}

/// Drawn around the origin, about 16 wide.
#[component]
fn SoundSymbol() -> Element {
    rsx! {
        circle { cx: "-6", cy: "0", r: "2" }
        path { d: "M-2 -3 q3 3 0 6 M2 -5 q5 5 0 10 M6 -7 q7 7 0 14", fill: "none", stroke: INK, stroke_width: "2" }
    }
}
