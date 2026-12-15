// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Renders the front without a window.
//!
//! Set `FRONT_SVG_DIR` to keep the pictures and look at them.

use dioxus::prelude::*;
use voltcraft_vc650bt::{
    Front,
    protocol::{Position, Reading},
};

#[component]
fn Test(reading: Option<Reading>, position: Option<Position>) -> Element {
    rsx! {
        Front { reading, position, oncommand: |_| {} }
    }
}

fn render(name: &str, reading: Option<Reading>) -> String {
    let position = reading.map(|r| r.function().position());
    let mut dom = VirtualDom::new_with_props(Test, TestProps { reading, position });
    dom.rebuild_in_place();
    let svg = dioxus::ssr::render(&dom);
    if let Ok(dir) = std::env::var("FRONT_SVG_DIR") {
        std::fs::write(format!("{dir}/vc650bt-{name}.html"), &svg).unwrap();
    }
    svg
}

/// Function, range, the four displays as one text, status.
fn reading(function: u8, range: u8, displays: &str, status: [u8; 7]) -> Reading {
    let mut data = vec![function, range];
    data.extend(displays.bytes());
    data.extend(status);
    Reading::new(&data).unwrap()
}

/// The keys have some of the same texts.
fn lcd(svg: &str) -> &str {
    let start = svg.find("translate(235 407)").unwrap();
    &svg[start..svg.find("class=\"key\"").unwrap()]
}

fn check(svg: &str, shown: &[&str], hidden: &[&str]) {
    for symbol in shown {
        assert!(svg.contains(&format!(">{symbol}<")), "{symbol} missing");
    }
    for symbol in hidden {
        assert!(!svg.contains(&format!(">{symbol}<")), "{symbol} unexpected");
    }
}

#[test]
fn shows_reading_and_switch_position() {
    let r = reading(
        0x00,
        b'0',
        "-1.2345          0012-12",
        [0x34, 0x30, 0x30, 0x35, 0x30, 0x31, 0x08],
    );
    let svg = render("volts", Some(r));
    check(
        lcd(&svg),
        &["DC", "AUTO", "V", "MEM"],
        &["AC", "TrueRMS", "MANUAL", "MAX", "COMP"],
    );
    assert_eq!(svg.matches("class=\"minus\"").count(), 1);
    assert_eq!(svg.matches("class=\"bar\"").count(), 13);
    assert!(svg.contains("rotate(-67.5 1538 634)"));
}

#[test]
fn shows_overload() {
    let r = reading(
        0x06,
        b'5',
        "   OL            0000 40",
        [0x30, 0x30, 0x34, 0x31, 0x30, 0x31, 0x08],
    );
    let svg = render("overload", Some(r));
    check(lcd(&svg), &["MΩ", "AUTO", "OL"], &["DC", "AC"]);
    assert!(svg.contains("rotate(-22.5 1538 634)"));
}

#[test]
fn shows_every_symbol() {
    let r = reading(
        0x01,
        b'3',
        "-8888.8-8888.8   8888-40",
        [0x3F, 0x3F, 0x3F, 0x3F, 0x3F, 0x3F, 0x3F],
    );
    let svg = render("all", Some(r));
    check(
        lcd(&svg),
        &[
            "AC+DC", "TrueRMS", "MANUAL", "1000", "MAX", "MIN", "AVG", "COMP", "PASS", "SETUP",
            "CLR", "WARNING!",
        ],
        &["AUTO", "NG"],
    );
}

#[test]
fn blank_without_data() {
    let svg = render("off", None);
    check(&svg, &["RANGE", "SHIFT"], &["AUTO", "DC"]);
    assert!(!svg.contains("class=\"pointer\""));
}
