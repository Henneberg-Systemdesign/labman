// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Renders the front without a window.
//!
//! Set `FRONT_SVG_DIR` to keep the pictures and look at them.

use dioxus::prelude::*;
use korad_ka3005p::{
    Edit, Front, State,
    protocol::{Quantity, Status},
};

const STATE: State = State {
    voltage: Some(1250),
    current: Some(2000),
    measured_voltage: 1249,
    measured_current: 347,
    status: Status(0x10),
    ocp: None,
    ovp: None,
    memory: None,
};

const IDLE: Edit = Edit {
    quantity: Quantity::Voltage,
    digit: 1,
    active: false,
};

#[component]
fn Test(state: State, edit: Edit) -> Element {
    rsx! {
        Front { state, edit, locked: false, turned: 0, oncontrol: |_| {} }
    }
}

fn render(name: &str, state: State, edit: Edit) -> String {
    let mut dom = VirtualDom::new_with_props(Test, TestProps { state, edit });
    dom.rebuild_in_place();
    let svg = dioxus::ssr::render(&dom);
    if let Ok(dir) = std::env::var("FRONT_SVG_DIR") {
        std::fs::write(format!("{dir}/korad-{name}.svg"), &svg).unwrap();
    }
    svg
}

fn lit(svg: &str) -> Vec<&str> {
    svg.split("class=\"led on\"")
        .skip(1)
        .map(|led| {
            let text = &led[led.find("<text").unwrap()..];
            &text[text.find('>').unwrap() + 1..text.find("</").unwrap()]
        })
        .collect()
}

#[test]
fn leds_follow_state() {
    assert!(lit(&render("off", STATE, IDLE)).is_empty());

    let on = State {
        status: Status(0x51),
        ocp: Some(true),
        memory: Some(2),
        ..STATE
    };
    assert_eq!(lit(&render("on", on, IDLE)), ["OCP", "C.V", "OUT", "M2"]);

    let limited = State {
        status: Status(0x50),
        ..STATE
    };
    assert_eq!(lit(&render("cc", limited, IDLE)), ["C.C", "OUT"]);
}

#[test]
fn shows_setting_while_editing() {
    let on = State {
        status: Status(0x51),
        ..STATE
    };
    let editing = Edit {
        active: true,
        ..IDLE
    };
    let idle = render("measured", on, IDLE);
    let edit = render("editing", on, editing);
    assert!(!idle.contains("\"selected\""));
    assert!(edit.contains("\"selected\""));
    assert_ne!(idle, edit);
}
