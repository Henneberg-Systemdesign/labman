// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! The driver against a simulated supply.

mod fake;

use std::{
    any::Any,
    net::{SocketAddr, TcpListener},
    sync::{Arc, Mutex},
    thread::sleep,
    time::{Duration, Instant},
};

use fake::Fake;
use labman_core::{
    Address, Cancel, Candidate, DeviceState, Driver, Instrument, Manager, NetworkAddresses,
    ParameterError, Value,
};
use rs_hmp2020::{RsHmp2020Driver, State, Supply, protocol::Quantity::*};

fn candidate(address: SocketAddr) -> Candidate {
    Candidate {
        address: Address::Tcp(address.to_string()),
        usb: None,
        driver: Some("rs-hmp2020"),
    }
}

fn connect() -> (Arc<dyn Instrument>, Arc<Mutex<Fake>>) {
    let (address, fake) = fake::start();
    let instrument = RsHmp2020Driver.probe(&candidate(address)).unwrap();
    (instrument.expect("not recognised"), fake)
}

fn supply(instrument: &Arc<dyn Instrument>) -> &Supply {
    let any: &dyn Any = &**instrument;
    any.downcast_ref().unwrap()
}

fn wait(what: &str, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < deadline, "timeout: {what}");
        sleep(Duration::from_millis(5));
    }
}

fn wait_for(supply: &Supply, what: &str, condition: impl Fn(&State) -> bool) {
    let state = supply.state();
    wait(what, || condition(&state.borrow()));
}

fn commands(fake: &Mutex<Fake>) -> Vec<String> {
    std::mem::take(&mut fake.lock().unwrap().commands)
}

#[test]
fn connecting_changes_nothing() {
    let (instrument, fake) = connect();
    let [first, second] = supply(&instrument).state().borrow().channels;
    assert_eq!((first.voltage, first.current), (5_000, 10_000));
    assert_eq!((second.voltage, second.current), (12_000, 5_000));
    assert_eq!((first.max_current, second.max_current), (100_100, 50_100));
    sleep(Duration::from_millis(300));
    instrument.close();
    wait("closed", || !instrument.is_alive());
    wait("local", || fake.lock().unwrap().commands.len() == 2);
    assert_eq!(commands(&fake), ["SYST:MIX", "SYST:LOC"]);
}

#[test]
fn output_switches_selected_channels() {
    let (instrument, _fake) = connect();
    let supply = supply(&instrument);
    supply.set_selected(1, true);
    supply.set_output(true);
    wait_for(supply, "constant current", |s| {
        s.output && s.channels[1].condition.constant_current()
    });
    wait_for(supply, "measured", |s| {
        (
            s.channels[1].measured_voltage,
            s.channels[1].measured_current,
        ) == (5_000, 5_000)
    });
    assert_eq!(supply.state().borrow().channels[0].measured_voltage, 0);

    supply.set_selected(0, true);
    wait_for(supply, "first channel", |s| {
        s.channels[0].measured_voltage == 5_000 && !s.channels[0].condition.constant_current()
    });
    supply.set_output(false);
    wait_for(supply, "off", |s| {
        !s.output && s.channels.iter().all(|c| c.measured_voltage == 0)
    });
}

#[test]
fn settings_go_to_their_channel_and_stay_within_limits() {
    let (instrument, fake) = connect();
    let supply = supply(&instrument);
    supply.adjust(0, Voltage, 99_999);
    supply.adjust(1, Voltage, -99_999);
    supply.adjust(0, Current, 999_999);
    supply.adjust(1, Current, -999_999);
    sleep(Duration::from_millis(300));
    let channels = fake.lock().unwrap().channels;
    assert_eq!((channels[0].volts, channels[0].amps), (32.05, 10.01));
    assert_eq!((channels[1].volts, channels[1].amps), (0.0, 0.001));
}

#[test]
fn fast_turns_are_not_lost() {
    let (instrument, fake) = connect();
    let supply = supply(&instrument);
    for _ in 0..500 {
        supply.adjust(1, Voltage, 1);
        sleep(Duration::from_millis(1));
    }
    sleep(Duration::from_millis(300));
    assert_eq!(supply.state().borrow().channels[1].voltage, 12_500);
    assert_eq!(fake.lock().unwrap().channels[1].volts, 12.5);
}

#[test]
fn changes_at_the_supply_are_noticed() {
    let (instrument, fake) = connect();
    let supply = supply(&instrument);
    {
        let mut fake = fake.lock().unwrap();
        fake.channels[0].volts = 3.3;
        fake.channels[0].fuse = true;
        fake.channels[0].selected = true;
        fake.output = true;
    }
    wait_for(supply, "change", |s| {
        let c = &s.channels[0];
        s.output && c.selected && c.fuse && c.voltage == 3_300 && c.measured_voltage == 3_300
    });
}

#[test]
fn off_wins_over_everything_waiting() {
    let (instrument, fake) = connect();
    let supply = supply(&instrument);
    commands(&fake);
    supply.set_output(true);
    supply.adjust(0, Voltage, 1);
    supply.set_selected(0, true);
    supply.set_output(false);
    sleep(Duration::from_millis(300));
    let commands = commands(&fake);
    assert!(!fake.lock().unwrap().output);
    let off = commands.iter().position(|c| c == "OUTP:GEN 0").unwrap();
    assert!(
        !commands[off..].contains(&"OUTP:GEN 1".into()),
        "{commands:?}"
    );
}

#[test]
fn tripped_protections() {
    let (instrument, fake) = connect();
    let supply = supply(&instrument);
    supply.set_fuse(1, true);
    supply.set_selected(1, true);
    supply.set_output(true);
    wait_for(supply, "fuse", |s| {
        s.channels[1].condition.fuse_tripped() && !s.channels[1].selected
    });

    fake.lock().unwrap().channels[0].ovp_tripped = true;
    wait_for(supply, "OVP", |s| s.channels[0].condition.ovp_tripped());
    supply.set_selected(0, true);
    wait_for(supply, "reset", |s| {
        !s.channels[0].condition.ovp_tripped() && s.channels[0].measured_voltage == 5_000
    });
}

#[test]
fn silent_and_unreachable_addresses() {
    // Accepts connections, but does not answer.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    assert!(RsHmp2020Driver.probe(&candidate(address)).is_err());
    drop(listener);
    assert!(RsHmp2020Driver.probe(&candidate(address)).is_err());
}

#[test]
fn manager_follows_entered_addresses() {
    let (address, _fake) = fake::start();
    let addresses = NetworkAddresses::default();
    let manager = Manager::start(
        vec![Arc::new(RsHmp2020Driver)],
        vec![Box::new(addresses.clone())],
    );
    let devices = manager.devices();
    let entry = || (Address::Tcp(address.to_string()), "rs-hmp2020");

    addresses.set([entry(), entry()]);
    wait("connected", || {
        let devices = devices.borrow();
        matches!(&devices[..], [one] if matches!(one.state, DeviceState::Ready(_)))
    });
    addresses.set([(entry().0, "something-else")]);
    wait("removed", || devices.borrow().is_empty());
}

#[test]
fn parameters_set_and_read() {
    let (instrument, fake) = connect();
    let cancel = Cancel::default();
    let set = |name: &str, value: Value| instrument.set(name, &value, &cancel);
    let read = |name: &str| instrument.read(name, &cancel);
    let number = |value| Ok(Value::Number(value));

    set("ch2.voltage", Value::Number(3.3)).unwrap();
    set("ch2.current", Value::Number(1.0)).unwrap();
    set("ch2.selected", Value::Bool(true)).unwrap();
    set("output", Value::Bool(true)).unwrap();
    // Nothing that was measured before the last setting.
    assert_eq!(read("ch2.voltage_measured"), number(3.3));
    assert_eq!(read("ch2.current_measured"), number(0.33));
    for step in 1..50 {
        let volts = f64::from(step) / 10.0;
        set("ch2.voltage", Value::Number(volts)).unwrap();
        assert_eq!(read("ch2.voltage_measured"), number(volts));
    }
    set("ch2.current", Value::Number(0.1)).unwrap();
    assert_eq!(read("ch2.constant_current"), Ok(Value::Bool(true)));
    assert_eq!(fake.lock().unwrap().channels[0].volts, 5.0);

    for parameter in instrument.parameters() {
        let value = read(&parameter.name).expect(&parameter.name);
        let result = set(&parameter.name, value);
        let expected = if parameter.writable {
            Ok(())
        } else {
            Err(ParameterError::ReadOnly)
        };
        assert_eq!(result, expected, "{}", parameter.name);
    }
    for name in ["ch3.voltage", "ch0.voltage", "voltage", "ch1.", "ch1"] {
        assert_eq!(read(name), Err(ParameterError::Unknown), "{name}");
    }
}

#[test]
fn parameters_out_of_range_are_not_sent() {
    let (instrument, fake) = connect();
    wait("connected", || !fake.lock().unwrap().commands.is_empty());
    commands(&fake);
    for (name, value) in [
        ("ch1.voltage", Value::Number(33.0)),
        ("ch1.voltage", Value::Number(-1.0)),
        ("ch2.current", Value::Number(6.0)),
        ("ch1.voltage", Value::Bool(true)),
        ("output", Value::Number(1.0)),
    ] {
        let result = instrument.set(name, &value, &Cancel::default());
        assert!(matches!(result, Err(ParameterError::Invalid(_))), "{name}");
    }
    sleep(Duration::from_millis(300));
    assert!(commands(&fake).is_empty());
}

#[test]
fn errors_of_the_supply_are_reported() {
    let (instrument, fake) = connect();
    let set = || instrument.set("ch1.voltage", &Value::Number(1.0), &Cancel::default());
    set().unwrap();
    fake.lock().unwrap().errors = vec!["-222, \"Data out of range\"".into()];
    let result = set();
    assert!(
        matches!(&result, Err(ParameterError::Failed(e)) if e.contains("out of range")),
        "{result:?}"
    );
    assert_eq!(set(), Ok(()));
}

#[test]
fn parameters_of_a_closed_connection() {
    let (instrument, _fake) = connect();
    instrument.close();
    wait("closed", || !instrument.is_alive());
    let cancel = Cancel::default();
    let read = instrument.read("output", &cancel);
    assert_eq!(read, Err(ParameterError::Lost));
    let set = instrument.set("output", &Value::Bool(false), &cancel);
    assert_eq!(set, Err(ParameterError::Lost));
}
