// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

mod arrange;

use std::sync::Arc;

use arrange::{Order, Sizes};
use dioxus::{
    desktop::{Config, LogicalSize, WindowBuilder},
    prelude::*,
};
use labman_core::{
    Candidate, DeviceEntry, DeviceState, DiscoverySource, FixedSerialPorts, Manager, UsbHidDevices,
    UsbSerialPorts,
};
use labman_ui::{InstrumentRef, Module};
use tracing_subscriber::EnvFilter;

/// All instrument modules. New ones only need to be added here.
fn modules() -> Vec<Arc<dyn Module>> {
    vec![
        Arc::new(peaktech_4390::PeakTech4390),
        Arc::new(korad_ka3005p::KoradKa3005p),
        Arc::new(voltcraft_vc650bt::VoltcraftVc650bt),
    ]
}

/// Comma separated serial ports to use instead of searching USB. Real
/// instruments are left alone then, which makes this safe for simulators.
const SERIAL_PORTS: &str = "LABMAN_SERIAL_PORTS";

#[derive(Clone)]
struct Lab {
    modules: Arc<[Arc<dyn Module>]>,
    manager: Manager,
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,labman=info,labman_core=info".into()),
        )
        .init();

    let sources: Vec<Box<dyn DiscoverySource>> = match std::env::var(SERIAL_PORTS) {
        Ok(ports) => {
            let ports = ports.split(',').map(|p| p.trim().to_owned()).collect();
            vec![Box::new(FixedSerialPorts(ports))]
        }
        Err(_) => vec![
            Box::<UsbSerialPorts>::default(),
            Box::<UsbHidDevices>::default(),
        ],
    };
    let modules: Arc<[_]> = modules().into();
    let manager = Manager::start(modules.iter().map(|m| m.driver()).collect(), sources);

    let window = WindowBuilder::new()
        .with_title("Lab Manager")
        .with_inner_size(LogicalSize::new(1200.0, 900.0));
    LaunchBuilder::desktop()
        .with_cfg(Config::new().with_window(window).with_menu(None))
        .with_context(Lab { modules, manager })
        .launch(App);
}

#[component]
fn App() -> Element {
    let lab = use_context::<Lab>();
    let mut devices = use_signal(Vec::<DeviceEntry>::new);
    let mut order = use_signal(Order::default);
    let sizes = use_signal(Sizes::new);
    let manager = lab.manager.clone();
    use_future(move || {
        let mut updates = manager.devices();
        async move {
            loop {
                let current = updates.borrow_and_update().clone();
                order.write().add(current.iter().map(|d| &d.candidate));
                devices.set(current);
                if updates.changed().await.is_err() {
                    break;
                }
            }
        }
    });
    use_future(move || arrange::arrange(devices, order, sizes));

    let devices = devices.read();
    let mut ready: Vec<_> = devices
        .iter()
        .filter_map(|entry| match &entry.state {
            DeviceState::Ready(instrument) => {
                let module = lab
                    .modules
                    .iter()
                    .find(|m| m.driver().id() == instrument.driver_id())?;
                let size = sizes.read().get(&entry.candidate).copied();
                let scale = size.unwrap_or_default().scale();
                Some((
                    entry,
                    scale,
                    module.clone(),
                    InstrumentRef(instrument.clone()),
                ))
            }
            _ => None,
        })
        .collect();
    let order = order.read();
    ready.sort_by_key(|(entry, ..)| order.position(&entry.candidate));

    rsx! {
        style { {include_str!("style.css")} }
        div { class: "app",
            nav { class: "devices",
                h1 { "Lab Manager" }
                ul {
                    for entry in devices.iter() {
                        DeviceItem { key: "{entry.id}", entry: entry.clone() }
                    }
                }
            }
            main { class: "bench",
                if ready.is_empty() {
                    p { class: "empty", "Connect an instrument to get started." }
                }
                for (entry, scale, module, instrument) in ready {
                    section {
                        key: "{entry.id}",
                        class: "instrument",
                        "data-id": "{entry.id}",
                        style: "--scale: {scale}",
                        {module.panel(instrument)}
                    }
                }
            }
        }
    }
}

#[component]
fn DeviceItem(entry: DeviceEntry) -> Element {
    let lab = use_context::<Lab>();
    let product = entry
        .candidate
        .usb
        .as_ref()
        .and_then(|usb| usb.product.clone());
    let unknown = product.unwrap_or_else(|| "Unknown device".into());
    let (name, status, error) = match &entry.state {
        DeviceState::Probing => (unknown, "Identifying…", None),
        DeviceState::Unidentified { error } => (unknown, "Not recognised, retrying", error.clone()),
        DeviceState::NoAccess { .. } => (unknown, "No permission", None),
        DeviceState::Ignored => (unknown, "Ignored", None),
        DeviceState::Ready(instrument) => {
            let driver = lab
                .modules
                .iter()
                .map(|m| m.driver())
                .find(|d| d.id() == instrument.driver_id());
            (
                driver.map_or(unknown, |d| d.name().into()),
                "Connected",
                None,
            )
        }
    };
    let set_ignored =
        move |candidate: Candidate, ignored| move |_| lab.manager.set_ignored(&candidate, ignored);
    rsx! {
        li {
            div { class: "name", "{name}" }
            div { class: "detail", "{entry.candidate.address}" }
            div { class: "detail", "{status}" }
            if let Some(error) = error {
                div { class: "detail error", "{error}" }
            }
            if let DeviceState::NoAccess { path } = &entry.state {
                GrantAccess { path: path.clone() }
            }
            match entry.state {
                DeviceState::Unidentified { .. } | DeviceState::NoAccess { .. } => rsx! {
                    button { onclick: set_ignored(entry.candidate.clone(), true), "Ignore" }
                },
                DeviceState::Ignored => rsx! {
                    button { onclick: set_ignored(entry.candidate.clone(), false), "Stop ignoring" }
                },
                _ => rsx! {},
            }
        }
    }
}

/// What the user can do about a missing permission. The application cannot do
/// it itself, and the manager notices when it is done.
#[component]
fn GrantAccess(path: String) -> Element {
    let mut copied = use_signal(|| false);
    let command = format!("sudo setfacl -m u:$USER:rw '{path}'");
    let id: String = path.chars().filter(char::is_ascii_alphanumeric).collect();
    let script = format!(
        "const range = document.createRange();
         range.selectNodeContents(document.getElementById('{id}'));
         const selection = window.getSelection();
         selection.removeAllRanges();
         selection.addRange(range);
         document.execCommand('copy');"
    );
    // The clipboard API of the browser is not available everywhere.
    let copy = move |_| {
        document::eval(&script);
        copied.set(true);
    };
    rsx! {
        div { class: "detail", "Run this in a terminal. Needed again after reconnecting the device." }
        code { id, class: "command", "{command}" }
        button { onclick: copy, if copied() { "Copied" } else { "Copy command" } }
    }
}
