// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

mod arrange;
mod config;
mod help;
mod identify;
mod names;
mod network;
mod run;
mod runner;
mod scripts;
mod settings;

use std::{collections::HashSet, path::PathBuf, process::ExitCode, sync::Arc};

use arrange::{Collapsed, Order, Sizes};
use clap::Parser;
use dioxus::{
    desktop::{Config, LogicalSize, WindowBuilder},
    prelude::*,
};
use identify::Identity;
use labman_core::{
    Address, Candidate, DeviceEntry, DeviceState, DiscoverySource, FixedSerialPorts, InstrumentId,
    Manager, UsbHidDevices, UsbSerialPorts,
};
use labman_ui::{InstrumentRef, Module};
use names::{AbsentNames, Rename};
use network::NetworkInstruments;
use runner::Runner;
use scripts::{CloseQuestion, ScriptPane, ScriptsButton, StartScript, use_scripts};
use settings::Settings;
use tracing_subscriber::EnvFilter;

/// All instrument modules. New ones only need to be added here.
fn modules() -> Vec<Arc<dyn Module>> {
    vec![
        Arc::new(peaktech_4390::PeakTech4390),
        Arc::new(korad_ka3005p::KoradKa3005p),
        Arc::new(voltcraft_vc650bt::VoltcraftVc650bt),
        Arc::new(rs_hmp2020::RsHmp2020),
        Arc::new(rs_hmo1202::RsHmo1202),
        Arc::new(rs_rtb2004::RsRtb2004),
    ]
}

/// Comma separated serial ports to use instead of searching USB. Real
/// instruments are left alone then, which makes this safe for simulators. For
/// that reason, the configuration file is not used either.
const SERIAL_PORTS: &str = "LABMAN_SERIAL_PORTS";
/// The same for network addresses, as in `rs-hmp2020=127.0.0.1:1234`. Each of
/// these variables switches off everything that is not named by one of them.
const NETWORK: &str = "LABMAN_NETWORK";

/// Control lab instruments.
#[derive(Parser)]
#[command(version)]
struct Arguments {
    /// Open this script
    #[arg(long, value_name = "FILE")]
    script: Option<PathBuf>,

    /// Run the script in the terminal instead of opening the application, and
    /// write its records to the standard output as CSV
    #[arg(long, requires = "script")]
    run: bool,
}

/// Where to look for instruments.
struct Connections {
    /// `None` to search USB.
    serial_ports: Option<Vec<String>>,
    settings: Settings,
}

impl Connections {
    fn from_environment() -> Self {
        let list = |name| {
            let text = std::env::var(name).ok()?;
            let items = text.split(',').map(|item| item.trim().to_owned());
            Some(items.filter(|item| !item.is_empty()).collect::<Vec<_>>())
        };
        let (serial_ports, addresses) = (list(SERIAL_PORTS), list(NETWORK));
        if serial_ports.is_none() && addresses.is_none() {
            return Self {
                serial_ports: None,
                settings: Settings::load(),
            };
        }
        Self {
            serial_ports: Some(serial_ports.unwrap_or_default()),
            settings: Settings::temporary(&addresses.unwrap_or_default()),
        }
    }

    fn sources(&self) -> Vec<Box<dyn DiscoverySource>> {
        let mut sources: Vec<Box<dyn DiscoverySource>> = match &self.serial_ports {
            Some(ports) => vec![Box::new(FixedSerialPorts(ports.clone()))],
            None => vec![
                Box::<UsbSerialPorts>::default(),
                Box::<UsbHidDevices>::default(),
            ],
        };
        sources.push(Box::new(self.settings.source()));
        sources
    }
}

#[derive(Clone)]
struct Lab {
    modules: Arc<[Arc<dyn Module>]>,
    manager: Manager,
}

impl Lab {
    /// Id, name and default port of all drivers that use the network.
    fn network_drivers(&self) -> Vec<(&'static str, &'static str, u16)> {
        let drivers = self.modules.iter().map(|m| m.driver());
        drivers
            .filter_map(|d| Some((d.id(), d.name(), d.network_port()?)))
            .collect()
    }
}

fn main() -> ExitCode {
    let arguments = Arguments::parse();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,labman=info,labman_core=info".into()),
        )
        .with_writer(std::io::stderr)
        .init();

    let modules: Arc<[_]> = modules().into();
    let drivers: Vec<_> = modules.iter().map(|m| m.driver()).collect();
    let connections = Connections::from_environment();
    let ports: Vec<_> = drivers
        .iter()
        .filter_map(|d| Some((d.id(), d.network_port()?)))
        .collect();
    connections.settings.activate(&ports);
    if arguments.run
        && let Some(path) = &arguments.script
    {
        return run::run(path, drivers, connections);
    }
    let manager = Manager::start(drivers, connections.sources());
    let ids = modules.iter().map(|m| m.driver().id());
    let collapsed = Collapsed::default();
    let runner = Runner::new(manager.clone(), ids, collapsed.clone());
    scripts::stop_on_signals(runner.clone());
    let lab = Lab { modules, manager };

    let window = WindowBuilder::new()
        .with_title("Lab Manager")
        .with_inner_size(LogicalSize::new(1200.0, 900.0));
    LaunchBuilder::desktop()
        .with_cfg(Config::new().with_window(window).with_menu(None))
        .with_context(lab)
        .with_context(runner)
        .with_context(collapsed)
        .with_context(StartScript(arguments.script))
        .with_context(connections.settings)
        .launch(App);
    ExitCode::SUCCESS
}

#[component]
fn App() -> Element {
    let lab = use_context::<Lab>();
    let settings = use_context_provider(|| Signal::new(consume_context::<Settings>()));
    let scripts = use_scripts();
    let mut devices = use_signal(Vec::<DeviceEntry>::new);
    let mut order = use_signal(Order::default);
    let sizes = use_signal(Sizes::new);
    let mut collapsed = use_signal(HashSet::<Candidate>::new);
    let collapsing = use_context::<Collapsed>();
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
    let changes = collapsing.subscribe();
    use_future(move || {
        let mut changes = changes.clone();
        async move {
            while changes.changed().await.is_ok() {
                collapsed.set(changes.borrow_and_update().clone());
            }
        }
    });
    use_future(move || arrange::arrange(devices, order, sizes, collapsing.clone()));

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
    // With what tells them apart, and the name the user gave them
    let ready: Vec<_> = ready
        .into_iter()
        .map(|(entry, scale, module, instrument)| {
            let id = InstrumentId::of(entry);
            let settings = settings.read();
            let name = id
                .as_ref()
                .and_then(|id| settings.name_of(id).map(str::to_owned));
            (entry, scale, module, instrument, id, name)
        })
        .collect();

    rsx! {
        style { {include_str!("style.css")} }
        div {
            class: "app",
            class: if (scripts.visible)() { "with-scripts" },
            // Looked up by the scripts that handle keys.
            class: if (scripts.wants_key)() { "wants-key" },
            nav { class: "devices",
                h1 { "Lab Manager" }
                ScriptsButton {}
                ul {
                    for entry in devices.iter() {
                        DeviceItem { key: "{entry.id}", entry: entry.clone() }
                    }
                }
                NetworkInstruments {}
                AbsentNames { devices: devices.clone() }
            }
            main { class: "bench",
                if ready.is_empty() {
                    p { class: "empty", "Connect an instrument to get started." }
                }
                for (entry, scale, module, instrument, id, name) in ready {
                    section {
                        key: "{entry.id}",
                        class: "instrument",
                        "data-id": "{entry.id}",
                        style: "--scale: {scale}",
                        if let Some(name) = &name {
                            h2 { class: "caption", "{name}" }
                        }
                        {module.panel(instrument, collapsed.read().contains(&entry.candidate))}
                        Identity {
                            name,
                            kind: module.driver().name(),
                            address: entry.candidate.address.clone(),
                            id,
                        }
                    }
                }
            }
            if (scripts.visible)() {
                ScriptPane {}
            }
            CloseQuestion {}
        }
    }
}

#[component]
fn DeviceItem(entry: DeviceEntry) -> Element {
    let lab = use_context::<Lab>();
    let name_of = |id: &str| {
        let mut drivers = lab.modules.iter().map(|m| m.driver());
        drivers.find(|d| d.id() == id).map(|d| d.name().to_owned())
    };
    // Entered by the user, who can also remove it there.
    let network = matches!(entry.candidate.address, Address::Tcp(_));
    let candidate = &entry.candidate;
    let product = candidate.usb.as_ref().and_then(|usb| usb.product.clone());
    let unknown = candidate
        .driver
        .and_then(name_of)
        .or(product)
        .unwrap_or_else(|| "Unknown device".into());
    let (name, status, error) = match &entry.state {
        DeviceState::Probing => (unknown, "Identifying…", None),
        DeviceState::Unidentified { error: Some(error) } if network => {
            (unknown, "Not reachable, retrying", Some(error.clone()))
        }
        DeviceState::Unidentified { error } => (unknown, "Not recognised, retrying", error.clone()),
        DeviceState::NoAccess { .. } => (unknown, "No permission", None),
        DeviceState::Ignored => (unknown, "Ignored", None),
        DeviceState::Ready(instrument) => (
            name_of(instrument.driver_id()).unwrap_or(unknown),
            "Connected",
            None,
        ),
    };
    let settings = use_context::<Signal<Settings>>();
    let id = InstrumentId::of(&entry);
    let given = id.as_ref().and_then(|id| {
        let settings = settings.read();
        settings.name_of(id).map(str::to_owned)
    });
    let set_ignored =
        move |candidate: Candidate, ignored| move |_| lab.manager.set_ignored(&candidate, ignored);
    rsx! {
        li {
            if let Some(given) = given {
                div { class: "name", "{given}" }
                div { class: "detail", "{name}" }
            } else {
                div { class: "name", "{name}" }
            }
            div { class: "detail", "{entry.candidate.address}" }
            div { class: "detail", "{status}" }
            if let Some(error) = error {
                div { class: "detail error", "{error}" }
            }
            if let Some(id) = id {
                Rename { id }
            }
            if let DeviceState::NoAccess { path } = &entry.state {
                GrantAccess { path: path.clone() }
            }
            match entry.state {
                DeviceState::Unidentified { .. } | DeviceState::NoAccess { .. } if !network => rsx! {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments() {
        let parse = |line: &str| Arguments::try_parse_from(line.split(' '));
        let both = parse("labman --script a.rhai --run").unwrap();
        assert_eq!(both.script, Some("a.rhai".into()));
        assert!(both.run);
        assert!(!parse("labman --script a.rhai").unwrap().run);
        assert!(parse("labman").unwrap().script.is_none());
        assert!(parse("labman --run").is_err());
    }
}
