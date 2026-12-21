// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Runs scripts that control instruments and record values. The language is
//! [Rhai](https://rhai.rs/book), the functions added to it are described in the
//! README.
//!
//! This crate does not know where output goes or who answers questions, see
//! [`Host`].

use std::{
    cell::RefCell,
    fmt,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use labman_core::{
    Cancel, DeviceEntry, DeviceState, Instrument, InstrumentId, ParameterError, Value,
};
use rhai::{AST, Array, Dynamic, Engine, EvalAltResult, FnPtr, Map, Position};
use tokio::sync::watch;

/// An instrument may just be in the process of being connected.
const CONNECT_TIME: Duration = Duration::from_secs(10);
/// Column that is added to every record.
const TIME: &str = "time";

/// The surroundings of a running script.
pub trait Host {
    /// Attached devices, at least those that may belong to this driver.
    /// `None` if there is no such driver.
    fn devices(&self, driver: &str) -> Option<watch::Receiver<Vec<DeviceEntry>>>;

    /// Names that the user has given to instruments.
    fn names(&self) -> Vec<(String, InstrumentId)>;

    fn print(&self, text: &str);

    /// A row of measured values. The columns are the same every time.
    fn record(&self, row: &[(String, Value)]) -> Result<(), String>;

    /// Returns when the user has done what the text says.
    fn prompt(&self, text: &str, cancel: &Cancel) -> Result<(), ParameterError>;

    /// Returns the next key that the user presses, named as in
    /// `KeyboardEvent.key` of browsers, except for `Space`. Keys pressed before
    /// the call do not count.
    fn wait_key(&self, text: &str, cancel: &Cancel) -> Result<String, ParameterError>;

    /// Show only the display of the instrument, or all of it again. Does
    /// nothing where instruments are not shown.
    fn set_collapsed(&self, _instrument: &Arc<dyn Instrument>, _collapsed: bool) {}

    /// The script has ended, and what it has registered with `on_stop` follows.
    /// From now on, cancelling aborts that.
    fn cleaning_up(&self) {}
}

/// What went wrong, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Includes the position.
    pub message: String,
    /// In the source of the script, starting with 1.
    pub line: Option<usize>,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<&EvalAltResult> for Problem {
    fn from(error: &EvalAltResult) -> Self {
        Self {
            message: error.to_string(),
            line: line_of(error),
        }
    }
}

/// The innermost line that belongs to the script itself, not to a module.
fn line_of(error: &EvalAltResult) -> Option<usize> {
    let inner = match error {
        EvalAltResult::ErrorInFunctionCall(_, source, inner, _) if source.is_empty() => {
            line_of(inner)
        }
        _ => None,
    };
    inner.or_else(|| error.position().line())
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    #[error("stopped")]
    Stopped,
    #[error("{0}")]
    Error(Problem),
    /// Instruments may not be in the state the script wanted to leave them in.
    #[error("on_stop failed: {0}")]
    Cleanup(Problem),
}

impl Failure {
    pub fn line(&self) -> Option<usize> {
        match self {
            Failure::Stopped => None,
            Failure::Error(problem) | Failure::Cleanup(problem) => problem.line,
        }
    }
}

type Result<T, E = Box<EvalAltResult>> = std::result::Result<T, E>;

/// Run a script until it ends, fails, or `cancel` stops it. In any case,
/// what it has registered with `on_stop` is run then. This can be cancelled
/// separately, so `cancel` is reset before. Returns everything that went
/// wrong.
pub fn run(source: &str, host: Rc<dyn Host>, cancel: &Cancel) -> Vec<Failure> {
    let session = Rc::new(Session {
        host,
        cancel: cancel.clone(),
        start: Instant::now(),
        columns: RefCell::default(),
        cleanup: RefCell::default(),
    });
    let engine = engine(&session);
    // Before anything is done to an instrument.
    let ast = match engine.compile(source) {
        Ok(ast) => ast,
        Err(e) => {
            return vec![Failure::Error(Problem {
                message: e.to_string(),
                line: e.position().line(),
            })];
        }
    };

    let mut failures = Vec::new();
    if let Err(e) = engine.run_ast(&ast) {
        failures.push(if is_stopped(&e) {
            Failure::Stopped
        } else {
            Failure::Error((&*e).into())
        });
    }
    session.clean_up(&engine, &ast, &mut failures);
    failures
}

fn stopped() -> Box<EvalAltResult> {
    // Scripts cannot catch this one.
    EvalAltResult::ErrorTerminated(Dynamic::UNIT, Position::NONE).into()
}

/// For what the user was asked to do.
fn unless_stopped(error: ParameterError) -> Box<EvalAltResult> {
    match error {
        ParameterError::Cancelled => stopped(),
        e => e.to_string().into(),
    }
}

fn is_stopped(error: &EvalAltResult) -> bool {
    matches!(error.unwrap_inner(), EvalAltResult::ErrorTerminated(..))
}

struct Session {
    host: Rc<dyn Host>,
    cancel: Cancel,
    start: Instant,
    /// Of the first record.
    columns: RefCell<Option<Vec<String>>>,
    cleanup: RefCell<Vec<FnPtr>>,
}

impl Session {
    /// The last one registered goes first. One that fails does not keep the
    /// others from running.
    fn clean_up(&self, engine: &Engine, ast: &AST, failures: &mut Vec<Failure>) {
        // In this order, so that a late request to stop the script has no effect.
        self.host.cleaning_up();
        self.cancel.reset();
        loop {
            // Not held during the call, which may register another one.
            let Some(function) = self.cleanup.borrow_mut().pop() else {
                break;
            };
            if let Err(e) = function.call::<Dynamic>(engine, ast, ()) {
                failures.push(Failure::Cleanup((&*e).into()));
            }
        }
    }

    /// Takes the name of an instrument or the id of a driver.
    fn named(&self, name: &str) -> Result<Device> {
        let mut names = self.host.names().into_iter();
        match names.find(|(known, _)| known == name) {
            Some((_, id)) => self.instrument(&id.driver.clone(), &Wanted::Id(id)),
            None => self.instrument(name, &Wanted::Only),
        }
    }

    fn instrument(&self, driver: &str, wanted: &Wanted) -> Result<Device> {
        let Some(devices) = self.host.devices(driver) else {
            let names = self.host.names();
            let names: Vec<_> = names.iter().map(|(name, _)| format!("{name:?}")).collect();
            let known = if names.is_empty() {
                "none has been given a name".into()
            } else {
                format!("the names are {}", names.join(", "))
            };
            return Err(format!("there is no instrument {driver:?}, {known}").into());
        };
        let found = self
            .cancel
            .wait_for(CONNECT_TIME, || wanted.find(driver, &devices.borrow()));
        let instrument = match found {
            Ok(found) => found?,
            Err(ParameterError::Cancelled) => return Err(stopped()),
            Err(_) => {
                let mut error = match wanted {
                    Wanted::Only => format!("{driver} is not connected"),
                    Wanted::Address(address) => format!("{driver} at {address} is not connected"),
                    Wanted::Id(id) => format!("{id} is not connected"),
                };
                for entry in devices.borrow().iter() {
                    let reason = match &entry.state {
                        DeviceState::Probing => "still being identified",
                        DeviceState::NoAccess { .. } => "no permission",
                        DeviceState::Unidentified { error: Some(e) } => e,
                        _ => continue,
                    };
                    error += &format!("\n  {}: {reason}", entry.candidate.address);
                }
                return Err(error.into());
            }
        };
        if instrument.parameters().is_empty() {
            return Err(format!("{driver} cannot be used in scripts yet").into());
        }
        Ok(Device {
            instrument,
            host: self.host.clone(),
            cancel: self.cancel.clone(),
        })
    }

    fn record(&self, values: Map) -> Result<()> {
        let time = self.start.elapsed().as_millis() as f64 / 1000.0;
        let mut row = vec![(TIME.to_owned(), Value::Number(time))];
        for (name, value) in values {
            if name == TIME {
                return Err("the column \"time\" is added automatically".into());
            }
            row.push((name.to_string(), to_value(&value)?));
        }
        let names: Vec<_> = row.iter().map(|(name, _)| name.clone()).collect();
        let mut columns = self.columns.borrow_mut();
        let columns = columns.get_or_insert_with(|| names.clone());
        if *columns != names {
            let columns = columns[1..].join(", ");
            return Err(format!("every record must have the same columns: {columns}").into());
        }
        Ok(self.host.record(&row)?)
    }

    fn wait_key(&self, text: &str) -> Result<String> {
        self.host
            .wait_key(text, &self.cancel)
            .map_err(unless_stopped)
    }

    fn sleep(&self, seconds: f64) -> Result<()> {
        let duration = Duration::try_from_secs_f64(seconds)
            .map_err(|_| format!("cannot sleep for {seconds} seconds"))?;
        self.cancel.sleep(duration).map_err(|_| stopped())
    }
}

/// Which instrument of a driver to use.
enum Wanted {
    /// There must not be another one.
    Only,
    Address(String),
    Id(InstrumentId),
}

impl Wanted {
    fn accepts(&self, entry: &DeviceEntry) -> bool {
        match self {
            Wanted::Only => true,
            Wanted::Address(address) => {
                let text = entry.candidate.address.to_string();
                text == *address || text.strip_prefix("tcp://") == Some(address)
            }
            Wanted::Id(id) => InstrumentId::of(entry).as_ref() == Some(id),
        }
    }

    /// `None` as long as this cannot be decided. Never picks one of several,
    /// since the script might then control the wrong one.
    fn find(
        &self,
        driver: &str,
        devices: &[DeviceEntry],
    ) -> Option<Result<Arc<dyn Instrument>, String>> {
        let probing = |entry: &DeviceEntry| entry.state == DeviceState::Probing;
        if devices.iter().any(probing) {
            return None;
        }
        let mut ready = Vec::new();
        let mut addresses = Vec::new();
        for entry in devices.iter().filter(|entry| self.accepts(entry)) {
            match &entry.state {
                DeviceState::Ready(i) if i.driver_id() == driver && i.is_alive() => {
                    ready.push(i.clone());
                }
                // Entered by the user, so there is another one, even if it is
                // switched off.
                DeviceState::Unidentified { .. } if entry.candidate.driver == Some(driver) => {}
                _ => continue,
            }
            addresses.push(entry.candidate.address.to_string());
        }
        if addresses.len() > 1 {
            return Some(Err(format!(
                "there are several {driver}, use the name or add the address of one: {}",
                addresses.join(", ")
            )));
        }
        ready.pop().map(Ok)
    }
}

/// An instrument as seen by a script.
#[derive(Clone)]
struct Device {
    instrument: Arc<dyn Instrument>,
    host: Rc<dyn Host>,
    cancel: Cancel,
}

impl Device {
    fn read(&mut self, name: &str) -> Result<Dynamic> {
        match self.instrument.read(name, &self.cancel) {
            Ok(Value::Bool(value)) => Ok(value.into()),
            Ok(Value::Number(value)) => Ok(value.into()),
            Ok(Value::Text(value)) => Ok(value.into()),
            Err(e) => Err(self.error("read", name, e)),
        }
    }

    fn set(&mut self, name: &str, value: Dynamic) -> Result<()> {
        self.instrument
            .set(name, &to_value(&value)?, &self.cancel)
            .map_err(|e| self.error("set", name, e))
    }

    fn parameters(&mut self) -> Array {
        let parameters = self.instrument.parameters().into_iter();
        parameters.map(|p| p.name.into()).collect()
    }

    fn collapse(&mut self) {
        self.host.set_collapsed(&self.instrument, true);
    }

    fn expand(&mut self) {
        self.host.set_collapsed(&self.instrument, false);
    }

    fn error(&self, action: &str, name: &str, error: ParameterError) -> Box<EvalAltResult> {
        if error == ParameterError::Cancelled {
            return stopped();
        }
        let id = self.instrument.driver_id();
        let mut text = format!("{id}: cannot {action} {name:?}: {error}");
        if error == ParameterError::Unknown {
            let names = self.instrument.parameters().into_iter().map(|p| p.name);
            text += &format!(", only {}", names.collect::<Vec<_>>().join(", "));
        }
        text.into()
    }
}

fn to_value(value: &Dynamic) -> Result<Value> {
    if let Ok(value) = value.as_bool() {
        Ok(Value::Bool(value))
    } else if let Ok(value) = value.as_float() {
        Ok(Value::Number(value))
    } else if let Ok(value) = value.as_int() {
        Ok(Value::Number(value as f64))
    } else if let Ok(value) = value.clone().into_string() {
        Ok(Value::Text(value))
    } else {
        Err(format!("{} cannot be used as a value", value.type_name()).into())
    }
}

fn engine(session: &Rc<Session>) -> Engine {
    let mut engine = Engine::new();
    // Finds mistyped names before the script starts.
    engine.set_strict_variables(true);
    let cancel = session.cancel.clone();
    engine.on_progress(move |_| cancel.is_cancelled().then_some(Dynamic::UNIT));
    let s = session.clone();
    engine.on_print(move |text| s.host.print(text));
    let s = session.clone();
    engine.on_debug(move |text, _, _| s.host.print(text));

    engine
        .register_type_with_name::<Device>("Instrument")
        .register_fn("read", Device::read)
        .register_fn("set", Device::set)
        .register_fn("parameters", Device::parameters)
        .register_fn("collapse", Device::collapse)
        .register_fn("expand", Device::expand);
    let s = session.clone();
    engine.register_fn("instrument", move |name: &str| s.named(name));
    let s = session.clone();
    engine.register_fn("instrument", move |driver: &str, address: &str| {
        s.instrument(driver, &Wanted::Address(address.into()))
    });
    let s = session.clone();
    engine.register_fn("on_stop", move |function: FnPtr| {
        s.cleanup.borrow_mut().push(function);
    });
    let s = session.clone();
    engine.register_fn("record", move |values: Map| s.record(values));
    // These replace the ones of Rhai, which cannot be interrupted.
    let s = session.clone();
    engine.register_fn("sleep", move |seconds: f64| s.sleep(seconds));
    let s = session.clone();
    engine.register_fn("sleep", move |seconds: i64| s.sleep(seconds as f64));
    let s = session.clone();
    engine.register_fn("prompt", move |text: &str| {
        s.host.prompt(text, &s.cancel).map_err(unless_stopped)
    });
    let s = session.clone();
    engine.register_fn("wait_key", move || s.wait_key("Press a key to continue"));
    let s = session.clone();
    engine.register_fn("wait_key", move |text: &str| s.wait_key(text));
    engine
}
