// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Renders the front without a window.
//!
//! Set `FRONT_SVG_DIR` to keep the pictures and look at them.

use dioxus::prelude::*;
use peaktech_4390::{
    Front, FrontProps,
    protocol::{Display, Parser, Position},
};

fn render(name: &str, display: Option<Display>, position: Position) -> String {
    let mut dom = VirtualDom::new_with_props(
        Front,
        FrontProps {
            display,
            position,
            collapsed: false,
        },
    );
    dom.rebuild_in_place();
    let svg = dioxus::ssr::render(&dom);
    if let Ok(dir) = std::env::var("FRONT_SVG_DIR") {
        let svg = svg.replacen("<svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"", 1);
        std::fs::write(format!("{dir}/{name}.svg"), svg).unwrap();
    }
    svg
}

fn display(symbols: [u8; 8]) -> Display {
    let mut parser = Parser::default();
    parser.push(&[0xA5, 0xA5]);
    parser.push(&symbols)[0]
}

#[test]
fn shows_reading_and_switch_position() {
    // -439.0 mV DC, AUTO, HOLD
    let d = display([0xA6, 0x17, 0x3F, 0xFF, 0x1D, 0x80, 0x04, 0x00]);
    let svg = render("reading", Some(d), d.position().unwrap());
    for symbol in [">AUTO<", ">USB<", ">m<", ">V<", ">H<"] {
        assert!(svg.contains(symbol), "{symbol} missing");
    }
    for symbol in [">TRMS<", ">MAX<"] {
        assert!(!svg.contains(symbol), "{symbol} unexpected");
    }
    assert!(svg.contains("rotate(-11.4 262 578)"));
}

#[test]
fn shows_every_symbol() {
    let d = display([0xFF; 8]);
    let svg = render("all", Some(d), Position::Amps10);
    for symbol in [">TRMS<", ">MIN<", ">MAX<", ">°C<", ">Hz<"] {
        assert!(svg.contains(symbol), "{symbol} missing");
    }
}

#[test]
fn blank_without_data() {
    let svg = render("off", None, Position::Off);
    assert!(!svg.contains("translate(58 76)"), "LCD is not blank");
    assert!(svg.contains("rotate(21.0 262 578)"));
}
