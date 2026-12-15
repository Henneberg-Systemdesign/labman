//! Finding things that might be instruments.

use crate::Address;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UsbId {
    pub vid: u16,
    pub pid: u16,
    pub serial: Option<String>,
    pub product: Option<String>,
}

/// Something that is attached and might be an instrument. Which one, if any,
/// is only known after a [`Driver`](crate::Driver) has probed it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Candidate {
    pub address: Address,
    pub usb: Option<UsbId>,
}

/// Lists what is attached right now. Polled by the manager, which derives
/// plug and unplug events from the differences, so this must be quick.
pub trait DiscoverySource: Send {
    fn scan(&mut self) -> Vec<Candidate>;
}

/// Serial ports provided by USB devices.
#[derive(Default)]
pub struct UsbSerialPorts {
    failing: bool,
}

impl DiscoverySource for UsbSerialPorts {
    fn scan(&mut self) -> Vec<Candidate> {
        let ports = match serialport::available_ports() {
            Ok(ports) => {
                self.failing = false;
                ports
            }
            Err(e) => {
                if !std::mem::replace(&mut self.failing, true) {
                    tracing::warn!("cannot list serial ports: {e}");
                }
                return Vec::new();
            }
        };
        ports
            .into_iter()
            .filter_map(|port| match port.port_type {
                serialport::SerialPortType::UsbPort(usb) => Some(Candidate {
                    address: Address::Serial(port.port_name),
                    usb: Some(UsbId {
                        vid: usb.vid,
                        pid: usb.pid,
                        serial: usb.serial_number,
                        product: usb.product,
                    }),
                }),
                _ => None,
            })
            .collect()
    }
}

/// Explicitly named serial ports without USB identification, for example a
/// real RS-232 port or a simulator. Present for as long as the path exists.
pub struct FixedSerialPorts(pub Vec<String>);

impl DiscoverySource for FixedSerialPorts {
    fn scan(&mut self) -> Vec<Candidate> {
        self.0
            .iter()
            .filter(|path| std::path::Path::new(path).exists())
            .map(|path| Candidate {
                address: Address::Serial(path.clone()),
                usb: None,
            })
            .collect()
    }
}
