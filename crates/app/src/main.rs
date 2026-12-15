use std::sync::Arc;

use dioxus::{
    desktop::{Config, LogicalSize, WindowBuilder},
    prelude::*,
};
use labmanager_core::{
    Candidate, DeviceEntry, DeviceState, DiscoverySource, FixedSerialPorts, Manager, UsbSerialPorts,
};
use labmanager_ui::{InstrumentRef, Module};
use tracing_subscriber::EnvFilter;

/// All instrument modules. New ones only need to be added here.
fn modules() -> Vec<Arc<dyn Module>> {
    vec![
        Arc::new(peaktech_4390::PeakTech4390),
        Arc::new(korad_ka3005p::KoradKa3005p),
    ]
}

/// Comma separated serial ports to use instead of searching USB. Real
/// instruments are left alone then, which makes this safe for simulators.
const SERIAL_PORTS: &str = "LABMANAGER_SERIAL_PORTS";

#[derive(Clone)]
struct Lab {
    modules: Arc<[Arc<dyn Module>]>,
    manager: Manager,
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,labmanager=info,labmanager_core=info".into()),
        )
        .init();

    let sources: Vec<Box<dyn DiscoverySource>> = match std::env::var(SERIAL_PORTS) {
        Ok(ports) => {
            let ports = ports.split(',').map(|p| p.trim().to_owned()).collect();
            vec![Box::new(FixedSerialPorts(ports))]
        }
        Err(_) => vec![Box::<UsbSerialPorts>::default()],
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
    let manager = lab.manager.clone();
    use_future(move || {
        let mut updates = manager.devices();
        async move {
            loop {
                let current = updates.borrow_and_update().clone();
                devices.set(current);
                if updates.changed().await.is_err() {
                    break;
                }
            }
        }
    });

    let devices = devices.read();
    let ready: Vec<_> = devices
        .iter()
        .filter_map(|entry| match &entry.state {
            DeviceState::Ready(instrument) => {
                let module = lab
                    .modules
                    .iter()
                    .find(|m| m.driver().id() == instrument.driver_id())?;
                Some((entry.id, module.clone(), InstrumentRef(instrument.clone())))
            }
            _ => None,
        })
        .collect();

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
                for (id, module, instrument) in ready {
                    section { key: "{id}", class: "instrument", {module.panel(instrument)} }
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
            match entry.state {
                DeviceState::Unidentified { .. } => rsx! {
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
