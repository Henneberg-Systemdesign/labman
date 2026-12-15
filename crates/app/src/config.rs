// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! What the application remembers between sessions.

use std::{
    collections::BTreeMap,
    fs,
    io::{Error, ErrorKind, Result},
    path::{Path, PathBuf},
};

use labman_core::InstrumentId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Config {
    /// Addresses of instruments on the network, by driver id.
    #[serde(default)]
    pub network: BTreeMap<String, Vec<String>>,
    /// Names given to instruments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instruments: Vec<Named>,
    /// Written by another version. Kept when saving.
    #[serde(flatten)]
    other: toml::Table,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Named {
    pub name: String,
    #[serde(flatten)]
    pub id: InstrumentId,
}

impl Config {
    /// Usually `~/.config/labman/config.toml`.
    pub fn path() -> Option<PathBuf> {
        Some(dirs::config_dir()?.join("labman").join("config.toml"))
    }

    /// Empty if the file does not exist.
    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|e| Error::new(ErrorKind::InvalidData, e)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = toml::to_string(self).map_err(Error::other)?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Never leaves a half written file behind.
        let temporary = path.with_extension("toml.new");
        fs::write(&temporary, text)?;
        fs::rename(temporary, path)
    }
}

#[cfg(test)]
mod tests {
    use labman_core::Mark;

    use super::*;

    /// Removed at the end of the test.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let name = format!("labman-{name}-{}", std::process::id());
            Self(std::env::temp_dir().join(name))
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn survives_saving_and_loading() {
        let dir = Dir::new("save");
        let path = dir.0.join("sub").join("config.toml");
        assert_eq!(Config::load(&path).unwrap(), Config::default());

        let mut config = Config::default();
        let addresses = vec!["192.168.178.58".into(), "supply:5026".into()];
        config.network.insert("rs-hmp2020".into(), addresses);
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
    }

    #[test]
    fn keeps_what_it_does_not_know() {
        let text = "color = \"red\"\n\n[network]\nfuture = [\"1.2.3.4\"]\n\n[window]\nwidth = 5\n";
        let config: Config = toml::from_str(text).unwrap();
        assert_eq!(config.network["future"], ["1.2.3.4"]);
        let saved = toml::to_string(&config).unwrap();
        assert_eq!(toml::from_str::<Config>(&saved).unwrap(), config);
        assert!(saved.contains("width = 5") && saved.contains("color = \"red\""));
    }

    /// People may write these by hand.
    #[test]
    fn format_of_names() {
        let text = r#"
            [[instruments]]
            name = "DUT supply"
            driver = "rs-hmp2020"
            serial = "123456"

            [[instruments]]
            name = "left meter"
            driver = "voltcraft-vc650bt"
            usb-port = "0000:00:14.0/4.2"
        "#;
        let config: Config = toml::from_str(text).unwrap();
        let ids: Vec<_> = config.instruments.iter().map(|n| n.id.clone()).collect();
        assert_eq!(ids[0].mark, Mark::Serial("123456".into()));
        assert_eq!(ids[1].mark, Mark::UsbPort("0000:00:14.0/4.2".into()));
        let saved = toml::to_string(&config).unwrap();
        assert_eq!(toml::from_str::<Config>(&saved).unwrap(), config);
        assert!(saved.contains("serial = \"123456\""), "{saved}");
    }

    #[test]
    fn reports_damaged_files() {
        let dir = Dir::new("damaged");
        fs::create_dir_all(&dir.0).unwrap();
        let path = dir.0.join("config.toml");
        fs::write(&path, "[network\n").unwrap();
        assert!(Config::load(&path).is_err());
    }
}
