// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! The whole path from attached port to decoded display, on a pseudo terminal.
#![cfg(unix)]

use std::{
    fs::File,
    io::Write,
    sync::{Arc, Mutex},
    thread::{self, sleep},
    time::{Duration, Instant},
};

use labman_core::{
    Address, Cancel, Candidate, DeviceState, DiscoverySource, Driver, Manager, ParameterError,
    Value,
};
use peaktech_4390::{Meter, PeakTech4390Driver, protocol::Position};
use serialport::{SerialPort, TTYPort};

const FRAME: [u8; 10] = [0xA5, 0xA5, 0x06, 0x55, 0x9B, 0x2F, 0x07, 0x00, 0x04, 0x00];

#[derive(Clone, Default)]
struct Attached(Arc<Mutex<Vec<Candidate>>>);

impl DiscoverySource for Attached {
    fn scan(&mut self) -> Vec<Candidate> {
        self.0.lock().unwrap().clone()
    }
}

/// The meter's end of the line. The other end is kept open as well, or else
/// writing would fail whenever the application does not have the port open.
struct Line(TTYPort, #[expect(dead_code)] File);

impl Line {
    fn send(&mut self, bytes: &[u8]) {
        self.0.write_all(bytes).unwrap();
    }
}

/// Returns the line, and what discovery would find.
fn plug() -> (Line, Candidate) {
    let (meter, mut computer) = TTYPort::pair().unwrap();
    computer.set_exclusive(false).unwrap();
    let path = computer.name().unwrap();
    // Unlike `computer`, this does not lock the port.
    let keep_open = File::open(&path).unwrap();
    let candidate = Candidate {
        address: Address::Serial(path),
        usb: None,
        driver: None,
    };
    (Line(meter, keep_open), candidate)
}

fn wait_for(what: &str, mut step: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(12);
    while !step() {
        assert!(Instant::now() < deadline, "timeout waiting for: {what}");
        sleep(Duration::from_millis(150));
    }
}

fn state(manager: &Manager) -> Option<DeviceState> {
    let devices = manager.devices();
    let devices = devices.borrow();
    devices.first().map(|d| d.state.clone())
}

fn meter_display(manager: &Manager) -> Option<peaktech_4390::protocol::Display> {
    let Some(DeviceState::Ready(instrument)) = state(manager) else {
        return None;
    };
    let any: &dyn std::any::Any = &*instrument;
    *any.downcast_ref::<Meter>()?.display().borrow()
}

#[test]
fn meter_comes_and_goes() {
    let attached = Attached::default();
    let manager = Manager::start(
        vec![Arc::new(PeakTech4390Driver)],
        vec![Box::new(attached.clone())],
    );
    assert!(state(&manager).is_none());

    // Plugged in while the meter is off: cannot be identified yet.
    let (mut line, candidate) = plug();
    attached.0.lock().unwrap().push(candidate);
    wait_for("unidentified", || {
        matches!(
            state(&manager),
            Some(DeviceState::Unidentified { error: None })
        )
    });

    // Switched on later.
    wait_for("identified", || {
        line.send(&FRAME);
        meter_display(&manager).is_some()
    });
    let display = meter_display(&manager).unwrap();
    assert_eq!(display.counts(), Some(1234));
    assert_eq!(display.position(), Some(Position::VoltsDc));

    // Switched off: still connected, but nothing to show.
    wait_for("silence", || meter_display(&manager).is_none());
    assert!(matches!(state(&manager), Some(DeviceState::Ready(_))));

    // Connection lost before discovery notices, then unplugged and plugged in
    // again.
    drop(line);
    wait_for("connection loss", || {
        !matches!(state(&manager), Some(DeviceState::Ready(_)))
    });
    attached.0.lock().unwrap().clear();
    wait_for("removal", || state(&manager).is_none());
    let (mut line, candidate) = plug();
    attached.0.lock().unwrap().push(candidate);
    wait_for("identified again", || {
        line.send(&FRAME);
        meter_display(&manager).is_some()
    });
}

#[test]
fn other_devices_are_left_alone() {
    let attached = Attached::default();
    let (mut line, candidate) = plug();
    attached.0.lock().unwrap().push(candidate.clone());
    let manager = Manager::start(
        vec![Arc::new(PeakTech4390Driver)],
        vec![Box::new(attached.clone())],
    );
    wait_for("rejection", || {
        line.send(b"ets Jun  8 2016 00:22:57\r\n\xA5\xA5garbage!");
        matches!(state(&manager), Some(DeviceState::Unidentified { .. }))
    });

    manager.set_ignored(&candidate, true);
    wait_for("ignored", || state(&manager) == Some(DeviceState::Ignored));
    // Would be recognised now, but must not be touched.
    for _ in 0..30 {
        line.send(&FRAME);
        sleep(Duration::from_millis(150));
        assert!(state(&manager) == Some(DeviceState::Ignored));
    }

    manager.set_ignored(&candidate, false);
    wait_for("identified", || {
        line.send(&FRAME);
        meter_display(&manager).is_some()
    });
}

#[test]
fn parameters_are_read() {
    let (mut line, candidate) = plug();
    let frame = Arc::new(Mutex::new(FRAME));
    let sent = frame.clone();
    // Stops when the test sets the sync byte to 0.
    thread::spawn(move || {
        loop {
            let frame = *sent.lock().unwrap();
            if frame[0] == 0 {
                break;
            }
            line.send(&frame);
            sleep(Duration::from_millis(150));
        }
        // Still plugged in.
        sleep(Duration::from_secs(60));
    });
    let meter = PeakTech4390Driver.probe(&candidate).unwrap();
    let meter = meter.expect("not recognised");
    let cancel = Cancel::default();
    let read = |name: &str| meter.read(name, &cancel);
    let change = |byte: usize, value| frame.lock().unwrap()[byte] = value;

    assert_eq!(read("value"), Ok(Value::Number(12.34)));
    assert_eq!(read("unit"), Ok(Value::Text("V".into())));
    assert_eq!(read("function"), Ok(Value::Text("DC voltage".into())));
    assert_eq!(read("auto_range"), Ok(Value::Bool(true)));
    assert_eq!(read("hold"), Ok(Value::Bool(false)));
    // Never the value from before.
    change(2, 0x86);
    assert_eq!(read("value"), Ok(Value::Number(-12.34)));
    change(7, 0x80);
    assert_eq!(read("value"), Ok(Value::Number(-0.01234)));

    let failed = |result| matches!(result, Err(ParameterError::Failed(_)));
    change(9, 0x02);
    assert!(failed(read("value")));
    change(9, 0x00);
    change(6, 0x17);
    assert_eq!(read("hold"), Ok(Value::Bool(true)));
    assert!(failed(read("value")));

    let set = |name: &str| meter.set(name, &Value::Bool(false), &cancel);
    assert_eq!(set("hold"), Err(ParameterError::ReadOnly));
    assert_eq!(set("volts"), Err(ParameterError::Unknown));
    assert_eq!(read("volts"), Err(ParameterError::Unknown));

    change(0, 0);
    sleep(Duration::from_millis(400));
    assert!(failed(read("value")));
    meter.close();
    while meter.is_alive() {
        sleep(Duration::from_millis(20));
    }
    assert_eq!(read("value"), Err(ParameterError::Lost));
}
