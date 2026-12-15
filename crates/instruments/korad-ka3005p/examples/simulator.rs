// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Pretends to be a KA3005P with a 10 Ω load on a pseudo terminal.
//!
//! Run it, then start the application with the printed environment variable.

#[cfg(unix)]
#[path = "../tests/fake/mod.rs"]
mod fake;

#[cfg(unix)]
fn main() {
    let (path, supply) = fake::start();
    println!("LABMAN_SERIAL_PORTS={path}");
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

#[cfg(not(unix))]
fn main() {
    eprintln!("The simulator needs pseudo terminals, which only exist on Unix.");
}
