// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Pretends to be a PeakTech 4390 on a pseudo terminal.
//!
//! Run it, then start the application with the printed environment variable.

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use serialport::{SerialPort, TTYPort};
    use std::{io::Write, thread::sleep, time::Duration};

    // Bytes 2 to 9 of some frames, see PROTOCOL.md.
    let frames: [(&str, [u8; 8]); 12] = [
        (
            "12.34 V DC",
            [0x06, 0x55, 0x9B, 0x2F, 0x07, 0x00, 0x04, 0x00],
        ),
        (
            "-439.0 mV DC, HOLD",
            [0xA6, 0x17, 0x3F, 0xFF, 0x1D, 0x80, 0x04, 0x00],
        ),
        (
            "230.1 V AC",
            [0x5A, 0x1B, 0x7F, 0x8D, 0x05, 0x00, 0x04, 0x00],
        ),
        (
            "230.1 V AC, MAX",
            [0x5A, 0x1B, 0x7F, 0x8D, 0x05, 0x00, 0x04, 0x02],
        ),
        ("23 °C", [0x00, 0x00, 0x50, 0x1B, 0x0F, 0x00, 0x40, 0x00]),
        ("OL MΩ", [0x02, 0x70, 0x6D, 0x08, 0x40, 0x20, 0x00, 0x00]),
        (
            "12.34 nF, REL",
            [0x00, 0x55, 0x9B, 0x2F, 0xA7, 0x04, 0x00, 0x00],
        ),
        (
            "0.612 V diode",
            [0x74, 0xFD, 0x0E, 0x55, 0x0B, 0x01, 0x04, 0x00],
        ),
        ("50.00 Hz", [0x30, 0x7E, 0xFD, 0x7D, 0x0D, 0x00, 0x02, 0x00]),
        (
            "123.4 µA DC",
            [0x06, 0x55, 0x1B, 0xAF, 0x07, 0x08, 0x08, 0x00],
        ),
        (
            "12.34 mA AC, MIN",
            [0x0A, 0x55, 0x9B, 0x2F, 0x07, 0x80, 0x08, 0x04],
        ),
        (
            "1.234 A DC, low battery",
            [0x06, 0xD5, 0x1B, 0x2F, 0x07, 0x00, 0x09, 0x00],
        ),
    ];

    let (mut meter, mut computer) = TTYPort::pair()?;
    computer.set_exclusive(false)?;
    let path = computer.name().ok_or("pseudo terminal has no name")?;
    // Keeps the line up while nobody listens. Unlike `computer`, this does not
    // lock the port.
    let _keep_open = std::fs::File::open(&path)?;
    drop(computer);
    println!("LABMAN_SERIAL_PORTS={path}");
    for (name, symbols) in frames.iter().cycle() {
        println!("{name}");
        for _ in 0..12 {
            // Fails if nobody is listening for a while. A real meter does not
            // care either.
            let _ = meter.write_all(&[&[0xA5, 0xA5], &symbols[..]].concat());
            sleep(Duration::from_millis(333));
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("The simulator needs pseudo terminals, which only exist on Unix.");
}
