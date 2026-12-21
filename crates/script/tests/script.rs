// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Scripts with an instrument that only exists in memory.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use labman_core::{
    Address, Cancel, Candidate, DeviceEntry, DeviceState, Instrument, InstrumentId, Mark,
    Parameter, ParameterError, Value,
};
use labman_script::{Failure, Host, run};
use tokio::sync::watch;

/// Measures half of what is set.
#[derive(Default)]
struct Fake {
    serial: Option<String>,
    volts: Mutex<f64>,
    log: Mutex<Vec<String>>,
}

impl Instrument for Fake {
    fn driver_id(&self) -> &'static str {
        "fake"
    }

    fn serial_number(&self) -> Option<String> {
        self.serial.clone()
    }

    fn is_alive(&self) -> bool {
        true
    }

    fn close(&self) {}

    fn parameters(&self) -> Vec<Parameter> {
        let parameter = |name: &str, writable| Parameter {
            name: name.into(),
            unit: "V",
            writable,
        };
        vec![parameter("volts", true), parameter("half", false)]
    }

    fn read(&self, name: &str, cancel: &Cancel) -> Result<Value, ParameterError> {
        match name {
            "half" => Ok(Value::Number(*self.volts.lock().unwrap() / 2.0)),
            "never" => Err(cancel.sleep(Duration::from_secs(60)).unwrap_err()),
            "lost" => Err(ParameterError::Lost),
            _ => Err(ParameterError::Unknown),
        }
    }

    fn set(&self, name: &str, value: &Value, cancel: &Cancel) -> Result<(), ParameterError> {
        if cancel.is_cancelled() {
            return Err(ParameterError::Cancelled);
        }
        self.log.lock().unwrap().push(format!("{name} {value}"));
        *self.volts.lock().unwrap() = value.number()?;
        Ok(())
    }
}

struct Lab {
    devices: watch::Sender<Vec<DeviceEntry>>,
    printed: RefCell<Vec<String>>,
    rows: RefCell<Vec<Vec<(String, Value)>>>,
    collapsed: RefCell<Vec<(Option<String>, bool)>>,
}

impl Host for Lab {
    fn devices(&self, driver: &str) -> Option<watch::Receiver<Vec<DeviceEntry>>> {
        (driver == "fake").then(|| self.devices.subscribe())
    }

    fn names(&self) -> Vec<(String, InstrumentId)> {
        let id = |mark| InstrumentId {
            driver: "fake".into(),
            mark,
        };
        vec![
            ("left".into(), id(Mark::Serial("L1".into()))),
            ("right".into(), id(Mark::Serial("R1".into()))),
        ]
    }

    fn print(&self, text: &str) {
        self.printed.borrow_mut().push(text.into());
    }

    fn record(&self, row: &[(String, Value)]) -> Result<(), String> {
        self.rows.borrow_mut().push(row.into());
        Ok(())
    }

    fn prompt(&self, text: &str, _cancel: &Cancel) -> Result<(), ParameterError> {
        self.print(text);
        Ok(())
    }

    fn wait_key(&self, text: &str, _cancel: &Cancel) -> Result<String, ParameterError> {
        self.print(text);
        Ok("y".into())
    }

    fn set_collapsed(&self, instrument: &Arc<dyn Instrument>, collapsed: bool) {
        let call = (instrument.serial_number(), collapsed);
        self.collapsed.borrow_mut().push(call);
    }
}

fn entry(id: u64, instrument: &Arc<Fake>) -> DeviceEntry {
    DeviceEntry {
        id,
        candidate: Candidate {
            address: Address::Tcp(format!("host{id}:1")),
            usb: None,
            driver: None,
        },
        state: DeviceState::Ready(instrument.clone()),
    }
}

fn lab() -> (Rc<Lab>, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let lab = Lab {
        devices: watch::Sender::new(vec![entry(0, &fake)]),
        printed: RefCell::default(),
        rows: RefCell::default(),
        collapsed: RefCell::default(),
    };
    (Rc::new(lab), fake)
}

fn log(fake: &Fake) -> Vec<String> {
    std::mem::take(&mut fake.log.lock().unwrap())
}

/// The message of the only failure.
fn error(source: &str) -> String {
    match &run(source, lab().0, &Cancel::default())[..] {
        [Failure::Error(error)] => error.to_string(),
        other => panic!("{source}: {other:?}"),
    }
}

#[test]
fn keys_are_returned() {
    let (lab, _) = lab();
    let source = r#"
        if wait_key("go on?") == "y" { print("yes"); }
        wait_key();
    "#;
    assert_eq!(run(source, lab.clone(), &Cancel::default()), []);
    let printed = lab.printed.borrow();
    assert_eq!(*printed, ["go on?", "yes", "Press a key to continue"]);
}

#[test]
fn collapses_and_expands() {
    let (lab, _) = lab();
    let source = r#"let i = instrument("fake"); i.collapse(); i.expand();"#;
    assert_eq!(run(source, lab.clone(), &Cancel::default()), []);
    assert_eq!(*lab.collapsed.borrow(), [(None, true), (None, false)]);
}

#[test]
fn sweep() {
    let (lab, fake) = lab();
    let source = r#"
        let supply = instrument("fake");
        on_stop(|| supply.set("volts", 0));
        prompt("ready?");
        for i in 1..=3 {
            supply.set("volts", i * 0.5);
            sleep(0.01);
            record(#{ set: i * 0.5, half: supply.read("half"), ok: true });
        }
        print("done");
    "#;
    assert_eq!(run(source, lab.clone(), &Cancel::default()), []);
    assert_eq!(log(&fake), ["volts 0.5", "volts 1", "volts 1.5", "volts 0"]);
    assert_eq!(*lab.printed.borrow(), ["ready?", "done"]);
    let rows = lab.rows.borrow();
    assert_eq!(rows.len(), 3);
    let names: Vec<_> = rows[2].iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["time", "half", "ok", "set"]);
    assert_eq!(rows[2][1].1, Value::Number(0.75));
    assert_eq!(rows[2][2].1, Value::Bool(true));
}

#[test]
fn cleanup_runs_after_errors() {
    for problem in [
        r#"throw "no";"#,
        r#"s.read("lost");"#,
        r#"unknown_function();"#,
        r#"let a = []; a[5];"#,
    ] {
        let (lab, fake) = lab();
        let source = format!(
            r#"let s = instrument("fake");
               on_stop(|| s.set("volts", 0));
               on_stop(|| throw "broken");
               on_stop(|| s.set("volts", 1));
               {problem}
               s.set("volts", 9);"#
        );
        let failures = run(&source, lab, &Cancel::default());
        assert!(
            matches!(&failures[..], [Failure::Error(_), Failure::Cleanup(_)]),
            "{failures:?}"
        );
        assert_eq!(log(&fake), ["volts 1", "volts 0"], "{problem}");
    }
}

#[test]
fn cancelling_stops_everything_but_the_cleanup() {
    for busy in [
        "loop { }",
        "sleep(60);",
        r#"s.read("never");"#,
        r#"loop { try { s.read("never"); } catch { } }"#,
    ] {
        let (lab, fake) = lab();
        let source = format!(
            r#"let s = instrument("fake");
               on_stop(|| {{ sleep(0.05); s.set("volts", 0); }});
               {busy}"#
        );
        let cancel = Cancel::default();
        let other = cancel.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            other.cancel();
        });
        let start = Instant::now();
        assert_eq!(run(&source, lab, &cancel), [Failure::Stopped], "{busy}");
        assert!(start.elapsed() < Duration::from_secs(10), "{busy}");
        assert_eq!(log(&fake), ["volts 0"], "{busy}");
    }
}

#[test]
fn mistakes_are_found_before_the_script_starts() {
    for mistake in ["let x = ;", "print(undefined);"] {
        let (lab, fake) = lab();
        let source = format!(r#"instrument("fake").set("volts", 1); {mistake}"#);
        let failures = run(&source, lab, &Cancel::default());
        assert!(matches!(failures[..], [Failure::Error(_)]), "{failures:?}");
        assert!(log(&fake).is_empty(), "{mistake}");
    }
}

#[test]
fn errors_are_helpful() {
    let unknown = error("let s = instrument(\"fake\");\ns.read(\"amps\");");
    assert!(unknown.contains("only volts, half"), "{unknown}");
    assert!(unknown.contains("line 2"), "{unknown}");
    let driver = error(r#"instrument("other");"#);
    assert!(
        driver.contains("\"other\", the names are \"left\""),
        "{driver}"
    );
    let columns = error("record(#{ a: 1 }); record(#{ b: 1 });");
    assert!(columns.contains("same columns: a"), "{columns}");
    for source in ["record(#{ time: 1 });", "record(#{ a: [] });", "sleep(-1);"] {
        error(source);
    }
}

#[test]
fn failures_know_their_line() {
    for (source, line) in [
        ("let a = 1;\nlet b = ;", 2),
        ("let a = 1;\n\nthrow \"no\";", 3),
        ("fn f() {\n  sleep(-1);\n}\nf();", 2),
        ("let s = instrument(\"fake\");\ns.read(\"amps\");", 2),
        ("on_stop(||\n  throw \"no\");", 2),
    ] {
        let failures = run(source, lab().0, &Cancel::default());
        assert_eq!(failures.len(), 1, "{source}");
        assert_eq!(failures[0].line(), Some(line), "{source}: {failures:?}");
    }
}

#[test]
fn address_selects_one_of_several() {
    let (lab, _) = lab();
    let second = Arc::new(Fake::default());
    lab.devices
        .send_modify(|devices| devices.push(entry(1, &second)));
    let cancel = Cancel::default();
    let failures = run(r#"instrument("fake");"#, lab.clone(), &cancel);
    assert!(failures[0].to_string().contains("tcp://host1:1"));
    let source = r#"instrument("fake", "host1:1").set("volts", 3);"#;
    assert_eq!(run(source, lab, &cancel), []);
    assert_eq!(log(&second), ["volts 3"]);
}

fn with_serial(serial: &str) -> Arc<Fake> {
    Arc::new(Fake {
        serial: Some(serial.into()),
        ..Fake::default()
    })
}

#[test]
fn name_selects_one_of_several() {
    let (lab, _) = lab();
    let (left, right) = (with_serial("L1"), with_serial("R1"));
    lab.devices
        .send_replace(vec![entry(0, &right), entry(1, &left)]);
    let cancel = Cancel::default();
    let source = r#"
        instrument("left").set("volts", 1);
        instrument("right").set("volts", 2);
    "#;
    assert_eq!(run(source, lab.clone(), &cancel), []);
    assert_eq!(
        (log(&left), log(&right)),
        (vec!["volts 1".into()], vec!["volts 2".into()])
    );

    // Two that cannot be told apart.
    lab.devices
        .send_modify(|devices| devices.push(entry(2, &with_serial("L1"))));
    let failures = run(r#"instrument("left");"#, lab, &cancel);
    assert!(failures[0].to_string().contains("several"), "{failures:?}");
}

#[test]
fn waits_until_all_are_identified() {
    let (lab, first) = lab();
    let with_state = |state| DeviceEntry {
        state,
        ..entry(1, &first)
    };
    lab.devices
        .send_modify(|devices| devices.push(with_state(DeviceState::Probing)));
    let devices = lab.devices.clone();
    let second = entry(1, &Arc::new(Fake::default()));
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        devices.send_modify(|devices| devices[1] = second);
    });
    let source = r#"instrument("fake").set("volts", 1);"#;
    let failures = run(source, lab.clone(), &Cancel::default());
    assert!(failures[0].to_string().contains("several"), "{failures:?}");
    assert!(log(&first).is_empty());

    // Something else on USB does not count, but an entered address does.
    let unknown = DeviceState::Unidentified { error: None };
    lab.devices
        .send_modify(|devices| devices[1] = with_state(unknown));
    assert_eq!(run(source, lab.clone(), &Cancel::default()), []);
    lab.devices
        .send_modify(|devices| devices[1].candidate.driver = Some("fake"));
    let failures = run(source, lab, &Cancel::default());
    assert!(failures[0].to_string().contains("several"), "{failures:?}");
}
