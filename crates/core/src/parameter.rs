// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Settings and measured values that work the same for every instrument.

use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

/// How quickly waiting ends after [`Cancel::cancel`].
const STEP: Duration = Duration::from_millis(10);

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    /// In the unit of the parameter. Infinite if out of range.
    Number(f64),
    Text(String),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(value) => value.fmt(f),
            Value::Number(value) => value.fmt(f),
            Value::Text(value) => f.write_str(value),
        }
    }
}

/// Something an instrument can tell, and perhaps change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parameter {
    /// Parts are separated by dots, as in `ch1.voltage`.
    pub name: String,
    /// Without prefix, like V. Empty if there is none, or if it may change.
    pub unit: &'static str,
    pub writable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParameterError {
    #[error("there is no such parameter")]
    Unknown,
    #[error("it can only be read")]
    ReadOnly,
    #[error("{0}")]
    Invalid(String),
    /// The instrument did not do it, or has no valid value.
    #[error("{0}")]
    Failed(String),
    #[error("the connection is lost")]
    Lost,
    #[error("the instrument does not react")]
    Timeout,
    #[error("cancelled")]
    Cancelled,
}

impl Value {
    pub fn bool(&self) -> Result<bool, ParameterError> {
        match self {
            Value::Bool(value) => Ok(*value),
            _ => Err(ParameterError::Invalid("must be true or false".into())),
        }
    }

    pub fn number(&self) -> Result<f64, ParameterError> {
        match self {
            Value::Number(value) if value.is_finite() => Ok(*value),
            _ => Err(ParameterError::Invalid("must be a number".into())),
        }
    }
}

/// Convert to a fixed point number with `unit` as 1, rounded. The limits are
/// included, and given in the same way.
pub fn to_fixed_point(
    value: f64,
    unit: u32,
    (min, max): (u32, u32),
) -> Result<u32, ParameterError> {
    let rounded = (value * f64::from(unit)).round();
    if (f64::from(min)..=f64::from(max)).contains(&rounded) {
        return Ok(rounded as u32);
    }
    let [min, max] = [min, max].map(|limit| f64::from(limit) / f64::from(unit));
    let error = format!("{value} is not between {min} and {max}");
    Err(ParameterError::Invalid(error))
}

/// Ends waiting for an instrument early. Clones belong together.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Relaxed);
    }

    /// Allow waiting again.
    pub fn reset(&self) {
        self.0.store(false, Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Relaxed)
    }

    pub fn sleep(&self, duration: Duration) -> Result<(), ParameterError> {
        match self.wait_for(duration, || None::<()>) {
            Err(ParameterError::Timeout) => Ok(()),
            other => other,
        }
    }

    /// Check repeatedly until there is a result.
    pub fn wait_for<T>(
        &self,
        timeout: Duration,
        mut check: impl FnMut() -> Option<T>,
    ) -> Result<T, ParameterError> {
        let start = Instant::now();
        loop {
            if self.is_cancelled() {
                return Err(ParameterError::Cancelled);
            }
            if let Some(result) = check() {
                return Ok(result);
            }
            let left = timeout.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(ParameterError::Timeout);
            }
            thread::sleep(left.min(STEP));
        }
    }

    /// Wait for the thread that talks to the instrument. It drops the sender
    /// when the connection is lost.
    pub fn receive<T>(
        &self,
        receiver: &Receiver<T>,
        timeout: Duration,
    ) -> Result<T, ParameterError> {
        let deadline = Instant::now() + timeout;
        while !self.is_cancelled() {
            match receiver.recv_timeout(STEP) {
                Ok(value) => return Ok(value),
                Err(RecvTimeoutError::Disconnected) => return Err(ParameterError::Lost),
                Err(RecvTimeoutError::Timeout) if Instant::now() >= deadline => {
                    return Err(ParameterError::Timeout);
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        Err(ParameterError::Cancelled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelling_ends_waiting() {
        let cancel = Cancel::default();
        assert_eq!(cancel.sleep(Duration::from_millis(20)), Ok(()));
        let other = cancel.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            other.cancel();
        });
        let start = Instant::now();
        let result = cancel.sleep(Duration::from_secs(20));
        assert_eq!(result, Err(ParameterError::Cancelled));
        assert!(start.elapsed() < Duration::from_secs(5));
        cancel.reset();
        assert_eq!(cancel.wait_for(Duration::ZERO, || Some(1)), Ok(1));
    }

    #[test]
    fn values_have_to_fit() {
        assert_eq!(Value::Bool(true).bool(), Ok(true));
        assert!(Value::Number(1.0).bool().is_err());
        assert!(Value::Bool(true).number().is_err());
        assert!(Value::Number(f64::NAN).number().is_err());
    }
}
