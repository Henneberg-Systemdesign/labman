// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Contract between the application and the instrument modules.

mod knob;
mod pressable;
mod seven_segments;
mod views;

pub use knob::{Knob, use_knob};
pub use pressable::Pressable;
pub use seven_segments::{SevenSegments, segments_of};
pub use views::{Area, Views};

use std::{any::Any, ops::Deref, sync::Arc};

use dioxus::prelude::*;
use labman_core::{Driver, Instrument};

/// What an instrument module registers with the application: how to find the
/// instrument, and what its front looks like.
pub trait Module: Send + Sync {
    fn driver(&self) -> Arc<dyn Driver>;

    /// Front view of an instrument created by [`Module::driver`]. Only its
    /// display if `collapsed`, see [`Views`]. The display must have the class
    /// `display`, for the application to notice double clicks.
    fn panel(&self, instrument: InstrumentRef, collapsed: bool) -> Element;
}

/// Shared instrument that can be passed as component property.
#[derive(Clone)]
pub struct InstrumentRef(pub Arc<dyn Instrument>);

impl InstrumentRef {
    pub fn downcast<T: Instrument>(&self) -> Option<&T> {
        let any: &dyn Any = self.0.deref();
        any.downcast_ref()
    }
}

impl PartialEq for InstrumentRef {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
