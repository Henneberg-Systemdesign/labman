// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Finding things that might be instruments.

use std::{
    collections::HashSet,
    path::Path,
    sync::{Arc, Mutex},
};

use hidapi::{BusType, HidApi, HidResult};

use crate::Address;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UsbId {
    pub vid: u16,
    pub pid: u16,
    pub serial: Option<String>,
    pub product: Option<String>,
    /// Where it is plugged in: the USB controller and the port numbers of all
    /// hubs on the way. Stays the same when the device is plugged in again or
    /// the computer restarts. Only known on Linux.
    pub port: Option<String>,
}

/// [`UsbId::port`] of a device node like `/dev/ttyUSB0`.
fn usb_port(class: &str, node: &str) -> Option<String> {
    let name = Path::new(node).file_name()?;
    let link = Path::new("/sys/class")
        .join(class)
        .join(name)
        .join("device");
    usb_port_of(&link.canonicalize().ok()?)
}

/// Takes a path like `/sys/devices/pci0000:00/0000:00:14.0/usb1/1-4/1-4.2/1-4.2:1.0`.
/// Bus numbers depend on the order in which controllers are found, so the
/// controller is used instead.
fn usb_port_of(path: &Path) -> Option<String> {
    let parts: Vec<_> = path.iter().filter_map(|part| part.to_str()).collect();
    let is_bus = |part: &&str| {
        part.strip_prefix("usb")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    let bus = parts.iter().position(is_bus)?;
    let controller = parts.get(bus.checked_sub(1)?)?;
    let prefix = format!("{}-", parts[bus].strip_prefix("usb")?);
    let (ports, interface) = parts[bus..]
        .iter()
        .find_map(|part| part.strip_prefix(&prefix)?.split_once(':'))?;
    // Adapters with several serial ports have one interface for each.
    Some(match interface.rsplit_once('.') {
        Some((_, "0")) | None => format!("{controller}/{ports}"),
        Some((_, number)) => format!("{controller}/{ports}:{number}"),
    })
}

/// Something that is attached and might be an instrument. Which one, if any,
/// is only known after a [`Driver`](crate::Driver) has probed it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Candidate {
    pub address: Address,
    pub usb: Option<UsbId>,
    /// Id of the only driver to try, if the user said what this is.
    pub driver: Option<&'static str>,
}

/// Lists what is attached right now. Polled by the manager, which derives
/// plug and unplug events from the differences, so this must be quick.
pub trait DiscoverySource: Send {
    fn scan(&mut self) -> Vec<Candidate>;
}

/// Serial ports provided by USB devices.
#[derive(Default)]
pub struct UsbSerialPorts {
    failing: bool,
}

impl DiscoverySource for UsbSerialPorts {
    fn scan(&mut self) -> Vec<Candidate> {
        let ports = match serialport::available_ports() {
            Ok(ports) => {
                self.failing = false;
                ports
            }
            Err(e) => {
                if !std::mem::replace(&mut self.failing, true) {
                    tracing::warn!("cannot list serial ports: {e}");
                }
                return Vec::new();
            }
        };
        ports
            .into_iter()
            .filter_map(|port| match port.port_type {
                serialport::SerialPortType::UsbPort(usb) => Some(Candidate {
                    usb: Some(UsbId {
                        port: usb_port("tty", &port.port_name),
                        vid: usb.vid,
                        pid: usb.pid,
                        serial: usb.serial_number,
                        product: usb.product,
                    }),
                    address: Address::Serial(port.port_name),
                    driver: None,
                }),
                _ => None,
            })
            .collect()
    }
}

/// USB devices of the class HID, which some USB/UART bridges use to work
/// without a driver.
#[derive(Default)]
pub struct UsbHidDevices {
    api: Option<HidApi>,
    failing: bool,
}

impl UsbHidDevices {
    fn list(&mut self) -> HidResult<Vec<Candidate>> {
        let api = match &mut self.api {
            Some(api) => {
                api.refresh_devices()?;
                api
            }
            none => none.insert(HidApi::new()?),
        };
        // One device is listed once for each of its usages.
        let mut paths = HashSet::new();
        Ok(api
            .device_list()
            .filter(|device| matches!(device.bus_type(), BusType::Usb))
            .filter(|device| paths.insert(device.path()))
            .map(|device| Candidate {
                address: Address::Hid(device.path().to_string_lossy().into_owned()),
                usb: Some(UsbId {
                    vid: device.vendor_id(),
                    pid: device.product_id(),
                    serial: device.serial_number().map(Into::into),
                    product: device.product_string().map(Into::into),
                    port: usb_port("hidraw", &device.path().to_string_lossy()),
                }),
                driver: None,
            })
            .collect())
    }
}

impl DiscoverySource for UsbHidDevices {
    fn scan(&mut self) -> Vec<Candidate> {
        match self.list() {
            Ok(devices) => {
                self.failing = false;
                devices
            }
            Err(e) => {
                if !std::mem::replace(&mut self.failing, true) {
                    tracing::warn!("cannot list HID devices: {e}");
                }
                Vec::new()
            }
        }
    }
}

/// Explicitly named serial ports without USB identification, for example a
/// real RS-232 port or a simulator. Present for as long as the path exists.
pub struct FixedSerialPorts(pub Vec<String>);

impl DiscoverySource for FixedSerialPorts {
    fn scan(&mut self) -> Vec<Candidate> {
        self.0
            .iter()
            .filter(|path| std::path::Path::new(path).exists())
            .map(|path| Candidate {
                address: Address::Serial(path.clone()),
                usb: None,
                driver: None,
            })
            .collect()
    }
}

/// Network addresses entered by the user. Always present, whether something
/// answers there or not. Clones share the same list.
#[derive(Clone, Default)]
pub struct NetworkAddresses(Arc<Mutex<Vec<Candidate>>>);

impl NetworkAddresses {
    /// Replace the list by these addresses and the ids of their drivers.
    pub fn set(&self, addresses: impl IntoIterator<Item = (Address, &'static str)>) {
        let mut candidates: Vec<Candidate> = Vec::new();
        for (address, driver) in addresses {
            // Two connections to one instrument would disturb each other.
            if candidates.iter().all(|c| c.address != address) {
                candidates.push(Candidate {
                    address,
                    usb: None,
                    driver: Some(driver),
                });
            }
        }
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = candidates;
    }
}

impl DiscoverySource for NetworkAddresses {
    fn scan(&mut self) -> Vec<Candidate> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usb_ports_from_sysfs() {
        let port = |path: &str| usb_port_of(Path::new(path));
        let pci = "/sys/devices/pci0000:00/0000:00:14.0";
        for (path, expected) in [
            ("usb1/1-4/1-4:1.0/ttyUSB0", "0000:00:14.0/4"),
            ("usb3/3-4/3-4.2/3-4.2.1/3-4.2.1:1.0", "0000:00:14.0/4.2.1"),
            ("usb1/1-4/1-4:1.2/ttyUSB2", "0000:00:14.0/4:2"),
            ("usb12/12-1/12-1:1.0/0003:10C4:EA80.0007", "0000:00:14.0/1"),
        ] {
            assert_eq!(port(&format!("{pci}/{path}")).as_deref(), Some(expected));
        }
        assert_eq!(port("/sys/devices/pnp0/00:01/tty/ttyS0"), None);
        assert_eq!(
            port("/sys/devices/virtual/misc/uhid/0005:046D:B023.0004"),
            None
        );
    }
}
