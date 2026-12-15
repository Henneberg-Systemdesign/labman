// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

use dioxus::prelude::*;

/// Segments a to g of a digit, minus sign or one of the letters that such
/// displays use in short words. All off for anything else.
pub fn segments_of(c: char) -> [bool; 7] {
    let lit = match c {
        '0' | 'O' => "abcdef",
        '1' => "bc",
        '2' => "abdeg",
        '3' => "abcdg",
        '4' => "bcfg",
        '5' | 'S' | 's' => "acdfg",
        '6' => "acdefg",
        '7' => "abc",
        '8' => "abcdefg",
        '9' => "abcdfg",
        '-' => "g",
        'A' => "abcefg",
        'C' => "adef",
        'E' => "adefg",
        'F' => "aefg",
        'L' => "def",
        'P' => "abefg",
        'U' => "bcdef",
        'b' => "cdefg",
        'c' => "deg",
        'd' => "bcdeg",
        'n' => "ceg",
        'o' => "cdeg",
        'r' => "eg",
        't' => "defg",
        _ => "",
    };
    ['a', 'b', 'c', 'd', 'e', 'f', 'g'].map(|segment| lit.contains(segment))
}

/// SVG shapes of one digit, 52 wide and 96 high, in the current fill color.
/// The decimal point extends to a width of 63.
#[component]
pub fn SevenSegments(on: [bool; 7], point: bool) -> Element {
    const SHAPES: [&str; 7] = [
        "M6 0 H46 L37 10 H15 Z",
        "M48 2 V45 L43 48 L38 43 V12 Z",
        "M48 51 V94 L38 84 V53 L43 48 Z",
        "M6 96 H46 L37 86 H15 Z",
        "M4 51 V94 L14 84 V53 L9 48 Z",
        "M4 2 V45 L9 48 L14 43 V12 Z",
        "M11 48 L16 43 H36 L41 48 L36 53 H16 Z",
    ];
    rsx! {
        for (shape, _) in SHAPES.into_iter().zip(on).filter(|(_, on)| *on) {
            path { key: "{shape}", d: shape }
        }
        if point {
            rect { x: "53", y: "86", width: "10", height: "10" }
        }
    }
}
