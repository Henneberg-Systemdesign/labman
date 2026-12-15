// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Pretends to be a HMO1202 with signals at both channels, on a local TCP port.
//!
//! Run it, then start the application with `LABMAN_SERIAL_PORTS=` and enter
//! the printed address.

#[path = "../tests/fake/mod.rs"]
mod fake;

fn main() {
    let (address, scope) = fake::start();
    println!("{address}");
    let mut seen = 0;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let scope = scope.lock().unwrap();
        for command in &scope.commands[seen..] {
            println!("{command}");
        }
        seen = scope.commands.len();
    }
}
