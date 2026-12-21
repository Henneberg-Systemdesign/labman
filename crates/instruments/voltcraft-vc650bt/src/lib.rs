// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Voltcraft VC650BT bench multimeter.
//!
//! Connected through a CP2110 USB/UART bridge, which is a HID device. Most
//! keys can be operated remotely, the rotary switch cannot. See `PROTOCOL.md`.

mod device;
mod panel;
pub mod protocol;

use std::sync::Arc;

use dioxus::prelude::*;
use labman_core::Driver;
use labman_ui::{InstrumentRef, Module};

pub use device::{Meter, VoltcraftVc650btDriver};
pub use panel::{Front, FrontProps};

pub struct VoltcraftVc650bt;

impl Module for VoltcraftVc650bt {
    fn driver(&self) -> Arc<dyn Driver> {
        Arc::new(VoltcraftVc650btDriver)
    }

    fn panel(&self, instrument: InstrumentRef, collapsed: bool) -> Element {
        rsx! {
            panel::Panel { instrument, collapsed }
        }
    }
}
