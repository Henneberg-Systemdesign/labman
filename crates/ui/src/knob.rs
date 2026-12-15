// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

use dioxus::prelude::*;

/// Vertical mouse movement that counts as one click of the knob, in pixels.
const DRAG_STEP: f64 = 12.0;
/// Likewise for scrolling. One notch of a mouse wheel is more than this.
const SCROLL_STEP: f64 = 30.0;

/// Turns a knob by scrolling, or by dragging it up and down. Forward the mouse
/// events to the methods of the same name.
#[derive(Clone, Copy)]
pub struct Knob {
    drag: Signal<Option<f64>>,
    scrolled: Signal<f64>,
    onturn: EventHandler<i32>,
}

/// `onturn` receives the number of clicks, positive for clockwise.
pub fn use_knob(onturn: EventHandler<i32>) -> Knob {
    Knob {
        drag: use_signal(|| None),
        scrolled: use_signal(|| 0.0),
        onturn,
    }
}

impl Knob {
    /// On the knob itself.
    pub fn mousedown(mut self, e: MouseEvent) {
        e.prevent_default();
        self.drag.set(Some(e.client_coordinates().y));
    }

    /// On the knob itself.
    pub fn wheel(mut self, e: WheelEvent) {
        e.prevent_default();
        let total = (self.scrolled)() + e.delta().strip_units().y;
        if total.abs() < SCROLL_STEP {
            self.scrolled.set(total);
        } else {
            self.scrolled.set(0.0);
            // Scrolling up increases.
            self.onturn.call(if total < 0.0 { 1 } else { -1 });
        }
    }

    /// On the whole front, since the mouse leaves the knob while dragging.
    pub fn mousemove(mut self, e: MouseEvent) {
        if let Some(start) = (self.drag)() {
            let y = e.client_coordinates().y;
            let clicks = ((start - y) / DRAG_STEP).trunc();
            if clicks != 0.0 {
                self.drag.set(Some(start - clicks * DRAG_STEP));
                self.onturn.call(clicks as i32);
            }
        }
    }

    /// On the whole front, for `mouseup` and `mouseleave`.
    pub fn release(mut self) {
        self.drag.set(None);
    }
}
