// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! A VC650BT on a pseudo terminal, measuring a slowly changing DC voltage.
//! Reacts to commands like the real one in DC volts, as far as that is known.

use std::{
    fs::File,
    io::{Read, Write},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use serialport::{SerialPort, TTYPort};
use voltcraft_vc650bt::protocol::frame;

#[derive(Default)]
pub struct Fake {
    /// Codes of the received commands.
    pub commands: Vec<u8>,
    /// Do not transmit, like without activated USB interface.
    pub silent: bool,
    pub volts: f64,
    ac_dc: bool,
    range: Option<u8>,
    rel: Option<f64>,
    /// 1 to 3 for max, min, average.
    max_min: u8,
    hold: Option<f64>,
    light: bool,
    comp: bool,
    stored: u16,
}

/// 7 characters with 5 digits and leading sign.
fn digits(volts: f64, range: u8) -> String {
    let decimals = 4 - usize::from(range);
    let sign = if volts < 0.0 { '-' } else { ' ' };
    format!("{sign}{:06.decimals$}", volts.abs())
}

impl Fake {
    fn handle(&mut self, command: u8) {
        self.commands.push(command);
        match command {
            0x43 => self.max_min = 0,
            0x45 | 0x4F => self.stored = 0,
            0x46 => self.range = Some(self.range.map_or(0, |r| (r + 1) % 4)),
            0x47 => self.range = None,
            0x48 => {
                self.rel = match self.rel {
                    None => Some(self.volts),
                    Some(_) => None,
                }
            }
            0x49 => self.max_min = self.max_min % 3 + 1,
            0x4A => {
                self.hold = match self.hold {
                    None => Some(self.volts),
                    Some(_) => None,
                }
            }
            0x4B => self.light = !self.light,
            0x4C => self.ac_dc = !self.ac_dc,
            0x4D => self.comp = !self.comp,
            0x4E => self.stored += 1,
            0x41 | 0x5B | 0x5C => {}
            other => eprintln!("unknown command: {other:#04x}"),
        }
    }

    fn live(&self) -> Vec<u8> {
        let range = self.range.unwrap_or(0);
        let volts = self.hold.unwrap_or(self.volts);
        let shown = volts - self.rel.unwrap_or(0.0);
        let second = if let Some(base) = self.rel {
            digits(base, range)
        } else if self.max_min > 0 {
            digits(volts, range)
        } else if self.comp {
            digits(4.0, 0)
        } else {
            " ".repeat(7)
        };
        let full_scale = [4.0, 40.0, 400.0, 1000.0][usize::from(range)];
        let bar = (shown.abs() / full_scale * 40.0) as u8;
        let sign = if shown < 0.0 { '-' } else { ' ' };
        let manual = self.range.is_some() || self.rel.is_some() || self.max_min > 0 || self.comp;

        let mut data = vec![u8::from(self.ac_dc), b'0' + range];
        data.extend(digits(shown, range).bytes());
        data.extend(second.bytes());
        data.extend(format!("   {:04}", self.stored).bytes());
        data.extend(format!("{sign}{bar:02}").bytes());
        data.extend([
            0x30 | u8::from(self.comp) | u8::from(shown < 0.0) << 2,
            0x30 | u8::from(self.rel.is_some()) | [0, 8, 4, 2][usize::from(self.max_min)],
            0x30 | u8::from(self.hold.is_some()) | u8::from(manual) << 1,
            0x31 | u8::from(self.light) << 2,
            0x30 | u8::from(self.comp) << 2 | u8::from(self.comp) << 1,
            0x31,
            0x08,
        ]);
        frame(0x01, &data)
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
        volts: 1.2345,
        light: true,
        ..Fake::default()
    }));
    let state = fake.clone();
    thread::spawn(move || {
        let _keep_open = keep_open;
        let mut received = Vec::new();
        let mut buffer = [0; 64];
        let mut next = Instant::now();
        loop {
            if let Ok(n) = line.read(&mut buffer) {
                received.extend_from_slice(&buffer[..n]);
            }
            let mut fake = state.lock().unwrap();
            while received.len() >= 6 {
                // Other drivers may have sent something else before.
                if received[..2] != [0xAB, 0xCD] {
                    received.remove(0);
                    continue;
                }
                let command: Vec<u8> = received.drain(..6).collect();
                if command == frame(command[3], &[]) {
                    fake.handle(command[3]);
                    let _ = line.write_all(&frame(0xFF, &[0]));
                } else {
                    eprintln!("not a command: {command:02x?}");
                }
            }
            if Instant::now() >= next {
                next = Instant::now() + Duration::from_millis(250);
                if !fake.silent {
                    let _ = line.write_all(&fake.live());
                }
            }
        }
    });
    (path, fake)
}
