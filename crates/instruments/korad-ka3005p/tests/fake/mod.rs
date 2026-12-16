// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! A power supply on a pseudo terminal, with the quirks of firmware 2.0 and a
//! 10 Ω load.

use std::{
    fs::File,
    io::{Read, Write},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use serialport::{SerialPort, TTYPort};

#[derive(Clone, Default)]
pub struct Fake {
    pub volts: f64,
    pub amps: f64,
    pub output: bool,
    /// Commands get lost.
    pub deaf: bool,
    /// Everything received, except queries.
    pub commands: Vec<String>,
    memory: [(f64, f64); 5],
}

impl Fake {
    fn measured(&self) -> (f64, f64, bool) {
        if !self.output {
            return (0.0, 0.0, false);
        }
        let amps = self.volts / 10.0;
        if amps > self.amps {
            (self.amps * 10.0, self.amps, false)
        } else {
            (self.volts, amps, true)
        }
    }

    fn handle(&mut self, command: &str) -> Vec<u8> {
        let (volts, amps, cv) = self.measured();
        match command {
            "*IDN?" => return b"KORADKA3005PV2.0\0".to_vec(),
            "STATUS?" => return vec![0x10 | u8::from(self.output) << 6 | u8::from(cv)],
            "VSET1?" => return format!("{:05.2}", self.volts).into(),
            "ISET1?" => return format!("{:.3}K", self.amps).into(),
            "VOUT1?" => return format!("{volts:05.2}").into(),
            "IOUT1?" => return format!("{amps:.3}").into(),
            _ => self.commands.push(command.into()),
        }
        if self.deaf {
            return Vec::new();
        }
        let memory = |digits: &str| digits.parse::<usize>().unwrap() - 1;
        if let Some(value) = command.strip_prefix("VSET1:") {
            self.volts = value.parse().unwrap();
        } else if let Some(value) = command.strip_prefix("ISET1:") {
            self.amps = value.parse().unwrap();
        } else if let Some(digits) = command.strip_prefix("SAV") {
            self.memory[memory(digits)] = (self.volts, self.amps);
        } else if let Some(digits) = command.strip_prefix("RCL") {
            (self.volts, self.amps) = self.memory[memory(digits)];
        } else {
            match command {
                "OUT0" => self.output = false,
                "OUT1" => self.output = true,
                "OCP0" | "OCP1" | "OVP0" | "OVP1" | "BEEP0" | "BEEP1" => {}
                other => eprintln!("unknown command: {other:?}"),
            }
        }
        Vec::new()
    }
}

/// Runs until the process ends. Returns the path of the port.
pub fn start() -> (String, Arc<Mutex<Fake>>) {
    let (mut line, mut computer) = TTYPort::pair().unwrap();
    computer.set_exclusive(false).unwrap();
    let path = computer.name().unwrap();
    // Keeps the line up while nobody listens, without locking the port.
    let keep_open = File::open(&path).unwrap();
    drop(computer);
    line.set_timeout(Duration::from_millis(10)).unwrap();

    let fake = Arc::new(Mutex::new(Fake {
        volts: 5.0,
        amps: 1.0,
        memory: [(3.3, 0.5), (5.0, 1.0), (12.0, 2.0), (24.0, 0.1), (0.0, 0.0)],
        ..Fake::default()
    }));
    let state = fake.clone();
    thread::spawn(move || {
        let _keep_open = keep_open;
        let mut received = Vec::new();
        let mut buffer = [0; 64];
        loop {
            // Commands have no terminator, a pause ends them.
            match line.read(&mut buffer) {
                Ok(n) => received.extend_from_slice(&buffer[..n]),
                Err(_) if received.is_empty() => {}
                Err(_) => {
                    let command = String::from_utf8_lossy(&received).into_owned();
                    let reply = state.lock().unwrap().handle(&command);
                    let _ = line.write_all(&reply);
                    received.clear();
                }
            }
        }
    });
    (path, fake)
}
