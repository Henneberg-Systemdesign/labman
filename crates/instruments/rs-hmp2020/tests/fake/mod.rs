// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! A power supply on a local TCP port, with 10 Ω at both channels.

use std::{
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener},
    sync::{Arc, Mutex},
    thread,
};

#[derive(Clone, Copy, Default)]
pub struct Channel {
    pub volts: f64,
    pub amps: f64,
    pub max_amps: f64,
    pub selected: bool,
    pub fuse: bool,
    pub ovp_tripped: bool,
    pub fuse_tripped: bool,
}

#[derive(Clone, Default)]
pub struct Fake {
    pub channels: [Channel; 2],
    pub output: bool,
    /// Everything received, except queries and channel numbers.
    pub commands: Vec<String>,
    /// Replies to `SYST:ERR?`, before "No error".
    pub errors: Vec<String>,
    /// Addressed channel, from 0.
    channel: usize,
}

impl Fake {
    fn measured(&self, channel: usize) -> (f64, f64, u16) {
        let c = &self.channels[channel];
        let tripped = u16::from(c.ovp_tripped) << 9 | u16::from(c.fuse_tripped) << 10;
        if !self.output || !c.selected || tripped != 0 {
            (0.0, 0.0, tripped)
        } else if c.volts / 10.0 > c.amps {
            (c.amps * 10.0, c.amps, 1)
        } else {
            (c.volts, c.volts / 10.0, 2)
        }
    }

    fn handle(&mut self, command: &str) -> Option<String> {
        let (volts, amps, _) = self.measured(self.channel);
        let channel = &mut self.channels[self.channel];
        let flag = |on: bool| u8::from(on).to_string();
        let reply = match command {
            "*IDN?" => "ROHDE&SCHWARZ,HMP2020,000000,HW50010003/SW2.70".into(),
            "SYST:ERR?" if !self.errors.is_empty() => self.errors.remove(0),
            "SYST:ERR?" => "0, \"No error\"".into(),
            "VOLT?" => format!("{:.3}", channel.volts),
            "CURR?" => format!("{:.4}", channel.amps),
            "VOLT? MAX" => "32.050".into(),
            "CURR? MAX" => format!("{:.4}", channel.max_amps),
            "CURR? MIN" => "0.0010".into(),
            "MEAS:VOLT?" => format!("{volts:.3}"),
            "MEAS:CURR?" => format!("{amps:.4}"),
            "OUTP:SEL?" => flag(channel.selected),
            "FUSE?" => flag(channel.fuse),
            "OUTP:GEN?" => flag(self.output),
            "STAT:QUES:INST:ISUM1:COND?" => self.measured(0).2.to_string(),
            "STAT:QUES:INST:ISUM2:COND?" => self.measured(1).2.to_string(),
            _ => {
                self.set(command);
                return None;
            }
        };
        Some(reply)
    }

    fn set(&mut self, command: &str) {
        let (name, value) = command.split_once(' ').unwrap_or((command, ""));
        let value: f64 = value.parse().unwrap_or(0.0);
        let on = value != 0.0;
        if name == "INST:NSEL" {
            self.channel = value as usize - 1;
            return;
        }
        let number = self.channel + 1;
        let channel = &mut self.channels[self.channel];
        let common = name.starts_with("SYST") || name == "OUTP:GEN";
        match name {
            "SYST:MIX" | "SYST:LOC" => {}
            "VOLT" => channel.volts = value,
            "CURR" => channel.amps = value,
            "FUSE" => channel.fuse = on,
            "OUTP:SEL" => {
                channel.selected = on;
                if on {
                    channel.ovp_tripped = false;
                    channel.fuse_tripped = false;
                }
            }
            "OUTP:GEN" => self.output = on,
            other => eprintln!("unknown command: {other:?}"),
        }
        self.commands.push(if common {
            command.into()
        } else {
            format!("{number}: {command}")
        });
        for channel in 0..self.channels.len() {
            if self.channels[channel].fuse && self.measured(channel).2 == 1 {
                self.channels[channel].fuse_tripped = true;
                self.channels[channel].selected = false;
            }
        }
    }
}

/// Runs until the process ends.
pub fn start() -> (SocketAddr, Arc<Mutex<Fake>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let channel = |volts, amps, max_amps| Channel {
        volts,
        amps,
        max_amps,
        ..Channel::default()
    };
    let fake = Arc::new(Mutex::new(Fake {
        channels: [channel(5.0, 1.0, 10.01), channel(12.0, 0.5, 5.01)],
        ..Fake::default()
    }));
    let state = fake.clone();
    thread::spawn(move || {
        // Like the real one, this serves one connection after the other.
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            stream.set_nodelay(true).unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            for line in lines.map_while(Result::ok) {
                let reply = state.lock().unwrap().handle(&line);
                if let Some(reply) = reply
                    && stream.write_all(format!("{reply}\n").as_bytes()).is_err()
                {
                    break;
                }
            }
        }
    });
    (address, fake)
}
