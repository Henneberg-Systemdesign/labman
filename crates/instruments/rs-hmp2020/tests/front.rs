// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Renders the front without a window.
//!
//! Set `FRONT_SVG_DIR` to keep the pictures and look at them.

use dioxus::prelude::*;
use rs_hmp2020::{
    Channel, Edit, Front, Mode, State,
    protocol::{Condition, Quantity},
};

/// As read from a HMP2020.
fn state() -> State {
    let first = Channel {
        voltage: 28_000,
        current: 30_000,
        ..Channel::default()
    };
    let second = Channel {
        current: 28_670,
        selected: true,
        ..first
    };
    State {
        channels: [first, second],
        output: false,
    }
}

#[component]
fn Test(state: State, edit: Edit) -> Element {
    rsx! {
        Front { state, edit, turned: 0, oncontrol: |_| {} }
    }
}

fn render(name: &str, state: State, edit: Edit) -> String {
    let mut dom = VirtualDom::new_with_props(Test, TestProps { state, edit });
    dom.rebuild_in_place();
    let svg = dioxus::ssr::render(&dom);
    if let Ok(dir) = std::env::var("FRONT_SVG_DIR") {
        std::fs::write(format!("{dir}/hmp2020-{name}.html"), &svg).unwrap();
    }
    svg
}

fn display(svg: &str) -> Vec<&str> {
    svg.split("aria-label=\"")
        .skip(1)
        .map(|label| &label[..label.find('"').unwrap()])
        .collect()
}

#[test]
fn off_shows_settings() {
    assert_eq!(
        display(&render("off", state(), Edit::default())),
        [
            "28.000 V", "3.000 A", "84.0 W", "28.000 V", "2.867 A", "80.3 W"
        ]
    );
}

#[test]
fn on_shows_measured_values_of_selected_channels() {
    let mut on = state();
    on.output = true;
    on.channels[1].measured_voltage = 27_998;
    on.channels[1].measured_current = 5_120;
    on.channels[1].condition = Condition(2);
    assert_eq!(
        display(&render("on", on, Edit::default())),
        [
            "28.000 V", "3.000 A", "84.0 W", "27.998 V", "512.0 mA", "14.3 W"
        ]
    );
}

#[test]
fn adjusting_shows_setting_with_blinking_digit() {
    let mut on = state();
    on.output = true;
    on.channels[1].voltage = 5_000;
    let edit = Edit {
        mode: Mode::Adjust(Quantity::Voltage),
        channel: 1,
        digit: 2,
    };
    let svg = render("adjust", on, edit);
    assert_eq!(display(&svg)[3], "05.000 V");
    assert_eq!(svg.matches("class=\"blink\"").count(), 1);
}

#[test]
fn fuse_and_tripped_protections() {
    let mut tripped = state();
    tripped.output = true;
    tripped.channels[0].fuse = true;
    tripped.channels[1].condition = Condition(1 << 9);
    let svg = render("tripped", tripped, Edit::default());
    let shown = display(&svg);
    assert_eq!((shown[3], shown[7]), ("FUSE", "OVP"));
    assert_eq!(svg.matches("class=\"blink\"").count(), 1);
}
