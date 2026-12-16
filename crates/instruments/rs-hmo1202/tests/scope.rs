// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! The driver against a simulated oscilloscope.

mod fake;

use std::{
    any::Any,
    net::TcpListener,
    sync::{Arc, Mutex},
    thread::sleep,
    time::{Duration, Instant},
};

use fake::Fake;
use labman_core::{Address, Cancel, Candidate, Driver, Instrument, ParameterError, Value};
use rs_hmo1202::{Active, Control, Key, Knob, Menu, RsHmo1202Driver, Scope, Ui, handle};

struct Bench {
    instrument: Arc<dyn Instrument>,
    fake: Arc<Mutex<Fake>>,
    ui: Ui,
}

impl Bench {
    /// Waits until the first picture has arrived.
    fn new() -> Self {
        let (address, fake) = fake::start();
        let candidate = Candidate {
            address: Address::Tcp(address.to_string()),
            usb: None,
            driver: Some("rs-hmo1202"),
        };
        let instrument = RsHmo1202Driver.probe(&candidate).unwrap();
        let bench = Self {
            instrument: instrument.expect("not recognised"),
            fake,
            ui: Ui::default(),
        };
        let screen = bench.scope().screen();
        wait("picture", || screen.borrow().short_menu);
        bench.commands();
        bench
    }

    fn scope(&self) -> &Scope {
        let any: &dyn Any = &*self.instrument;
        any.downcast_ref().unwrap()
    }

    /// Like the front does it.
    fn control(&mut self, control: Control) {
        let scope = self.scope();
        let state = scope.state().borrow().clone();
        let screen = scope.screen().borrow().clone();
        let mut ui = self.ui;
        let (commands, active) = handle(control, &state, &screen, &mut ui);
        scope.send(commands, active);
        self.ui = ui;
    }

    fn press(&mut self, key: Key) {
        self.control(Control::Press(key));
    }

    fn turn(&mut self, knob: Knob, clicks: i32) {
        self.control(Control::Turn(knob, clicks));
    }

    fn wait(&self, what: &str, condition: impl Fn(&Fake) -> bool) {
        wait(what, || condition(&self.fake.lock().unwrap()));
    }

    fn wait_for(&self, header: &str, value: f64) {
        self.wait(&format!("{header} {value}"), |fake| {
            (fake.number(header) - value).abs() < 1e-9 * value.abs().max(1e-6)
        });
    }

    fn commands(&self) -> Vec<String> {
        std::mem::take(&mut self.fake.lock().unwrap().commands)
    }
}

fn wait(what: &str, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "timeout: {what}");
        sleep(Duration::from_millis(5));
    }
}

#[test]
fn connecting_only_borrows_the_dump_format() {
    let (address, fake) = fake::start();
    let candidate = Candidate {
        address: Address::Tcp(address.to_string()),
        usb: None,
        driver: None,
    };
    let instrument = RsHmo1202Driver.probe(&candidate).unwrap().unwrap();
    sleep(Duration::from_millis(500));
    instrument.close();
    wait("closed", || !instrument.is_alive());
    let commands = std::mem::take(&mut fake.lock().unwrap().commands);
    assert_eq!(commands, ["HCOP:LANG BMP", "HCOP:LANG PNG"]);
}

#[test]
fn channel_keys_select_before_they_switch_off() {
    let mut bench = Bench::new();
    bench.press(Key::Channel(2));
    // The vertical controls refer to the new channel at once.
    bench.turn(Knob::Volts, 1);
    bench.wait_for("CHAN2:SCAL", 1.0);
    bench.wait("both on", |f| f.active == 2 && f.get("CHAN1:STAT") == "1");

    bench.press(Key::Channel(1));
    bench.wait("selected", |f| f.active == 1 && f.get("CHAN2:STAT") == "1");
    bench.press(Key::Channel(1));
    bench.wait("off", |f| f.get("CHAN1:STAT") == "0");
    let screen = bench.scope().screen();
    wait("other one", || screen.borrow().active == Active::Channel(2));
}

#[test]
fn knobs() {
    let mut bench = Bench::new();
    bench.turn(Knob::VerticalPosition, 5);
    bench.wait_for("CHAN1:POS", 1.5);
    bench.turn(Knob::Level, -2);
    bench.wait_for("TRIG:A:LEV1", 1.29);
    bench.turn(Knob::Time, -1);
    bench.wait_for("TIM:SCAL", 2e-5);
    bench.turn(Knob::HorizontalPosition, 1);
    bench.wait_for("TIM:POS", -2e-6);
    bench.turn(Knob::Universal, 100);
    bench.wait_for("DISP:INT:WAV", 100.0);

    bench.press(Key::ScrollBar);
    bench.turn(Knob::Universal, -2);
    bench.wait_for("DISP:VSCR:POS", -1.0);
    bench.press(Key::ScrollBar);

    bench.press(Key::Menu(Menu::Cursor));
    bench.press(Key::CoarseFine);
    bench.turn(Knob::Universal, 1);
    bench.wait_for("CURS:Y2P", 3.4);
    bench.press(Key::Soft(1));
    bench.turn(Knob::Universal, 1);
    bench.wait_for("CURS:X2P", 8e-7);

    bench.press(Key::Zoom);
    bench.turn(Knob::Time, 1);
    bench.wait_for("TIM:ZOOM:SCAL", 2e-6);
    assert_eq!(bench.fake.lock().unwrap().number("TIM:SCAL"), 2e-5);
}

#[test]
fn fast_turns_are_not_lost() {
    let mut bench = Bench::new();
    for _ in 0..100 {
        bench.turn(Knob::VerticalPosition, 1);
        sleep(Duration::from_millis(3));
    }
    bench.wait_for("CHAN1:POS", 11.0);
    // The oscilloscope limits this, and the front has to follow.
    bench.turn(Knob::VerticalPosition, 100);
    bench.wait_for("CHAN1:POS", 15.0);
    let state = bench.scope().state();
    wait("limited", || {
        state.borrow().number("CHAN1:POS") == Some(15.0)
    });
}

#[test]
fn soft_keys_follow_the_menu() {
    let mut bench = Bench::new();
    // Short menu of the oscilloscope
    for index in [0, 2, 3, 4, 5] {
        bench.press(Key::Soft(index));
    }
    bench.wait("short menu", |f| f.get("CHAN1:POL") == "INV");
    assert_eq!(
        bench.commands(),
        ["CHAN1:COUP ACL", "CHAN1:BAND B20", "CHAN1:POL INV"]
    );
    bench.press(Key::Menu(Menu::Source));
    bench.press(Key::Soft(2));
    bench.press(Key::Soft(5));
    bench.wait("source", |f| f.get("TRIG:A:SOUR") == "EXT");
    bench.press(Key::MenuOff);

    // Nobody knows what the keys mean in a menu opened at the oscilloscope.
    bench.fake.lock().unwrap().active = 0;
    let screen = bench.scope().screen();
    wait("menu", || !screen.borrow().short_menu);
    bench.commands();
    bench.press(Key::Soft(0));
    sleep(Duration::from_millis(300));
    assert!(bench.commands().is_empty());
}

#[test]
fn trigger_and_acquisition() {
    let mut bench = Bench::new();
    assert!(bench.scope().state().borrow().triggered());
    bench.press(Key::RunStop);
    bench.wait("stopped", |f| f.get("ACQ:STAT") == "BRE");
    let state = bench.scope().state();
    wait("noticed", || !state.borrow().running());
    bench.press(Key::Single);
    wait("armed", || state.borrow().single());
    bench.press(Key::AutoNorm);
    bench.press(Key::Slope);
    bench.press(Key::Slope);
    bench.wait("slope", |f| {
        f.get("TRIG:A:MODE") == "AUTO" && f.get("TRIG:A:EDGE:SLOP") == "POS"
    });
}

#[test]
fn menus_fit_the_soft_keys_and_settings_exist() {
    let bench = Bench::new();
    let state = bench.scope().state().borrow().clone();
    for menu in [
        Menu::Intensity,
        Menu::Display,
        Menu::Cursor,
        Menu::Util,
        Menu::Probe(1),
        Menu::Probe(2),
        Menu::Type,
        Menu::Source,
        Menu::Filter,
        Menu::Acquire,
    ] {
        let items = menu.items();
        assert!((1..=6).contains(&items.len()), "{menu:?}");
        for item in items {
            let exists = !state.get(&item.header).is_empty();
            assert!(exists || item.label == "CLEAR", "{}", item.header);
        }
    }
}

#[test]
fn something_else_is_not_recognised() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let candidate = Candidate {
        address: Address::Tcp(address.to_string()),
        usb: None,
        driver: None,
    };
    assert!(RsHmo1202Driver.probe(&candidate).is_err());
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

#[test]
fn parameters_set_and_read() {
    let bench = Bench::new();
    let cancel = Cancel::default();
    let set = |name: &str, value: Value| bench.instrument.set(name, &value, &cancel);
    let read = |name: &str| bench.instrument.read(name, &cancel);

    for (name, value, command) in [
        ("ch2.enabled", Value::Bool(true), "CHAN2:STAT 1"),
        ("ch2.scale", Value::Number(0.5), "CHAN2:SCAL 5.000000E-1"),
        ("ch2.coupling", text("AC"), "CHAN2:COUP ACL"),
        ("ch1.bandwidth_limit", Value::Bool(true), "CHAN1:BAND B20"),
        ("time.scale", Value::Number(2e-5), "TIM:SCAL 2.000000E-5"),
        ("trigger.source", text("ch2"), "TRIG:A:SOUR CH2"),
        (
            "trigger.level",
            Value::Number(1.5),
            "TRIG:A:LEV2 1.500000E0",
        ),
        ("trigger.slope", text("rising"), "TRIG:A:EDGE:SLOP POS"),
        ("single", Value::Bool(true), "SING"),
        ("running", Value::Bool(false), "STOP"),
    ] {
        set(name, value.clone()).expect(name);
        // Already there when it returns.
        assert_eq!(bench.commands(), [command]);
        assert_eq!(read(name), Ok(value), "{name}");
    }
    assert_eq!(read("single"), Ok(Value::Bool(false)));

    for parameter in bench.instrument.parameters() {
        if !parameter.writable {
            let result = set(&parameter.name, Value::Number(1.0));
            assert_eq!(result, Err(ParameterError::ReadOnly), "{}", parameter.name);
            continue;
        }
        let value = read(&parameter.name).expect(&parameter.name);
        assert_eq!(set(&parameter.name, value), Ok(()), "{}", parameter.name);
    }
    for name in ["ch3.scale", "scale", "ch1", "ch1.", "level"] {
        assert_eq!(read(name), Err(ParameterError::Unknown), "{name}");
    }
}

#[test]
fn wrong_values_are_reported() {
    let bench = Bench::new();
    let cancel = Cancel::default();
    let set = |name: &str, value: Value| bench.instrument.set(name, &value, &cancel);
    for (name, value) in [
        ("ch1.coupling", text("DCL")),
        ("ch1.coupling", Value::Bool(true)),
        ("ch1.scale", text("1")),
        ("running", Value::Number(1.0)),
    ] {
        let result = set(name, value);
        assert!(matches!(result, Err(ParameterError::Invalid(_))), "{name}");
    }
    assert!(bench.commands().is_empty());
    // By the oscilloscope.
    let result = set("ch1.position", Value::Number(99.0));
    assert!(
        matches!(&result, Err(ParameterError::Failed(e)) if e.contains("out of range")),
        "{result:?}"
    );
    assert_eq!(set("ch1.position", Value::Number(1.0)), Ok(()));
    set("trigger.source", text("line")).unwrap();
    let result = set("trigger.level", Value::Number(1.0));
    assert!(matches!(result, Err(ParameterError::Failed(_))));
}

#[test]
fn measurements() {
    let bench = Bench::new();
    let cancel = Cancel::default();
    let read = |name: &str| bench.instrument.read(name, &cancel);
    let failed = |result| matches!(result, Err(ParameterError::Failed(_)));
    assert_eq!(read("ch1.peak_to_peak"), Ok(Value::Number(4.0)));
    bench.commands();
    // Nothing has to be changed for the same one.
    assert_eq!(read("ch1.peak_to_peak"), Ok(Value::Number(4.0)));
    assert!(bench.commands().is_empty());
    assert_eq!(read("ch1.frequency"), Ok(Value::Number(20e3)));
    assert!(failed(read("ch1.rise_time")));

    assert!(failed(read("ch2.mean")));
    let on = Value::Bool(true);
    bench.instrument.set("ch2.enabled", &on, &cancel).unwrap();
    assert_eq!(read("ch2.mean"), Ok(Value::Number(1.65)));
    assert_eq!(read("ch1.mean"), Ok(Value::Number(0.0)));

    bench.instrument.close();
    wait("closed", || !bench.instrument.is_alive());
    assert_eq!(read("ch1.mean"), Err(ParameterError::Lost));
    let fake = bench.fake.lock().unwrap();
    for (header, value) in [
        ("MEAS5:SOUR", "CH2"),
        ("MEAS5:MAIN", "DEL"),
        ("MEAS5:ENAB", "1"),
        ("MEAS6:SOUR", "CH1"),
        ("MEAS6:ENAB", "0"),
        ("HCOP:LANG", "PNG"),
    ] {
        assert_eq!(fake.get(header), value, "{header}");
    }
}
