// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Front view of the oscilloscope. Keys, knobs and the touch screen act on the
//! real one.

use std::rc::Rc;

use dioxus::{html::geometry::ClientPoint, prelude::*};
use labman_ui::{InstrumentRef, Views, use_knob};

use crate::{
    device::{Input, Scope},
    layout::{Area, CONTROLS, Control, LIGHTS, SCREEN, SIZE, Shape, key_of_light},
    remote::Touch,
    screen::{Access, Color, HEIGHT, Screen, WIDTH},
};

#[component]
pub(crate) fn Panel(instrument: InstrumentRef, collapsed: bool) -> Element {
    let mut screen = use_signal(Screen::default);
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
    let oninput = move |input| {
        if let Some(scope) = instrument.downcast::<Scope>() {
            scope.send(input);
        }
    };
    let hint = match &screen.read().access {
        Access::Busy(holder) if holder.is_empty() => Some(
            "Another computer uses the remote front panel of the oscilloscope. Close it there \
             to operate the oscilloscope here. Scripts work anyway."
                .to_owned(),
        ),
        Access::Busy(holder) => Some(format!(
            "The remote front panel of the oscilloscope is in use by {holder}. Close it there \
             to operate the oscilloscope here. Scripts work anyway."
        )),
        Access::Unavailable(reason) => Some(format!(
            "The web interface of the oscilloscope cannot be used: {reason}. Scripts work anyway."
        )),
        Access::Connecting | Access::Granted => None,
    };
    rsx! {
        Front { screen: screen(), oninput, collapsed }
        if let Some(hint) = hint {
            p { class: "hint", "{hint}" }
        }
    }
}

const CASE: &str = "#2a2d33";
const PANEL: &str = "#33373e";
const KEY: &str = "#454a53";
const LABEL: &str = "#e6e8ec";
const DARK: &str = "#1d1f23";
const HEADING: &str = "#9ea5b1";
const OFF: [u8; 3] = [0, 0, 0];

const VIEWS: Views = Views {
    front: [0, 0, SIZE[0], SIZE[1]],
    display: [35, 21, 1320, 840],
};

fn knobs() -> impl Iterator<Item = &'static Control> {
    CONTROLS.iter().filter(|c| c.shape == Shape::Knob)
}

const KNOBS: usize = 6;

fn css(color: Color) -> String {
    let [r, g, b] = color;
    format!("rgb({r}, {g}, {b})")
}

/// Whether text on this color has to be dark.
fn bright(color: Color) -> bool {
    let [r, g, b] = color.map(u32::from);
    r * 299 + g * 587 + b * 114 > 128_000
}

fn center(area: Area) -> (i32, i32) {
    (area[0] + area[2] / 2, area[1] + area[3] / 2)
}

/// Where the screen is on the page, to find the pixel below the mouse.
#[derive(Clone, Copy, PartialEq)]
struct Bounds {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

impl Bounds {
    fn pixel(self, point: ClientPoint) -> (u16, u16) {
        let scale = |at: f64, start: f64, size: f64, pixels: usize| {
            let pixel = (at - start) / size * pixels as f64;
            pixel.clamp(0.0, (pixels - 1) as f64) as u16
        };
        (
            scale(point.x, self.left, self.width, WIDTH),
            scale(point.y, self.top, self.height, HEIGHT),
        )
    }
}

#[component]
pub fn Front(
    screen: Screen,
    oninput: EventHandler<Input>,
    #[props(default)] collapsed: bool,
) -> Element {
    let mut turned = use_signal(|| [0_i32; KNOBS]);
    let handles: Vec<_> = knobs()
        .enumerate()
        .map(|(index, control)| {
            let id = control.id;
            use_knob(EventHandler::new(move |clicks| {
                turned.write()[index] += clicks;
                oninput.call(Input::Turn(id, clicks));
            }))
        })
        .collect();
    let mut pressed = use_signal(|| None::<&'static str>);
    let mut release = move || {
        if let Some(id) = pressed.take() {
            oninput.call(Input::Release(id));
        }
    };
    let mut press = move |id| {
        release();
        pressed.set(Some(id));
        oninput.call(Input::Press(id));
    };

    let shine = |id: &str| {
        let index = LIGHTS.iter().position(|(light, _)| *light == id)?;
        let color = *screen.lights.get(index)?;
        (color != OFF).then_some(color)
    };
    // The light of each key.
    let lit = |key: &str| {
        LIGHTS
            .iter()
            .find(|(light, _)| key_of_light(light) == Some(key))
            .and_then(|(light, _)| shine(light))
    };

    let mouse_handles = handles.clone();
    let up_handles = handles.clone();
    let leave_handles = handles.clone();
    rsx! {
        svg {
            class: "rs-rtb2004 landscape",
            view_box: VIEWS.view_box(collapsed),
            style: VIEWS.style(collapsed),
            font_family: "Arial, Helvetica, sans-serif",
            font_weight: "bold",
            onmousemove: move |e| mouse_handles.iter().for_each(|knob| knob.mousemove(e.clone())),
            onmouseup: move |_| {
                up_handles.iter().for_each(|knob| knob.release());
                release();
            },
            onmouseleave: move |_| {
                leave_handles.iter().for_each(|knob| knob.release());
                release();
            },
            style { ".rs-rtb2004 .key {{ cursor: pointer; }} .rs-rtb2004 .key:active {{ filter: brightness(0.8); }} .rs-rtb2004 .knob {{ cursor: ns-resize; }}" }

            rect { x: "2", y: "2", width: "{SIZE[0] - 4}", height: "{SIZE[1] - 4}", rx: "36", fill: CASE, stroke: "#17191c", stroke_width: "4" }
            rect { x: "1420", y: "22", width: "668", height: "856", rx: "14", fill: PANEL }
            g { class: "display",
                rect { x: "35", y: "21", width: "1320", height: "840", rx: "10", fill: "#0b0c0e" }
            }
            TouchScreen { url: screen.url.clone(), oninput }

            g { fill: HEADING, font_size: "17", text_anchor: "middle",
                text { x: "1568", y: "52", "HORIZONTAL" }
                text { x: "1568", y: "382", "VERTICAL" }
                text { x: "1921", y: "52", "TRIGGER" }
                text { x: "1921", y: "336", "GENERAL" }
                text { x: "1921", y: "512", "ANALYSIS" }
            }
            g { fill: HEADING, font_size: "14", text_anchor: "middle",
                for (x, y, label) in [(1640, 162, "POSITION"), (1640, 348, "TIME/DIV"), (1640, 546, "POSITION"), (1640, 784, "VOLTS/DIV"), (1921, 222, "LEVEL"), (1921, 103, "TRIG'D"), (1921, 654, "PUSH TO SELECT")] {
                    text { key: "{x} {y}", x, y, "{label}" }
                }
            }
            text { x: "1448", y: "888", fill: HEADING, font_size: "16", "ROHDE & SCHWARZ   RTB2004" }

            // Lights that are not in a key
            for (id, area) in LIGHTS.iter().filter(|(id, _)| key_of_light(id).is_none()) {
                match *id {
                    "VERTPOS" | "VERTSCALE" => {
                        let (x, y) = center(*area);
                        let color = shine(id).map_or("#454a52".into(), css);
                        rsx! {
                            circle { key: "{id}", cx: x, cy: y, r: "{area[2] / 2 - 6}", fill: "none", stroke: color, stroke_width: "6" }
                        }
                    }
                    // A turning arrow: the universal knob scrolls.
                    "SCROLLBAR" => {
                        let (x, y) = center(*area);
                        let color = shine(id).map_or("#4b5058".into(), css);
                        rsx! {
                            g { key: "{id}", transform: "translate({x} {y})",
                                path { d: "M14 -8 A16 16 0 1 1 0 -16", fill: "none", stroke: "{color}", stroke_width: "5" }
                                path { d: "M8 -16 L-2 -23 L-2 -9 Z", fill: "{color}" }
                            }
                        }
                    }
                    _ => {
                        let (x, y) = center(*area);
                        let color = shine(id).map_or("#4b5058".into(), css);
                        rsx! {
                            rect { key: "{id}", x: "{x - 20}", y: "{y - 9}", width: "40", height: "18", rx: "4", fill: color }
                        }
                    }
                }
            }

            for control in CONTROLS.iter().filter(|c| c.shape == Shape::Key) {
                Key {
                    key: "{control.id}",
                    control: *control,
                    color: lit(control.id),
                    onpress: press,
                }
            }
            for (index, control) in knobs().enumerate() {
                {
                    let (x, y) = center(control.area);
                    let r = control.area[2] / 2;
                    let down = handles[index];
                    let wheel = handles[index];
                    rsx! {
                        g {
                            key: "{control.id}",
                            class: "knob",
                            onmousedown: move |e| down.mousedown(e),
                            onwheel: move |e| wheel.wheel(e),
                            circle { cx: x, cy: y, r, fill: "#5a5f69", stroke: "#22252a", stroke_width: "3" }
                            g { transform: "translate({x} {y}) rotate({turned()[index] * 15 % 360})",
                                path { d: "M0 {4 - r} v{r / 3}", stroke: LABEL, stroke_width: "4" }
                            }
                            title { "Scroll, or drag up and down" }
                        }
                    }
                }
            }
            for control in CONTROLS.iter().filter(|c| c.shape == Shape::Push) {
                {
                    let (x, y) = center(control.area);
                    let id = control.id;
                    rsx! {
                        g {
                            key: "{id}",
                            class: "key",
                            onmousedown: move |e| {
                                e.prevent_default();
                                e.stop_propagation();
                                press(id);
                            },
                            circle { cx: x, cy: y, r: "{control.area[2] / 2}", fill: "#6b717c", stroke: "#22252a", stroke_width: "2" }
                            title { "Push the knob" }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Key(control: Control, color: Option<Color>, onpress: EventHandler<&'static str>) -> Element {
    let [x, y, width, height] = control.area;
    let fill = color.map_or(KEY.into(), css);
    let ink = if color.is_some_and(bright) {
        DARK
    } else {
        LABEL
    };
    let mut lines = control.label.split('/');
    let (first, second) = (lines.next().unwrap_or(""), lines.next());
    let size = if control.label.len() > 7 { 11 } else { 13 };
    let middle = x + width / 2;
    rsx! {
        g {
            class: "key",
            onmousedown: move |e| {
                e.prevent_default();
                onpress.call(control.id);
            },
            rect { x, y, width, height, rx: "7", fill, stroke: "#22252a", stroke_width: "2" }
            g { fill: ink, font_size: size, text_anchor: "middle",
                if let Some(second) = second {
                    text { x: middle, y: "{y + height / 2 - 3}", "{first}" }
                    text { x: middle, y: "{y + height / 2 + 13}", "{second}" }
                } else {
                    text { x: middle, y: "{y + height / 2 + 5}", "{first}" }
                }
            }
        }
    }
}

/// Mouse wheel movement that counts as one step. One notch is more than this.
const SCROLL_STEP: f64 = 30.0;

/// The picture of the screen, which passes clicks on as touches.
#[component]
fn TouchScreen(url: std::sync::Arc<str>, oninput: EventHandler<Input>) -> Element {
    let [left, top, width, height] = SCREEN;
    let mut surface = use_signal(|| None::<Rc<MountedData>>);
    let mut bounds = use_signal(|| None::<Bounds>);
    let mut touching = use_signal(|| false);
    let mut scrolled = use_signal(|| 0.0);
    // Asynchronous, so done before it is needed.
    let measure = move || {
        spawn(async move {
            let Some(surface) = surface() else { return };
            if let Ok(rect) = surface.get_client_rect().await {
                bounds.set(Some(Bounds {
                    left: rect.origin.x,
                    top: rect.origin.y,
                    width: rect.size.width,
                    height: rect.size.height,
                }));
            }
        });
    };
    let touch = move |e: &MouseEvent, touch| {
        if let Some(bounds) = bounds() {
            let (x, y) = bounds.pixel(e.client_coordinates());
            oninput.call(Input::Touch(x, y, touch));
        }
    };
    rsx! {
        if !url.is_empty() {
            image { x: left, y: top, width, height, href: "{url}", preserve_aspect_ratio: "none" }
        }
        rect {
            x: left,
            y: top,
            width,
            height,
            fill: "transparent",
            onmounted: move |e| {
                surface.set(Some(e.data()));
                measure();
            },
            onmouseenter: move |_| measure(),
            onmousedown: move |e| {
                e.prevent_default();
                touching.set(true);
                touch(&e, Touch::Down);
                measure();
            },
            onmousemove: move |e| {
                if touching() {
                    touch(&e, Touch::Move);
                }
            },
            onmouseup: move |e| {
                if touching.replace(false) {
                    touch(&e, Touch::Up);
                }
            },
            onmouseleave: move |e| {
                if touching.replace(false) {
                    touch(&e, Touch::Up);
                }
            },
            onwheel: move |e| {
                e.prevent_default();
                let total = scrolled() + e.delta().strip_units().y;
                if total.abs() < SCROLL_STEP {
                    scrolled.set(total);
                    return;
                }
                scrolled.set(0.0);
                if let Some(bounds) = bounds() {
                    let (x, y) = bounds.pixel(e.client_coordinates());
                    // Scrolling up is positive.
                    oninput.call(Input::Wheel(x, y, if total < 0.0 { 1 } else { -1 }));
                }
            },
        }
    }
}
