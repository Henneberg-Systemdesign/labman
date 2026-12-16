// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Shows the documentation of scripts.

use dioxus::prelude::*;
use pulldown_cmark::{Options, Parser, html};

use crate::scripts::Scripts;

/// Part of the application, so that it always describes this version.
const SCRIPTS: &str = include_str!("../../../SCRIPTS.md");

fn to_html(markdown: &str) -> String {
    let mut text = String::new();
    html::push_html(&mut text, Parser::new_ext(markdown, Options::ENABLE_TABLES));
    text
}

/// Covers the instruments, so that the script stays visible.
#[component]
pub fn ScriptHelp() -> Element {
    let mut help = use_context::<Scripts>().help;
    let text = use_hook(|| to_html(SCRIPTS));
    rsx! {
        section {
            class: "help",
            aria_label: "Help for scripts",
            tabindex: "-1",
            // For Escape and the keys that scroll.
            onmounted: move |e| async move {
                let _ = e.set_focus(true).await;
            },
            onkeydown: move |e| {
                if e.key() == Key::Escape {
                    help.set(false);
                }
            },
            button { onclick: move |_| help.set(false), "Close" }
            article { dangerous_inner_html: "{text}" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documentation_is_rendered() {
        let text = to_html(SCRIPTS);
        assert!(text.starts_with("<h1>Scripts</h1>"));
        assert_eq!(text.matches("<table>").count(), 4);
        // Vertical bars are escaped in tables.
        assert!(text.contains("<td><code>on_stop(|| i.set("), "{text}");
    }
}
