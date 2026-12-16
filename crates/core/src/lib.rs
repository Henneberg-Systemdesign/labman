// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Instrument-independent parts of Lab Manager: finding things that might be
//! instruments, working out which driver they belong to, and hotplug.
//!
//! This crate knows nothing about the UI or about any particular instrument.

mod cp2110;
mod discovery;
mod driver;
mod identity;
mod manager;
mod parameter;
pub mod scpi;
mod transport;

pub use cp2110::{Cp2110Settings, Parity};
pub use discovery::{
    Candidate, DiscoverySource, FixedSerialPorts, NetworkAddresses, UsbHidDevices, UsbId,
    UsbSerialPorts,
};
pub use driver::{Driver, Instrument};
pub use identity::{InstrumentId, Mark};
pub use manager::{DeviceEntry, DeviceState, Manager};
pub use parameter::{Cancel, Parameter, ParameterError, Value, to_fixed_point};
pub use transport::{Address, Error, SerialSettings, Transport};
