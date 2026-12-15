// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! What the user has entered, as used by the running application.

use std::path::PathBuf;

use labman_core::{Address, InstrumentId, NetworkAddresses};

use crate::config::{Config, Named};

/// What the user has entered, and where it is stored.
#[derive(Clone)]
pub struct Settings {
    config: Config,
    /// `None` if changes are not to be stored.
    path: Option<PathBuf>,
    /// What went wrong with the file.
    pub error: Option<String>,
    active: NetworkAddresses,
}

impl Settings {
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
        let mut settings = Self::temporary(&[]);
        let Some(path) = Config::path() else {
            settings.error = Some("No place for a configuration file, nothing is saved".into());
            return settings;
        };
        match Config::load(&path) {
            Ok(config) => {
                settings.config = config;
                settings.path = Some(path);
            }
            // Saving would destroy what may only be a typing error.
            Err(e) => {
                tracing::warn!("{}: {e}", path.display());
                settings.error = Some(format!(
                    "Cannot read {}, changes are not saved",
                    path.display()
                ));
            }
        }
        settings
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

    pub fn addresses(&self, id: &str) -> &[String] {
        self.config.network.get(id).map_or(&[], Vec::as_slice)
    }

    /// Returns what is wrong with the address.
    pub fn add_address(&mut self, id: &str, port: u16, text: &str) -> Result<(), &'static str> {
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

    pub fn remove_address(&mut self, id: &str, text: &str) {
        if let Some(addresses) = self.config.network.get_mut(id) {
            addresses.retain(|a| a != text);
            if addresses.is_empty() {
                self.config.network.remove(id);
            }
        }
        self.save();
    }

    /// All named instruments, connected or not.
    pub fn names(&self) -> &[Named] {
        &self.config.instruments
    }

    pub fn name_of(&self, id: &InstrumentId) -> Option<&str> {
        let named = self.names().iter().find(|named| named.id == *id)?;
        Some(&named.name)
    }

    /// An empty name removes it. `drivers` are the ids of all drivers. Returns
    /// what is wrong with the name.
    pub fn set_name(
        &mut self,
        id: &InstrumentId,
        name: &str,
        drivers: &[&str],
    ) -> Result<(), String> {
        let name = name.trim();
        if drivers.contains(&name) {
            return Err("This is how scripts call all instruments of a kind".into());
        }
        let same = |named: &&Named| named.name == name && named.id != *id;
        if let Some(other) = self.names().iter().find(same) {
            return Err(format!("Already used for {}", other.id));
        }
        self.config.instruments.retain(|named| named.id != *id);
        if !name.is_empty() {
            self.config.instruments.push(Named {
                name: name.into(),
                id: id.clone(),
            });
        }
        self.save();
        Ok(())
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

#[cfg(test)]
mod tests {
    use labman_core::Mark;

    use super::*;

    #[test]
    fn rejects_invalid_and_duplicate_addresses() {
        let mut settings = Settings::temporary(&[]);
        assert!(settings.add_address("a", 5025, "192.168.1").is_err());
        assert!(settings.add_address("a", 5025, " 192.168.1.2 ").is_ok());
        assert!(settings.add_address("a", 5025, "192.168.1.2:5025").is_err());
        assert!(settings.add_address("a", 5025, "192.168.1.2:5026").is_ok());
        assert_eq!(settings.addresses("a"), ["192.168.1.2", "192.168.1.2:5026"]);
        settings.remove_address("a", "192.168.1.2");
        settings.remove_address("a", "192.168.1.2:5026");
        assert_eq!(settings.config, Config::default());
    }

    #[test]
    fn names_are_unique() {
        let id = |serial: &str| InstrumentId {
            driver: "a".into(),
            mark: Mark::Serial(serial.into()),
        };
        let mut settings = Settings::temporary(&[]);
        let mut set = |serial, name| settings.set_name(&id(serial), name, &["a", "b"]);
        set("1", " left ").unwrap();
        assert!(set("2", "left").is_err());
        assert!(set("2", "b").is_err());
        set("2", "right").unwrap();
        set("1", "left").unwrap();
        set("1", "middle").unwrap();
        set("2", "left").unwrap();
        assert_eq!(settings.name_of(&id("1")), Some("middle"));
        assert_eq!(settings.name_of(&id("2")), Some("left"));
        settings.set_name(&id("1"), "", &[]).unwrap();
        assert_eq!(settings.names().len(), 1);
    }
}
