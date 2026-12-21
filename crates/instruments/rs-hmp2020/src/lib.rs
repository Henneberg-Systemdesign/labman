// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Rohde & Schwarz HMP2020 programmable power supply, two channels with 32 V
//! and 10 A or 5 A, connected by Ethernet. See `PROTOCOL.md`.

mod device;
mod lcd;
mod panel;
pub mod protocol;

use std::sync::Arc;

use dioxus::prelude::*;
use labman_core::Driver;
use labman_ui::{InstrumentRef, Module};

pub use device::{Channel, RsHmp2020Driver, State, Supply};
pub use panel::{Control, Edit, Front, FrontProps, Key, Mode};

pub struct RsHmp2020;

impl Module for RsHmp2020 {
    fn driver(&self) -> Arc<dyn Driver> {
        Arc::new(RsHmp2020Driver)
    }

    fn panel(&self, instrument: InstrumentRef, collapsed: bool) -> Element {
        rsx! {
            panel::Panel { instrument, collapsed }
        }
    }
}
