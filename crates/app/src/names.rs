// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Giving names to instruments, which tells those of the same kind apart.

use dioxus::prelude::*;
use labman_core::{DeviceEntry, InstrumentId, Mark};

use crate::{Lab, settings::Settings};

/// Button to change the name of a connected instrument.
#[component]
pub fn Rename(id: InstrumentId) -> Element {
    let lab = use_context::<Lab>();
    let mut settings = use_context::<Signal<Settings>>();
    let mut editing = use_signal(|| false);
    let mut entered = use_signal(String::new);
    let mut problem = use_signal(|| None::<String>);
    let name = settings.read().name_of(&id).unwrap_or_default().to_owned();
    if !editing() {
        let label = if name.is_empty() {
            "Name…"
        } else {
            "Rename…"
        };
        return rsx! {
            button {
                onclick: move |_| {
                    entered.set(name.clone());
                    problem.set(None);
                    editing.set(true);
                },
                {label}
            }
        };
    }
    let hint = match &id.mark {
        Mark::Serial(_) => "The name belongs to this instrument.",
        Mark::UsbPort(_) => {
            "The name belongs to the USB port. Plug the instrument into the same port again to keep it."
        }
        Mark::Address(_) => "The name belongs to the address.",
    };
    rsx! {
        form {
            class: "rename",
            onsubmit: move |e| {
                e.prevent_default();
                let drivers: Vec<_> = lab.modules.iter().map(|m| m.driver().id()).collect();
                let result = settings.write().set_name(&id, &entered.peek(), &drivers);
                editing.set(result.is_err());
                problem.set(result.err());
            },
            input {
                r#type: "text",
                initial_value: "{name}",
                placeholder: "Name",
                aria_label: "Name of the instrument",
                spellcheck: "false",
                onmounted: move |e| async move {
                    let _ = e.set_focus(true).await;
                },
                oninput: move |e| {
                    entered.set(e.value());
                    problem.set(None);
                },
            }
            button { r#type: "submit", "Save" }
            button { r#type: "button", onclick: move |_| editing.set(false), "Cancel" }
        }
        if let Some(problem) = problem() {
            div { class: "detail error", "{problem}" }
        }
        div { class: "detail", {hint} }
    }
}

/// Names of instruments that are not connected, so that they can be given to
/// another one.
#[component]
pub fn AbsentNames(devices: Vec<DeviceEntry>) -> Element {
    let mut settings = use_context::<Signal<Settings>>();
    let present: Vec<_> = devices.iter().filter_map(InstrumentId::of).collect();
    let mut absent = settings.read().names().to_vec();
    absent.retain(|named| !present.contains(&named.id));
    rsx! {
        if !absent.is_empty() {
            h2 { "Not connected" }
            ul {
                for named in absent {
                    li { key: "{named.name}",
                        div { class: "name", "{named.name}" }
                        div { class: "detail", "{named.id}" }
                        button {
                            onclick: move |_| {
                                let _ = settings.write().set_name(&named.id, "", &[]);
                            },
                            "Forget name"
                        }
                    }
                }
            }
        }
    }
}
