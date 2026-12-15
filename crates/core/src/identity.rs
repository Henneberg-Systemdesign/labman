// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Recognising the same instrument again later.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{DeviceEntry, DeviceState};

/// Tells instruments of the same kind apart, also after they were unplugged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentId {
    pub driver: String,
    #[serde(flatten)]
    pub mark: Mark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mark {
    /// Reported by the instrument. The one of its USB interface is not used:
    /// many of these chips have the same, like `0001`.
    Serial(String),
    /// Belongs to whatever instrument of this kind is plugged in there.
    UsbPort(String),
    Address(String),
}

impl InstrumentId {
    /// The best there is for this device. `None` while it is not connected.
    pub fn of(entry: &DeviceEntry) -> Option<Self> {
        let DeviceState::Ready(instrument) = &entry.state else {
            return None;
        };
        let serial = instrument
            .serial_number()
            .filter(|serial| serial.chars().any(|c| c.is_alphanumeric() && c != '0'));
        let usb = entry.candidate.usb.as_ref();
        let port = usb.and_then(|usb| usb.port.clone());
        Some(Self {
            driver: instrument.driver_id().into(),
            mark: serial
                .map(Mark::Serial)
                .or(port.map(Mark::UsbPort))
                .unwrap_or_else(|| Mark::Address(entry.candidate.address.to_string())),
        })
    }
}

impl fmt::Display for InstrumentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, {}", self.driver, self.mark)
    }
}

impl fmt::Display for Mark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Mark::Serial(serial) => write!(f, "serial number {serial}"),
            Mark::UsbPort(port) => write!(f, "USB port {port}"),
            Mark::Address(address) => f.write_str(address),
        }
    }
}
