// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! PeakTech 4390 USB DMM.
//!
//! The meter only ever transmits: its infrared USB adapter has no transmitter
//! towards the meter. Display and switch position can be shown, but nothing
//! can be controlled. See `PROTOCOL.md`.

mod device;
mod panel;
pub mod protocol;

use std::sync::Arc;

use dioxus::prelude::*;
use labman_core::Driver;
use labman_ui::{InstrumentRef, Module};

pub use device::{Meter, PeakTech4390Driver};
pub use panel::{Front, FrontProps};

pub struct PeakTech4390;

impl Module for PeakTech4390 {
    fn driver(&self) -> Arc<dyn Driver> {
        Arc::new(PeakTech4390Driver)
    }

    fn panel(&self, instrument: InstrumentRef, collapsed: bool) -> Element {
        rsx! {
            panel::Panel { instrument, collapsed }
        }
    }
}
