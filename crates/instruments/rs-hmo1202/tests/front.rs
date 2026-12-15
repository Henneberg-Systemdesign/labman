// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Renders the front without a window.
//!
//! Set `FRONT_SVG_DIR` to keep the pictures and look at them.

mod fake;

use std::{any::Any, thread::sleep, time::Duration};

use dioxus::prelude::*;
use labman_core::{Address, Candidate, Driver};
use rs_hmo1202::{Front, Menu, RsHmo1202Driver, Scope, Screen, Ui, protocol::State};

fn read() -> (State, Screen) {
    let (address, _fake) = fake::start();
    let candidate = Candidate {
        address: Address::Tcp(address.to_string()),
        usb: None,
        driver: None,
    };
    let instrument = RsHmo1202Driver.probe(&candidate).unwrap().unwrap();
    let any: &dyn Any = &*instrument;
    let scope: &Scope = any.downcast_ref().unwrap();
    while !scope.screen().borrow().short_menu {
        sleep(Duration::from_millis(5));
    }
    (
        scope.state().borrow().clone(),
        scope.screen().borrow().clone(),
    )
}

#[component]
fn Test(state: State, screen: Screen, ui: Ui) -> Element {
    rsx! {
        Front { state, screen, ui, oncontrol: |_| {} }
    }
}

fn render(name: &str, state: State, screen: Screen, ui: Ui) -> String {
    let mut dom = VirtualDom::new_with_props(Test, TestProps { state, screen, ui });
    dom.rebuild_in_place();
    let svg = dioxus::ssr::render(&dom);
    if let Ok(dir) = std::env::var("FRONT_SVG_DIR") {
        std::fs::write(format!("{dir}/hmo1202-{name}.html"), &svg).unwrap();
    }
    svg
}

#[test]
fn shows_the_screen() {
    let (state, screen) = read();
    let svg = render("screen", state, screen, Ui::default());
    assert!(svg.contains("data:image/bmp;base64,Qk"));
    assert!(!svg.contains("TRIG. SOURCE"));
}

#[test]
fn menus_mark_the_current_setting() {
    let (mut state, screen) = read();
    state.set("TRIG:A:SOUR", "EXT");
    state.set("CURS:STAT", "1");
    let ui = Ui {
        menu: Some(Menu::Source),
        second_cursor: true,
        ..Ui::default()
    };
    let svg = render("menu", state, screen, ui);
    assert!(svg.contains("TRIG. SOURCE"));
    let selected = svg.split("#8fd0ff").nth(1).unwrap();
    assert!(selected.contains(">EXTERN<"), "{}", &selected[..80]);
}
