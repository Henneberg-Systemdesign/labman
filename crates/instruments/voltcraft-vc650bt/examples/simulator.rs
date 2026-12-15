// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Pretends to be a VC650BT on a pseudo terminal.
//!
//! Run it, then start the application with the printed environment variable.

#[cfg(unix)]
#[path = "../tests/fake/mod.rs"]
mod fake;

#[cfg(unix)]
fn main() {
    let (path, meter) = fake::start();
    println!("LABMAN_SERIAL_PORTS={path}");
    let start = std::time::Instant::now();
    let mut seen = 0;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let mut meter = meter.lock().unwrap();
        meter.volts = 3.0 * (start.elapsed().as_secs_f64() / 5.0).sin();
        for command in &meter.commands[seen..] {
            println!("command {command:#04x}");
        }
        seen = meter.commands.len();
    }
}

#[cfg(not(unix))]
fn main() {
    eprintln!("The simulator needs pseudo terminals, which only exist on Unix.");
}
