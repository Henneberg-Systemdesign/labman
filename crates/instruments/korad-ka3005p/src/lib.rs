// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Korad KA3005P programmable power supply, 30 V / 5 A. See `PROTOCOL.md`.

mod device;
mod panel;
pub mod protocol;

use std::sync::Arc;

use dioxus::prelude::*;
use labman_core::Driver;
use labman_ui::{InstrumentRef, Module};

pub use device::{KoradKa3005pDriver, State, Supply};
pub use panel::{Control, Edit, Front, FrontProps, Key};

pub struct KoradKa3005p;

impl Module for KoradKa3005p {
    fn driver(&self) -> Arc<dyn Driver> {
        Arc::new(KoradKa3005pDriver)
    }

    fn panel(&self, instrument: InstrumentRef, collapsed: bool) -> Element {
        rsx! {
            panel::Panel { instrument, collapsed }
        }
    }
}
