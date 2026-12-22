// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Rohde & Schwarz RTB2004 four-channel oscilloscope, connected by Ethernet.
//! The front works through the remote front panel of its web interface,
//! scripts use SCPI. See `PROTOCOL.md`.

mod device;
pub mod layout;
mod panel;
pub mod remote;
mod screen;

use std::sync::Arc;

use dioxus::prelude::*;
use labman_core::Driver;
use labman_ui::{InstrumentRef, Module};

pub use device::{Input, RsRtb2004Driver, Scope};
pub use panel::{Front, FrontProps};
pub use screen::{Access, Color, Picture, Screen};

pub struct RsRtb2004;

impl Module for RsRtb2004 {
    fn driver(&self) -> Arc<dyn Driver> {
        Arc::new(RsRtb2004Driver)
    }

    fn panel(&self, instrument: InstrumentRef, collapsed: bool) -> Element {
        rsx! {
            panel::Panel { instrument, collapsed }
        }
    }
}
