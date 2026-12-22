// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Against a real oscilloscope, since there is no simulator for the remote
//! front panel. Ignored unless asked for:
//!
//!     RTB2004_ADDRESS=192.168.1.4 cargo test -p labman-rs-rtb2004 --test live -- --ignored
//!
//! Switches channel 2 and changes its scale, and puts both back. Set
//! `FRONT_SVG_DIR` to keep a picture of the front.

use std::{
    any::Any,
    sync::Arc,
    thread::sleep,
    time::{Duration, Instant},
};

use dioxus::prelude::*;
use labman_core::{Address, Cancel, Candidate, Driver, Instrument, Value};
use rs_rtb2004::{Access, Front, Input, RsRtb2004Driver, Scope, Screen, layout::LIGHTS};

fn connect() -> Arc<dyn Instrument> {
    let address = std::env::var("RTB2004_ADDRESS").expect("RTB2004_ADDRESS is not set");
    let address = if address.contains(':') {
        address
    } else {
        format!("{address}:5025")
    };
    let candidate = Candidate {
        address: Address::Tcp(address),
        usb: None,
        driver: Some("rs-rtb2004"),
    };
    let instrument = RsRtb2004Driver.probe(&candidate).unwrap();
    instrument.expect("not an RTB2004")
}

fn scope(instrument: &Arc<dyn Instrument>) -> &Scope {
    let any: &dyn Any = &**instrument;
    any.downcast_ref().unwrap()
}

fn wait(what: &str, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < deadline, "no {what}");
        sleep(Duration::from_millis(20));
    }
}

#[component]
fn Test(screen: Screen) -> Element {
    rsx! {
        Front { screen, oninput: |_| {} }
    }
}

#[test]
#[ignore = "needs an oscilloscope"]
fn operates_the_oscilloscope() {
    let instrument = connect();
    let scope = scope(&instrument);
    let screen = scope.screen();
    wait("remote front panel", || {
        let screen = screen.borrow();
        screen.access == Access::Granted && !screen.url.is_empty()
    });

    let cancel = Cancel::default();
    let read = |name: &str| instrument.read(name, &cancel).unwrap();
    let enabled = read("ch2.enabled");
    let scale = read("ch2.scale");
    let lit = || {
        let light = LIGHTS.iter().position(|(id, _)| *id == "CH2").unwrap();
        screen.borrow().lights[light] != [0, 0, 0]
    };

    // The key switches it on, or selects it.
    if enabled == Value::Bool(false) {
        scope.send(Input::Press("CH2"));
        scope.send(Input::Release("CH2"));
        wait("channel 2", || read("ch2.enabled") == Value::Bool(true));
    }
    wait("light of channel 2", lit);
    scope.send(Input::Turn("VSCALE", 1));
    wait("smaller scale", || {
        read("ch2.scale").number().unwrap() < scale.number().unwrap()
    });

    if let Ok(dir) = std::env::var("FRONT_SVG_DIR") {
        let mut dom = VirtualDom::new_with_props(
            Test,
            TestProps {
                screen: screen.borrow().clone(),
            },
        );
        dom.rebuild_in_place();
        std::fs::write(format!("{dir}/rtb2004.svg"), dioxus::ssr::render(&dom)).unwrap();
    }

    instrument.set("ch2.scale", &scale, &cancel).unwrap();
    instrument.set("ch2.enabled", &enabled, &cancel).unwrap();
    instrument.close();
    wait("end", || !instrument.is_alive());
}
