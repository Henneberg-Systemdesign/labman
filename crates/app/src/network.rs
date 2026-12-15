// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Entering the addresses of instruments on the network.

use std::path::PathBuf;

use dioxus::prelude::*;
use labman_core::{Address, NetworkAddresses};

use crate::{Lab, config::Config};

/// The addresses in use and where they are stored.
#[derive(Clone)]
pub struct Network {
    config: Config,
    /// `None` if changes are not to be stored.
    path: Option<PathBuf>,
    /// What went wrong with the file.
    error: Option<String>,
    active: NetworkAddresses,
}

impl Network {
    /// Not stored, and nothing is connected that is not entered or given here
    /// as `driver=address`.
    pub fn temporary(addresses: &[String]) -> Self {
        let mut config = Config::default();
        for text in addresses {
            match text.split_once('=') {
                Some((id, address)) => {
                    let addresses = config.network.entry(id.into()).or_default();
                    addresses.push(address.into());
                }
                None => tracing::warn!("ignoring {text:?}, which is not driver=address"),
            }
        }
        Self {
            config,
            path: None,
            error: None,
            active: NetworkAddresses::default(),
        }
    }

    pub fn load() -> Self {
        let mut network = Self::temporary(&[]);
        let Some(path) = Config::path() else {
            network.error = Some("No place for a configuration file, nothing is saved".into());
            return network;
        };
        match Config::load(&path) {
            Ok(config) => {
                network.config = config;
                network.path = Some(path);
            }
            // Saving would destroy what may only be a typing error.
            Err(e) => {
                tracing::warn!("{}: {e}", path.display());
                network.error = Some(format!(
                    "Cannot read {}, changes are not saved",
                    path.display()
                ));
            }
        }
        network
    }

    pub fn source(&self) -> NetworkAddresses {
        self.active.clone()
    }

    /// Connect what is entered for these drivers, given by id and default port.
    pub fn activate(&self, drivers: &[(&'static str, u16)]) {
        self.active.set(drivers.iter().flat_map(|&(id, port)| {
            self.addresses(id).iter().filter_map(move |text| {
                let address = Address::network(text, port);
                if address.is_none() {
                    tracing::warn!("ignoring invalid address {text:?} of {id}");
                }
                Some((address?, id))
            })
        }));
    }

    fn addresses(&self, id: &str) -> &[String] {
        self.config.network.get(id).map_or(&[], Vec::as_slice)
    }

    /// Returns what is wrong with the address.
    fn add(&mut self, id: &str, port: u16, text: &str) -> Result<(), &'static str> {
        let text = text.trim();
        let Some(address) = Address::network(text, port) else {
            return Err("Not a valid IP address or host name");
        };
        let known = |old: &String| Address::network(old, port).as_ref() == Some(&address);
        if self.addresses(id).iter().any(known) {
            return Err("Already in the list");
        }
        let addresses = self.config.network.entry(id.into()).or_default();
        addresses.push(text.into());
        self.save();
        Ok(())
    }

    fn remove(&mut self, id: &str, text: &str) {
        if let Some(addresses) = self.config.network.get_mut(id) {
            addresses.retain(|a| a != text);
            if addresses.is_empty() {
                self.config.network.remove(id);
            }
        }
        self.save();
    }

    fn save(&mut self) {
        if let Some(path) = &self.path {
            let result = self.config.save(path);
            self.error = result
                .err()
                .map(|e| format!("Cannot save {}: {e}", path.display()));
        }
    }
}

/// Entry fields for all kinds of instruments that use the network.
#[component]
pub fn NetworkInstruments() -> Element {
    let lab = use_context::<Lab>();
    let network = use_context::<Signal<Network>>();
    let drivers = lab.network_drivers();
    let error = network.read().error.clone();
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
    let mut network = use_context::<Signal<Network>>();
    let mut entered = use_signal(String::new);
    let mut added = use_signal(|| 0_u32);
    let mut problem = use_signal(|| None::<&'static str>);
    let activate = use_callback(move |()| {
        let drivers: Vec<_> = lab.network_drivers().iter().map(|d| (d.0, d.2)).collect();
        network.peek().activate(&drivers);
    });
    let addresses = network.read().addresses(id).to_vec();
    rsx! {
        li {
            div { class: "name", "{name}" }
            for address in addresses {
                div { key: "{address}", class: "address",
                    span { "{address}" }
                    button {
                        title: "Disconnect and forget this address",
                        onclick: move |_| {
                            network.write().remove(id, &address);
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
                    let result = network.write().add(id, port, &entered.peek());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_and_duplicate_addresses() {
        let mut network = Network::temporary(&[]);
        assert!(network.add("a", 5025, "192.168.1").is_err());
        assert!(network.add("a", 5025, " 192.168.1.2 ").is_ok());
        assert!(network.add("a", 5025, "192.168.1.2:5025").is_err());
        assert!(network.add("a", 5025, "192.168.1.2:5026").is_ok());
        assert_eq!(network.addresses("a"), ["192.168.1.2", "192.168.1.2:5026"]);
        network.remove("a", "192.168.1.2");
        network.remove("a", "192.168.1.2:5026");
        assert_eq!(network.config, Config::default());
    }
}
