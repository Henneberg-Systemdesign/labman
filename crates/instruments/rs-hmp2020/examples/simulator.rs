// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Pretends to be a HMP2020 with 10 Ω at both channels, on a local TCP port.
//!
//! Run it, then start the application with `LABMAN_SERIAL_PORTS=` and enter
//! the printed address.

#[path = "../tests/fake/mod.rs"]
mod fake;

fn main() {
    let (address, supply) = fake::start();
    println!("{address}");
    let mut seen = 0;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let supply = supply.lock().unwrap();
        for command in &supply.commands[seen..] {
            println!("{command}");
        }
        seen = supply.commands.len();
    }
}
