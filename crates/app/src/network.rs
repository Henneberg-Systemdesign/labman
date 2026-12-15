// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Entering the addresses of instruments on the network.

use dioxus::prelude::*;

use crate::{Lab, settings::Settings};

/// Entry fields for all kinds of instruments that use the network.
#[component]
pub fn NetworkInstruments() -> Element {
    let lab = use_context::<Lab>();
    let settings = use_context::<Signal<Settings>>();
    let drivers = lab.network_drivers();
    let error = settings.read().error.clone();
    rsx! {
        if !drivers.is_empty() {
            h2 { "Network instruments" }
            if let Some(error) = error {
                div { class: "detail error", "{error}" }
            }
            ul {
                for (id, name, port) in drivers {
                    AddressList { key: "{id}", id, name, port }
                }
            }
        }
    }
}

#[component]
fn AddressList(id: &'static str, name: &'static str, port: u16) -> Element {
    let lab = use_context::<Lab>();
    let mut settings = use_context::<Signal<Settings>>();
    let mut entered = use_signal(String::new);
    let mut added = use_signal(|| 0_u32);
    let mut problem = use_signal(|| None::<&'static str>);
    let activate = use_callback(move |()| {
        let drivers: Vec<_> = lab.network_drivers().iter().map(|d| (d.0, d.2)).collect();
        settings.peek().activate(&drivers);
    });
    let addresses = settings.read().addresses(id).to_vec();
    rsx! {
        li {
            div { class: "name", "{name}" }
            for address in addresses {
                div { key: "{address}", class: "address",
                    span { "{address}" }
                    button {
                        title: "Disconnect and forget this address",
                        onclick: move |_| {
                            settings.write().remove_address(id, &address);
                            activate(());
                        },
                        "Remove"
                    }
                }
            }
            form {
                class: "address",
                onsubmit: move |e| {
                    e.prevent_default();
                    let result = settings.write().add_address(id, port, &entered.peek());
                    problem.set(result.err());
                    if result.is_ok() {
                        entered.set(String::new());
                        added += 1;
                        activate(());
                    }
                },
                // Setting the value while the user types would lose characters,
                // so the field is replaced to clear it.
                for number in [added()] {
                    input {
                        key: "{number}",
                        r#type: "text",
                        placeholder: "IP address",
                        aria_label: "IP address or host name of {name}",
                        title: "IP address or host name. Port {port} unless given after a colon.",
                        spellcheck: "false",
                        oninput: move |e| {
                            entered.set(e.value());
                            problem.set(None);
                        },
                    }
                }
                button { r#type: "submit", "Add" }
            }
            if let Some(problem) = problem() {
                div { class: "detail error", "{problem}" }
            }
        }
    }
}
