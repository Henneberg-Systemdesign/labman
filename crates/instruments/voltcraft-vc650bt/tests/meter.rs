// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! The driver against a simulated meter.
#![cfg(unix)]

mod fake;

use std::{
    any::Any,
    sync::Arc,
    thread::sleep,
    time::{Duration, Instant},
};

use labman_core::{Address, Cancel, Candidate, Driver, Instrument, ParameterError, UsbId, Value};
use voltcraft_vc650bt::{
    Meter, VoltcraftVc650btDriver,
    protocol::{Command, Function, Reading},
};

fn connect(path: String) -> Option<Arc<dyn Instrument>> {
    let candidate = Candidate {
        address: Address::Serial(path),
        usb: None,
        driver: None,
    };
    assert!(VoltcraftVc650btDriver.matches(&candidate));
    VoltcraftVc650btDriver.probe(&candidate).unwrap()
}

fn meter(instrument: &Arc<dyn Instrument>) -> &Meter {
    let any: &dyn Any = &**instrument;
    any.downcast_ref().unwrap()
}

fn wait_for(meter: &Meter, what: &str, check: impl Fn(Option<Reading>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(6);
    while !check(*meter.reading().borrow()) {
        assert!(Instant::now() < deadline, "timeout waiting for: {what}");
        sleep(Duration::from_millis(20));
    }
}

#[test]
fn commands_arrive_in_order() {
    let (path, fake) = fake::start();
    let instrument = connect(path).expect("not recognised");
    let meter = meter(&instrument);
    wait_for(meter, "reading", |r| {
        r.is_some_and(|r| r.main() == " 1.2345" && !r.manual())
    });
    assert!(
        fake.lock().unwrap().commands.is_empty(),
        "probing must only listen"
    );

    meter.send(Command::Range);
    meter.send(Command::Range);
    meter.send(Command::Hold);
    meter.send(Command::Shift);
    wait_for(meter, "all commands", |r| {
        r.is_some_and(|r| {
            r.manual()
                && r.full_scale() == "40"
                && r.main() == " 01.234"
                && r.hold()
                && r.function() == Function::VoltsAcDc
        })
    });
    meter.send(Command::AutoRange);
    wait_for(meter, "auto range", |r| r.is_some_and(|r| !r.manual()));
    assert_eq!(
        fake.lock().unwrap().commands,
        [0x46, 0x46, 0x4A, 0x4C, 0x47]
    );
}

#[test]
fn silence_is_not_a_lost_connection() {
    let (path, fake) = fake::start();
    fake.lock().unwrap().silent = true;
    assert!(connect(path.clone()).is_none());

    fake.lock().unwrap().silent = false;
    let instrument = connect(path).expect("not recognised");
    fake.lock().unwrap().silent = true;
    wait_for(meter(&instrument), "silence", |r| r.is_none());
    assert!(instrument.is_alive());
    fake.lock().unwrap().silent = false;
    wait_for(meter(&instrument), "new data", |r| r.is_some());

    instrument.close();
    let deadline = Instant::now() + Duration::from_secs(2);
    while instrument.is_alive() {
        assert!(Instant::now() < deadline, "still running");
        sleep(Duration::from_millis(20));
    }
}

#[test]
fn only_claims_its_usb_bridge() {
    let candidate = |address, pid| Candidate {
        address,
        usb: Some(UsbId {
            vid: 0x10C4,
            pid,
            serial: None,
            product: None,
            port: None,
        }),
        driver: None,
    };
    let hid = || Address::Hid("/dev/hidraw0".into());
    let serial = Address::Serial("/dev/ttyUSB0".into());
    assert!(VoltcraftVc650btDriver.matches(&candidate(hid(), 0xEA80)));
    assert!(!VoltcraftVc650btDriver.matches(&candidate(hid(), 0x0001)));
    assert!(!VoltcraftVc650btDriver.matches(&candidate(serial, 0xEA60)));
}

#[test]
fn parameters_set_and_read() {
    let (path, fake) = fake::start();
    let instrument = connect(path).expect("not recognised");
    let cancel = Cancel::default();
    let set = |name: &str, on| instrument.set(name, &Value::Bool(on), &cancel);
    let read = |name: &str| instrument.read(name, &cancel);

    // Never the value from before.
    for volts in [0.5, -1.25, 3.0] {
        fake.lock().unwrap().volts = volts;
        assert_eq!(read("reading"), Ok(Value::Number(volts)));
    }
    assert_eq!(read("unit"), Ok(Value::Text("V".into())));
    assert_eq!(read("function"), Ok(Value::Text("DC voltage".into())));

    set("hold", false).unwrap();
    assert!(fake.lock().unwrap().commands.is_empty());
    set("hold", true).unwrap();
    assert!(matches!(read("reading"), Err(ParameterError::Failed(_))));
    set("hold", false).unwrap();
    set("auto_range", false).unwrap();
    set("auto_range", true).unwrap();
    assert_eq!(fake.lock().unwrap().commands, [0x4A, 0x4A, 0x46, 0x47]);

    assert_eq!(set("reading", true), Err(ParameterError::ReadOnly));
    assert_eq!(read("volts"), Err(ParameterError::Unknown));

    fake.lock().unwrap().silent = true;
    sleep(Duration::from_millis(300));
    assert!(matches!(read("reading"), Err(ParameterError::Failed(_))));
    instrument.close();
    while instrument.is_alive() {
        sleep(Duration::from_millis(20));
    }
    assert_eq!(read("reading"), Err(ParameterError::Lost));
}
