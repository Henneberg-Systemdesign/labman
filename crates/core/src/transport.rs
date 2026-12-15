// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Physical connections to instruments.

use std::{
    fmt,
    io::{Read, Write},
    net::{TcpStream, ToSocketAddrs},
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
                    return Ok(Box::new(stream));
                }
                Err(e) => last = e,
            }
        }
        Err(last.into())
    }
}
