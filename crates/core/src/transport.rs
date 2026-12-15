// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Physical connections to instruments.

use std::{
    fmt,
    io::{Read, Write},
    net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs},
    time::Duration,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Serial(#[from] serialport::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Hid(#[from] hidapi::HidError),
    /// The operating system does not let this user open the device node.
    #[error("no permission to open {0}")]
    NoAccess(String),
    #[error("{0} is not a serial port")]
    NotSerial(Address),
    #[error("{0} is not a HID device")]
    NotHid(Address),
    #[error("{0} is not a network address")]
    NotNetwork(Address),
}

/// Where an instrument can be reached. New physical interfaces go here.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Address {
    /// Serial port, normally a USB/UART bridge.
    Serial(String),
    /// Device node or other system path of a USB HID device.
    Hid(String),
    /// `host:port` of an instrument on the network.
    Tcp(String),
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Address::Serial(path) | Address::Hid(path) => f.write_str(path),
            Address::Tcp(host) => write!(f, "tcp://{host}"),
        }
    }
}

/// Byte stream to an instrument. Reads fail with `ErrorKind::TimedOut` (or
/// `WouldBlock`) if nothing arrives within the configured timeout.
pub trait Transport: Read + Write + Send {}
impl<T: Read + Write + Send + ?Sized> Transport for T {}

#[derive(Debug, Clone, Copy)]
pub struct SerialSettings {
    pub baud: u32,
    pub dtr: bool,
    pub rts: bool,
    pub timeout: Duration,
}

impl Address {
    /// Network address as entered by a user: IP address or host name, and a
    /// port if it is not the default one. `None` if it cannot be valid.
    pub fn network(text: &str, default_port: u16) -> Option<Self> {
        let text = text.trim();
        if let Ok(ip) = text.parse::<IpAddr>() {
            return Some(Address::Tcp(SocketAddr::new(ip, default_port).to_string()));
        }
        if let Ok(address) = text.parse::<SocketAddr>() {
            return (address.port() != 0).then(|| Address::Tcp(address.to_string()));
        }
        let (host, port) = match text.split_once(':') {
            Some((host, port)) => (host, port.parse().ok().filter(|port| *port != 0)?),
            None => (text, default_port),
        };
        let label =
            |l: &str| !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        // Numbers only would be a mistyped IP address.
        let valid = host.split('.').all(label) && host.bytes().any(|b| b.is_ascii_alphabetic());
        valid.then(|| Address::Tcp(format!("{}:{port}", host.to_ascii_lowercase())))
    }

    /// Open as serial port with 8N1 framing and no flow control.
    pub fn open_serial(&self, settings: SerialSettings) -> Result<Box<dyn Transport>, Error> {
        let Address::Serial(path) = self else {
            return Err(Error::NotSerial(self.clone()));
        };
        let mut port = serialport::new(path, settings.baud)
            .timeout(settings.timeout)
            .open()?;
        // Pseudo terminals have no modem lines, so this must not be fatal.
        if let Err(e) = port
            .write_data_terminal_ready(settings.dtr)
            .and_then(|()| port.write_request_to_send(settings.rts))
        {
            tracing::debug!("{path}: cannot set modem lines: {e}");
        }
        port.clear(serialport::ClearBuffer::Input)?;
        Ok(Box::new(port))
    }

    pub fn open_tcp(&self, timeout: Duration) -> Result<Box<dyn Transport>, Error> {
        let Address::Tcp(host) = self else {
            return Err(Error::NotNetwork(self.clone()));
        };
        let mut last = std::io::Error::from(std::io::ErrorKind::AddrNotAvailable);
        for addr in host.to_socket_addrs()? {
            match TcpStream::connect_timeout(&addr, timeout) {
                Ok(stream) => {
                    stream.set_read_timeout(Some(timeout))?;
                    stream.set_write_timeout(Some(timeout))?;
                    // Commands are short and must not wait for each other.
                    stream.set_nodelay(true)?;
                    return Ok(Box::new(stream));
                }
                Err(e) => last = e,
            }
        }
        Err(last.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(text: &str) -> Option<String> {
        Address::network(text, 5025).map(|address| match address {
            Address::Tcp(host) => host,
            other => panic!("{other:?}"),
        })
    }

    #[test]
    fn network_addresses_get_default_port() {
        for (text, expected) in [
            ("192.168.178.58", "192.168.178.58:5025"),
            (" 192.168.178.58 ", "192.168.178.58:5025"),
            ("192.168.178.58:80", "192.168.178.58:80"),
            ("HMP2020.fritz.box", "hmp2020.fritz.box:5025"),
            ("supply:1234", "supply:1234"),
            ("fe80::1", "[fe80::1]:5025"),
            ("[fe80::1]:80", "[fe80::1]:80"),
        ] {
            assert_eq!(network(text).as_deref(), Some(expected), "{text}");
        }
    }

    #[test]
    fn mistyped_network_addresses_are_rejected() {
        for text in [
            "",
            " ",
            "192.168.178",
            "192.168.178.580",
            "192.168.178.58:",
            "192.168.178.58:0",
            "192.168.178.58:99999",
            "http://supply",
            "my supply",
            "supply..box",
            ":5025",
        ] {
            assert_eq!(network(text), None, "{text}");
        }
    }
}
