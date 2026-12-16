// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! An oscilloscope on a local TCP port, with a sine at channel 1 and a square
//! wave at channel 2.

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener},
    sync::{Arc, Mutex},
    thread,
};

const WIDTH: usize = 640;
const HEIGHT: usize = 520;
/// Lines of the logo, which only screen dumps have.
const LOGO: usize = 40;

/// Replies of a real oscilloscope, except for things it was not asked.
const SETTINGS: &str = "CHAN1:STAT 1;CHAN1:SCAL 1.00E+00;CHAN1:POS 1.0000E+00;CHAN1:COUP DCL;CHAN1:BAND FULL;CHAN1:POL NORM;PROB1:SET:ATT:MAN 1.0000E+01;CHAN2:STAT 0;CHAN2:SCAL 2.00E+00;CHAN2:POS -2.000E+00;CHAN2:COUP DCL;CHAN2:BAND FULL;CHAN2:POL NORM;PROB2:SET:ATT:MAN 1.0000E+01;CHAN:ARIT OFF;CHAN:TYPE SAMP;CALC:QMAT:STAT 0;CALC:QMAT:OPER SUB;CALC:QMAT:SCAL 9.91E+37;CALC:QMAT:POS -1.8800E+00;TIM:SCAL 1.00E-05;TIM:POS 0.00E+00;TIM:ZOOM:STAT 0;TIM:ZOOM:SCAL 5.00E-06;TIM:ZOOM:POS 5.00E+01;TRIG:A:MODE NORM;TRIG:A:SOUR CH1;TRIG:A:TYPE EDGE;TRIG:A:LEV1 1.4900E+00;TRIG:A:LEV2 8.00E-02;TRIG:A:LEV5 4.90E-01;TRIG:A:EDGE:SLOP NEG;TRIG:A:EDGE:COUP DC;TRIG:A:EDGE:FILT:LPAS 0;TRIG:A:EDGE:FILT:NREJ 0;ACQ:STAT RUN;ACQ:TYPE REFR;STAT:OPER:COND 0;DISP:MODE YT;DISP:STYL VECT;DISP:INT:WAV 60;DISP:PERS:STAT 0;DISP:PERS:INF 0;DISP:VSCR:ENAB 1;DISP:VSCR:POS 0.00E+00;CURS:STAT 0;CURS:FUNC HOR;CURS:SOUR CH1;CURS:X1P 0.00E+00;CURS:X2P 0.00E+00;CURS:Y1P 0.00E+00;CURS:Y2P 3.3600E+00;MEAS:ALL 0;HCOP:LANG PNG;HCOP:COL:SCH COL;MEAS5:SOUR CH2;MEAS5:MAIN DEL;MEAS5:ENAB 1;MEAS6:SOUR CH1;MEAS6:MAIN NONE;MEAS6:ENAB 0";

pub struct Fake {
    pub settings: HashMap<String, String>,
    /// Everything received, except queries.
    pub commands: Vec<String>,
    /// 0 while a menu of the oscilloscope is open.
    pub active: usize,
    errors: Vec<String>,
}

impl Fake {
    pub fn get(&self, header: &str) -> &str {
        &self.settings[header]
    }

    pub fn number(&self, header: &str) -> f64 {
        self.get(header).parse().unwrap()
    }

    fn put(&mut self, header: &str, value: &str) {
        self.settings.insert(header.into(), value.into());
    }

    /// One line, which is either commands or queries.
    fn handle(&mut self, line: &str) -> Vec<u8> {
        if line == "HCOP:DATA?" {
            let data = self.dump();
            let size = data.len().to_string();
            let mut reply = format!("#{}{size}", size.len()).into_bytes();
            reply.extend(data);
            reply.push(b'\n');
            return reply;
        }
        let parts = line.split(';').map(|part| part.trim_start_matches(':'));
        let mut replies = Vec::new();
        for part in parts {
            match part.strip_suffix('?') {
                Some("*IDN") => replies.push("Rohde&Schwarz,HMO1202,000000000,05.886".into()),
                Some("SYST:ERR") => replies.push(match self.errors.is_empty() {
                    true => "0,\"No error\"".into(),
                    false => self.errors.remove(0),
                }),
                Some(header) => replies.push(self.get(header).to_owned()),
                None => match part.split_once(":RES? ") {
                    Some((place, kind)) => replies.push(self.measure(place, kind)),
                    None => self.set(part),
                },
            }
        }
        match replies.is_empty() {
            true => Vec::new(),
            false => format!("{}\n", replies.join(";")).into_bytes(),
        }
    }

    /// Of the signals that [`Self::pixel`] draws.
    fn measure(&self, place: &str, kind: &str) -> String {
        let get = |name: &str| self.get(&format!("{place}:{name}"));
        let result = match (get("SOUR"), kind) {
            _ if get("ENAB") != "1" || get("MAIN") != kind => None,
            (_, "FREQ") => Some(20e3),
            ("CH1", "PEAK") => Some(4.0),
            ("CH1", "MEAN") => Some(0.0),
            ("CH2", "PEAK" | "UPE") => Some(3.3),
            ("CH2", "MEAN") => Some(1.65),
            _ => None,
        };
        format!("{:E}", result.unwrap_or(9.91e37))
    }

    fn set(&mut self, command: &str) {
        self.commands.push(command.into());
        let (header, value) = command.split_once(' ').unwrap_or((command, ""));
        match header {
            "RUN" => self.put("ACQ:STAT", "RUN"),
            "STOP" => self.put("ACQ:STAT", "BRE"),
            "SING" => self.put("ACQ:STAT", "STOP"),
            "MEAS:AON" => self.put("MEAS:ALL", "1"),
            "MEAS:AOFF" => self.put("MEAS:ALL", "0"),
            "AUT" | "DISP:PERS:CLE" => {}
            _ if header.starts_with("TST:") => {}
            _ if !self.settings.contains_key(header) => {
                self.errors.push("-113,\"Undefined header\"".into());
            }
            _ => {
                let mut value = value.to_owned();
                if header.ends_with(":POS") && header.starts_with("CHAN") {
                    let position: f64 = value.parse().unwrap();
                    if position.abs() > 15.0 {
                        value = format!("{:E}", position.clamp(-15.0, 15.0));
                        self.errors.push("-222,\"Data out of range\"".into());
                    }
                }
                self.put(header, &value);
                for channel in 1..=2 {
                    if header == format!("CHAN{channel}:STAT") {
                        self.active = if value == "1" { channel } else { 3 - channel };
                    }
                }
            }
        }
    }

    /// 0 is dark, 1 yellow, 2 cyan, 3 gray, 4 white
    fn pixel(&self, x: usize, y: usize) -> u8 {
        if y < LOGO {
            return if y < 20 { 4 } else { 0 };
        }
        let y = y - LOGO;
        if x >= 620 {
            let letters = (14..48).contains(&y) && (625..634).contains(&x) && y % 12 > 3;
            return if letters { self.active as u8 } else { 0 };
        }
        if !(12..=612).contains(&x) || !(24..=424).contains(&y) {
            return 0;
        }
        let (x, y) = (x as f64 - 312.0, 224.0 - y as f64);
        let time = x / 50.0 * self.number("TIM:SCAL") + self.number("TIM:POS");
        let phase = time * 20e3;
        let signals = [
            2.0 * (phase * std::f64::consts::TAU).sin(),
            if phase.rem_euclid(1.0) < 0.5 {
                3.3
            } else {
                0.0
            },
        ];
        for (channel, volts) in (1..).zip(signals) {
            let number = |name| self.number(&format!("CHAN{channel}:{name}"));
            let trace = 50.0 * (volts / number("SCAL") + number("POS"));
            if self.get(&format!("CHAN{channel}:STAT")) == "1" && (trace - y).abs() < 2.0 {
                return channel;
            }
        }
        if x % 50.0 == 0.0 || y % 50.0 == 0.0 {
            3
        } else {
            0
        }
    }

    fn dump(&self) -> Vec<u8> {
        let mut pixels = Vec::new();
        for line in 0..HEIGHT {
            let row: Vec<u8> = (0..WIDTH)
                .map(|x| self.pixel(x, HEIGHT - 1 - line))
                .collect();
            for same in row.chunk_by(|a, b| a == b) {
                for run in same.chunks(255) {
                    pixels.extend([run.len() as u8, run[0]]);
                }
            }
            pixels.extend([0, 0]);
        }
        pixels.extend([0, 1]);

        let start = 14 + 40 + 4 * 256;
        let mut data = b"BM".to_vec();
        let mut number = |value: usize| data.extend((value as u32).to_le_bytes());
        for value in [start + pixels.len(), 0, start, 40, WIDTH, HEIGHT] {
            number(value);
        }
        for value in [8 << 16 | 1, 1, pixels.len(), 4831, 4831, 256, 0] {
            number(value);
        }
        let colors = [0x171317, 0xffff00, 0x00ffff, 0x404040, 0xffffff];
        for index in 0..256 {
            number(colors.get(index).copied().unwrap_or(0));
        }
        data.extend(pixels);
        data
    }
}

/// Runs until the process ends.
pub fn start() -> (SocketAddr, Arc<Mutex<Fake>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let settings = SETTINGS.split(';').map(|setting| {
        let (header, value) = setting.split_once(' ').unwrap();
        (header.into(), value.into())
    });
    let fake = Arc::new(Mutex::new(Fake {
        settings: settings.collect(),
        commands: Vec::new(),
        active: 1,
        errors: Vec::new(),
    }));
    let state = fake.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            stream.set_nodelay(true).unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            for line in lines.map_while(Result::ok) {
                let reply = state.lock().unwrap().handle(&line);
                if stream.write_all(&reply).is_err() {
                    break;
                }
            }
        }
    });
    (address, fake)
}
