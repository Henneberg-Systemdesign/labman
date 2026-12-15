// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! The driver against a simulated supply.
#![cfg(unix)]

mod fake;

use std::{
    any::Any,
    sync::{Arc, Mutex},
    thread::sleep,
    time::{Duration, Instant},
};

use fake::Fake;
use korad_ka3005p::{KoradKa3005pDriver, State, Supply, protocol::Quantity::*};
use labman_core::{Address, Candidate, Driver, Instrument};

fn connect() -> (Arc<dyn Instrument>, Arc<Mutex<Fake>>) {
    let (path, fake) = fake::start();
    let candidate = Candidate {
        address: Address::Serial(path),
        usb: None,
        driver: None,
    };
    let instrument = KoradKa3005pDriver.probe(&candidate).unwrap();
    (instrument.expect("not recognised"), fake)
}

fn supply(instrument: &Arc<dyn Instrument>) -> &Supply {
    let any: &dyn Any = &**instrument;
    any.downcast_ref().unwrap()
}

fn wait_for(supply: &Supply, what: &str, condition: impl Fn(&State) -> bool) {
    let state = supply.state();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition(&state.borrow()) {
        assert!(
            Instant::now() < deadline,
            "timeout: {what}: {:?}",
            *state.borrow()
        );
        sleep(Duration::from_millis(10));
    }
}

fn commands(fake: &Mutex<Fake>) -> Vec<String> {
    std::mem::take(&mut fake.lock().unwrap().commands)
}

#[test]
fn connecting_changes_nothing() {
    let (instrument, fake) = connect();
    let state = *supply(&instrument).state().borrow();
    assert_eq!((state.voltage, state.current), (Some(500), Some(1000)));
    assert!(!state.status.output());
    sleep(Duration::from_millis(700));
    instrument.close();
    sleep(Duration::from_millis(300));
    assert!(commands(&fake).is_empty());
    assert!(!instrument.is_alive());
}

#[test]
fn output_and_regulation_mode() {
    let (instrument, _fake) = connect();
    let supply = supply(&instrument);
    supply.set_output(true);
    wait_for(supply, "constant voltage", |s| {
        s.status.output() && s.status.constant_voltage() && s.measured_voltage == 500
    });
    supply.adjust(Voltage, 1500);
    wait_for(supply, "constant current", |s| {
        !s.status.constant_voltage() && s.measured_current == 1000
    });
    supply.set_output(false);
    wait_for(supply, "off", |s| {
        !s.status.output() && s.measured_voltage == 0
    });
}

#[test]
fn fast_turns_are_neither_lost_nor_queued() {
    let (instrument, fake) = connect();
    let supply = supply(&instrument);
    for _ in 0..200 {
        supply.adjust(Voltage, 1);
        sleep(Duration::from_millis(2));
    }
    wait_for(supply, "setting", |s| s.voltage == Some(700));
    sleep(Duration::from_millis(700));
    assert_eq!(supply.state().borrow().voltage, Some(700));
    assert_eq!(fake.lock().unwrap().volts, 7.0);
    assert!(commands(&fake).len() < 30);
}

#[test]
fn settings_stay_within_limits() {
    let (instrument, fake) = connect();
    let supply = supply(&instrument);
    supply.adjust(Voltage, 99_999);
    supply.adjust(Current, -99_999);
    sleep(Duration::from_millis(700));
    let fake = fake.lock().unwrap();
    assert_eq!((fake.volts, fake.amps), (30.0, 0.0));
}

#[test]
fn recall_switches_off_and_waits_for_settings() {
    let (instrument, fake) = connect();
    let supply = supply(&instrument);
    supply.set_output(true);
    wait_for(supply, "on", |s| s.status.output());
    commands(&fake);

    supply.recall(4);
    // Until the new settings are known, these must have no effect.
    supply.adjust(Voltage, 100);
    supply.set_output(true);
    wait_for(supply, "recalled", |s| {
        (s.voltage, s.current, s.memory) == (Some(2400), Some(100), Some(4))
    });
    wait_for(supply, "off", |s| !s.status.output());
    assert_eq!(commands(&fake), ["OUT0", "RCL4"]);

    supply.adjust(Voltage, -100);
    wait_for(supply, "modified", |s| s.memory.is_none());
}

#[test]
fn off_wins_over_everything_waiting() {
    let (instrument, fake) = connect();
    let supply = supply(&instrument);
    supply.set_ocp(true);
    supply.set_output(true);
    supply.adjust(Voltage, 1);
    supply.set_output(false);
    sleep(Duration::from_millis(700));
    let commands = commands(&fake);
    assert!(!fake.lock().unwrap().output);
    let off = commands.iter().position(|c| c == "OUT0").unwrap();
    assert!(!commands[off..].contains(&"OUT1".into()), "{commands:?}");
}

#[test]
fn other_instruments_are_rejected() {
    use serialport::{SerialPort, TTYPort};
    let (_line, mut computer) = TTYPort::pair().unwrap();
    computer.set_exclusive(false).unwrap();
    let path = computer.name().unwrap();
    let _keep_open = std::fs::File::open(&path).unwrap();
    drop(computer);
    let candidate = Candidate {
        address: Address::Serial(path),
        usb: None,
        driver: None,
    };
    assert!(KoradKa3005pDriver.probe(&candidate).unwrap().is_none());
}
