// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Talking to instruments that use SCPI, over any kind of connection.
//!
//! This has what is the same for all of them. Which commands there are, and how
//! channels are addressed, differs so much that it is up to the driver.

use std::io::{Error, ErrorKind, Read, Result, Write};

use crate::Transport;

/// Protects against something that sends without ever ending a line.
const MAX_REPLY: usize = 1 << 16;

/// Commands and replies are lines of text.
pub struct Scpi {
    /// For log messages.
    name: &'static str,
    transport: Box<dyn Transport>,
}

impl Scpi {
    /// The timeout of `transport` is how long a reply may take.
    pub fn new(name: &'static str, transport: Box<dyn Transport>) -> Self {
        Self { name, transport }
    }

    /// Several commands may be sent at once, separated by `\n`.
    pub fn send(&mut self, command: &str) -> Result<()> {
        tracing::debug!("{}: {command:?}", self.name);
        self.write(command)
    }

    /// Like [`Self::send`], but the last command has a reply.
    ///
    /// Do not go on using the connection after an error. A late reply would be
    /// taken for that of the next query.
    pub fn query(&mut self, query: &str) -> Result<String> {
        self.write(query)?;
        let mut reply = Vec::new();
        let mut buffer = [0; 256];
        while reply.last() != Some(&b'\n') {
            match self.transport.read(&mut buffer) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => reply.extend_from_slice(&buffer[..n]),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                    return Err(Error::new(ErrorKind::TimedOut, "no reply"));
                }
                Err(e) => return Err(e),
            }
            if reply.len() > MAX_REPLY {
                return Err(ErrorKind::InvalidData.into());
            }
        }
        let reply = String::from_utf8_lossy(&reply).trim().to_owned();
        tracing::trace!("{}: {query:?} {reply:?}", self.name);
        Ok(reply)
    }

    /// `None` if the reply is not an identification.
    pub fn identify(&mut self) -> Result<Option<Identification>> {
        Ok(Identification::parse(&self.query("*IDN?")?))
    }

    /// Take the oldest error from the queue of the instrument. Since commands
    /// are executed in order, this also waits until earlier ones are done.
    pub fn next_error(&mut self) -> Result<Option<String>> {
        let reply = self.query("SYST:ERR?")?;
        let code = reply.split(',').next().unwrap_or_default();
        Ok((code.trim().parse() != Ok(0)).then_some(reply))
    }

    fn write(&mut self, text: &str) -> Result<()> {
        self.transport.write_all(format!("{text}\n").as_bytes())
    }
}

/// Reply to `*IDN?`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identification {
    pub manufacturer: String,
    pub model: String,
    pub serial: String,
    pub firmware: String,
}

impl Identification {
    fn parse(reply: &str) -> Option<Self> {
        let mut fields = reply.splitn(4, ',').map(|field| field.trim().to_owned());
        Some(Self {
            manufacturer: fields.next()?,
            model: fields.next()?,
            serial: fields.next()?,
            firmware: fields.next()?,
        })
    }
}

/// `None` also for the values that stand for overflow and "not a number".
pub fn parse_number(reply: &str) -> Option<f64> {
    let value: f64 = reply.trim().parse().ok()?;
    (value.abs() < 9.9e37).then_some(value)
}

pub fn parse_bool(reply: &str) -> Option<bool> {
    match reply.trim() {
        "0" | "OFF" => Some(false),
        "1" | "ON" => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    use super::*;

    /// Returns one piece per read, and times out when there are none left.
    struct Pieces {
        replies: VecDeque<&'static str>,
        sent: Arc<Mutex<String>>,
    }

    impl Read for Pieces {
        fn read(&mut self, buffer: &mut [u8]) -> Result<usize> {
            let piece = self.replies.pop_front().ok_or(ErrorKind::WouldBlock)?;
            buffer[..piece.len()].copy_from_slice(piece.as_bytes());
            Ok(piece.len())
        }
    }

    impl Write for Pieces {
        fn write(&mut self, data: &[u8]) -> Result<usize> {
            self.sent
                .lock()
                .unwrap()
                .push_str(std::str::from_utf8(data).unwrap());
            Ok(data.len())
        }

        fn flush(&mut self) -> Result<()> {
            Ok(())
        }
    }

    fn scpi(replies: &[&'static str]) -> (Scpi, Arc<Mutex<String>>) {
        let sent = Arc::new(Mutex::new(String::new()));
        let pieces = Pieces {
            replies: replies.iter().copied().collect(),
            sent: sent.clone(),
        };
        (Scpi::new("test", Box::new(pieces)), sent)
    }

    #[test]
    fn exchanges_lines() {
        let (mut scpi, sent) = scpi(&["28.", "000\r", "\n", "1\n"]);
        scpi.send("VOLT 28").unwrap();
        assert_eq!(scpi.query("VOLT?").unwrap(), "28.000");
        assert_eq!(scpi.query("OUTP?").unwrap(), "1");
        assert_eq!(*sent.lock().unwrap(), "VOLT 28\nVOLT?\nOUTP?\n");
    }

    #[test]
    fn incomplete_replies_are_errors() {
        let kind = |replies| scpi(replies).0.query("VOLT?").unwrap_err().kind();
        assert_eq!(kind(&[]), ErrorKind::TimedOut);
        assert_eq!(kind(&["28.0"]), ErrorKind::TimedOut);
        assert_eq!(kind(&["28.0", ""]), ErrorKind::UnexpectedEof);
    }

    #[test]
    fn identification() {
        let identify = |reply| scpi(&[reply]).0.identify().unwrap();
        let hmp = identify("ROHDE&SCHWARZ,HMP2020,102565,HW50010003/SW2.70\n").unwrap();
        assert_eq!(hmp.manufacturer, "ROHDE&SCHWARZ");
        assert_eq!(hmp.model, "HMP2020");
        assert_eq!(hmp.serial, "102565");
        assert_eq!(hmp.firmware, "HW50010003/SW2.70");
        assert_eq!(identify("KORADKA3005PV2.0\n"), None);
    }

    #[test]
    fn error_queue() {
        let error = |reply| scpi(&[reply]).0.next_error().unwrap();
        assert_eq!(error("0, \"No error\"\n"), None);
        assert_eq!(error("+0,\"No error\"\n"), None);
        let failed = "-100, \"Command error\"";
        assert_eq!(error("-100, \"Command error\"\n").as_deref(), Some(failed));
    }

    #[test]
    fn values() {
        assert_eq!(parse_number("28.000"), Some(28.0));
        assert_eq!(parse_number("+1.5E-3"), Some(0.0015));
        for invalid in ["", "V", "nan", "inf", "9.9E37", "9.91E37", "1\n2"] {
            assert_eq!(parse_number(invalid), None, "{invalid:?}");
        }
        assert_eq!(parse_bool("1"), Some(true));
        assert_eq!(parse_bool("OFF"), Some(false));
        assert_eq!(parse_bool("2"), None);
    }
}
