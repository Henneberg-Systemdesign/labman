// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! The font of the display, which is 256 by 72 pixels.

use dioxus::prelude::*;

/// Strokes of a character in a box of 10 by 18.
fn strokes(c: char) -> &'static str {
    match c {
        '0' => "M2 0H8L10 2V16L8 18H2L0 16V2Z M0 14L10 4",
        '1' => "M1 4L5 0V18 M1 18H9",
        '2' => "M0 4V2L2 0H8L10 2V6L0 16V18H10",
        '3' => "M0 2L2 0H8L10 2V7L8 9H4 M8 9L10 11V16L8 18H2L0 16",
        '4' => "M8 18V0L0 12H10",
        '5' => "M10 0H0V8H8L10 10V16L8 18H2L0 16",
        '6' => "M10 2L8 0H2L0 2V16L2 18H8L10 16V10L8 8H0",
        '7' => "M0 0H10V4L4 12V18",
        '8' => "M2 9L0 7V2L2 0H8L10 2V7L8 9H2L0 11V16L2 18H8L10 16V11L8 9",
        '9' => "M0 16L2 18H8L10 16V2L8 0H2L0 2V8L2 10H10",
        '.' => "M0 18H2",
        'A' => "M0 18V4L4 0H6L10 4V18 M0 11H10",
        'E' => "M10 0H0V18H10 M0 9H8",
        'F' => "M10 0H0V18 M0 9H8",
        'O' => "M2 0H8L10 2V16L8 18H2L0 16V2Z",
        'P' => "M0 18V0H8L10 2V8L8 10H0",
        'S' => "M10 2L8 0H2L0 2V7L2 9H8L10 11V16L8 18H2L0 16",
        'U' => "M0 0V16L2 18H8L10 16V0",
        'V' => "M0 0V7L5 18L10 7V0",
        'W' => "M0 0V18L5 12L10 18V0",
        'm' => "M0 18V6H3L5 8V18 M5 8L7 6H8L10 8V18",
        _ => "",
    }
}

fn advance(c: char) -> f64 {
    if matches!(c, '.' | ' ') { 5.0 } else { 13.0 }
}

/// Right-aligned text.
#[component]
pub fn Lcd(
    text: String,
    right: f64,
    y: f64,
    #[props(default = 1.0)] scale: f64,
    /// Digit that blinks, counted from the left.
    selected: Option<usize>,
    #[props(default)] blink: bool,
) -> Element {
    let width: f64 = text.chars().map(advance).sum::<f64>() - 3.0;
    let mut x = 0.0;
    let mut digits = 0;
    let characters: Vec<_> = text
        .chars()
        .map(|c| {
            let here = (x, c.is_ascii_digit() && selected == Some(digits));
            x += advance(c);
            digits += usize::from(c.is_ascii_digit());
            (here.0, here.1, strokes(c))
        })
        .collect();
    rsx! {
        g {
            class: if blink { "blink" },
            "aria-label": "{text}",
            transform: "translate({right - width * scale:.2} {y}) scale({scale})",
            for (i, (x, selected, strokes)) in characters.into_iter().enumerate() {
                if !strokes.is_empty() {
                    path { key: "{i}", class: if selected { "blink" }, transform: "translate({x} 0)", d: strokes }
                }
            }
        }
    }
}
