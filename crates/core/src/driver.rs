// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

use std::{any::Any, sync::Arc};

use crate::{Cancel, Candidate, Error, Parameter, ParameterError, Value};

/// Recognises one kind of instrument and connects to it.
pub trait Driver: Send + Sync {
    /// Stable identifier, also used to find the matching UI.
    fn id(&self) -> &'static str;

    fn name(&self) -> &'static str;

    /// Cheap check, without any I/O, whether probing is worthwhile. USB ids
    /// are often those of a generic bridge chip, so several drivers may match
    /// the same candidate. Network addresses are only offered to the driver
    /// that the user entered them for.
    fn matches(&self, candidate: &Candidate) -> bool;

    /// For instruments on the network, the TCP port they normally use. The user
    /// enters their addresses, since nothing announces them.
    fn network_port(&self) -> Option<u16> {
        None
    }

    /// Talk to the candidate and find out whether it really is this
    /// instrument. Returns the running instrument, or `None` if it is
    /// something else. May block for a few seconds, and must release the
    /// connection unless it returns an instrument.
    fn probe(&self, candidate: &Candidate) -> Result<Option<Arc<dyn Instrument>>, Error>;
}

/// A connected instrument. The UI that belongs to the driver downcasts this
/// to the concrete type.
pub trait Instrument: Any + Send + Sync {
    fn driver_id(&self) -> &'static str;

    /// False once the connection is lost. Silence alone does not count.
    fn is_alive(&self) -> bool;

    /// Release the connection. Must not block for long.
    fn close(&self);

    /// If the instrument itself reports one.
    fn serial_number(&self) -> Option<String> {
        None
    }

    /// What [`Self::read`] and [`Self::set`] know, for example for scripts.
    fn parameters(&self) -> Vec<Parameter> {
        Vec::new()
    }

    /// Ask the instrument for a value. Blocks until there is one that was
    /// measured after the call.
    fn read(&self, _name: &str, _cancel: &Cancel) -> Result<Value, ParameterError> {
        Err(ParameterError::Unknown)
    }

    /// Change a setting. Blocks until the instrument has accepted it, but not
    /// until a measured value has settled.
    fn set(&self, _name: &str, _value: &Value, _cancel: &Cancel) -> Result<(), ParameterError> {
        Err(ParameterError::Unknown)
    }
}
