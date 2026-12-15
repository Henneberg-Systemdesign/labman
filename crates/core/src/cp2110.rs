// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Silicon Labs CP2110 USB/UART bridge, which is a HID device and not a serial
//! port. Reports are described in Silicon Labs AN434.

use std::{
    collections::VecDeque,
    ffi::CString,
    io::{self, ErrorKind, Read, Write},
    time::Duration,
};

use hidapi::{HidApi, HidDevice};

use crate::{Address, Error, Transport};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parity {
    None = 0,
    Odd = 1,
    Even = 2,
}

/// 8 data bits, 1 stop bit, no flow control.
#[derive(Debug, Clone, Copy)]
pub struct Cp2110Settings {
    pub baud: u32,
    pub parity: Parity,
    pub timeout: Duration,
}

const ENABLE_UART: u8 = 0x41;
const PURGE_FIFOS: u8 = 0x43;
const UART_CONFIG: u8 = 0x50;
/// Reports with UART data have their length as id.
const MAX_DATA: usize = 63;

struct Cp2110 {
    device: HidDevice,
    timeout: Duration,
    received: VecDeque<u8>,
}

impl Address {
    /// Open the UART behind a CP2110.
    pub fn open_cp2110(&self, settings: Cp2110Settings) -> Result<Box<dyn Transport>, Error> {
        let Address::Hid(path) = self else {
            return Err(Error::NotHid(self.clone()));
        };
        // hidapi reports a missing permission only as text.
        #[cfg(unix)]
        if let Err(e) = std::fs::File::options().read(true).write(true).open(path)
            && e.kind() == ErrorKind::PermissionDenied
        {
            return Err(Error::NoAccess(path.clone()));
        }
        let c_path = CString::new(path.as_str()).map_err(io::Error::from)?;
        let device = HidApi::new()?.open_path(&c_path)?;
        let [b3, b2, b1, b0] = settings.baud.to_be_bytes();
        let parity = settings.parity as u8;
        device.send_feature_report(&[ENABLE_UART, 1])?;
        // Then: no flow control, 8 data bits, 1 stop bit.
        device.send_feature_report(&[UART_CONFIG, b3, b2, b1, b0, parity, 0, 3, 0])?;
        // Both directions.
        device.send_feature_report(&[PURGE_FIFOS, 3])?;
        Ok(Box::new(Cp2110 {
            device,
            timeout: settings.timeout,
            received: VecDeque::new(),
        }))
    }
}

impl Read for Cp2110 {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.received.is_empty() {
            let mut report = [0; 1 + MAX_DATA];
            let timeout = self.timeout.as_millis() as i32;
            let n = self
                .device
                .read_timeout(&mut report, timeout)
                .map_err(io::Error::other)?;
            if n == 0 {
                return Err(ErrorKind::TimedOut.into());
            }
            let length = usize::from(report[0]).min(n - 1);
            self.received.extend(&report[1..=length]);
            if length == 0 {
                // Not the end of the stream.
                return Err(ErrorKind::Interrupted.into());
            }
        }
        self.received.read(buffer)
    }
}

impl Write for Cp2110 {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let data = &data[..data.len().min(MAX_DATA)];
        if data.is_empty() {
            return Ok(0);
        }
        let mut report = vec![data.len() as u8];
        report.extend_from_slice(data);
        self.device.write(&report).map_err(io::Error::other)?;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
