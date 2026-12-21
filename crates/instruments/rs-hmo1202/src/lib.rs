// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Rohde & Schwarz HMO1202 two-channel oscilloscope, connected by Ethernet.
//! See `PROTOCOL.md`.

mod control;
mod device;
mod panel;
mod parameter;
pub mod protocol;
mod screen;

use std::sync::Arc;

use dioxus::prelude::*;
use labman_core::Driver;
use labman_ui::{InstrumentRef, Module};

pub use control::{Control, Key, Knob, Menu, Ui, handle};
pub use device::{RsHmo1202Driver, Scope};
pub use panel::{Front, FrontProps};
pub use screen::{Active, Screen};

pub struct RsHmo1202;

impl Module for RsHmo1202 {
    fn driver(&self) -> Arc<dyn Driver> {
        Arc::new(RsHmo1202Driver)
    }

    fn panel(&self, instrument: InstrumentRef, collapsed: bool) -> Element {
        rsx! {
            panel::Panel { instrument, collapsed }
        }
    }
}
