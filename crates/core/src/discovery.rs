// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Finding things that might be instruments.

use std::collections::HashSet;

use hidapi::{BusType, HidApi, HidResult};

use crate::Address;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UsbId {
    pub vid: u16,
    pub pid: u16,
    pub serial: Option<String>,
    pub product: Option<String>,
}

/// Something that is attached and might be an instrument. Which one, if any,
/// is only known after a [`Driver`](crate::Driver) has probed it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Candidate {
    pub address: Address,
    pub usb: Option<UsbId>,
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
                    address: Address::Serial(port.port_name),
                    usb: Some(UsbId {
                        vid: usb.vid,
                        pid: usb.pid,
                        serial: usb.serial_number,
                        product: usb.product,
                    }),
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
                }),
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
            })
            .collect()
    }
}
