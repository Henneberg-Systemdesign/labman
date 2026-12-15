// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Hotplug: matches attached candidates with drivers and keeps the device list.

use std::{
    collections::HashSet,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use tokio::sync::watch;

use crate::{Candidate, DiscoverySource, Driver, Error, Instrument};

const SCAN_INTERVAL: Duration = Duration::from_millis(500);
/// An instrument may be switched on long after its interface was plugged in,
/// so candidates nobody recognised are tried again.
const RETRY_INTERVAL: Duration = Duration::from_secs(3);

#[derive(Clone)]
pub enum DeviceState {
    /// Being probed for the first time.
    Probing,
    /// No driver recognised it (yet).
    Unidentified {
        error: Option<String>,
    },
    /// The user may not open this device node. Retried, so it is enough to
    /// grant access.
    NoAccess {
        path: String,
    },
    /// Excluded from probing by the user.
    Ignored,
    Ready(Arc<dyn Instrument>),
}

impl PartialEq for DeviceState {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Probing, Self::Probing) | (Self::Ignored, Self::Ignored) => true,
            (Self::Unidentified { error: a }, Self::Unidentified { error: b }) => a == b,
            (Self::NoAccess { path: a }, Self::NoAccess { path: b }) => a == b,
            (Self::Ready(a), Self::Ready(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct DeviceEntry {
    /// Unique per plug-in.
    pub id: u64,
    pub candidate: Candidate,
    pub state: DeviceState,
}

enum Message {
    SetIgnored(Candidate, bool),
    /// The new state, normally [`DeviceState::Ready`] or why it is not.
    Probed(u64, DeviceState),
    Shutdown,
}

/// Handle to the manager thread, which stops when the last handle is dropped.
#[derive(Clone)]
pub struct Manager(Arc<Inner>);

struct Inner {
    messages: Sender<Message>,
    devices: watch::Receiver<Vec<DeviceEntry>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let _ = self.messages.send(Message::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Manager {
    pub fn start(drivers: Vec<Arc<dyn Driver>>, sources: Vec<Box<dyn DiscoverySource>>) -> Self {
        let (messages, inbox) = channel();
        let (publish, devices) = watch::channel(Vec::new());
        let worker = Worker {
            drivers: drivers.into(),
            sources,
            slots: Vec::new(),
            ignored: HashSet::new(),
            next_id: 0,
            messages: messages.clone(),
            publish,
        };
        let thread = thread::Builder::new()
            .name("device-manager".into())
            .spawn(move || worker.run(inbox))
            .expect("cannot start device manager thread");
        Self(Arc::new(Inner {
            messages,
            devices,
            thread: Some(thread),
        }))
    }

    /// Everything attached that at least one driver is interested in.
    pub fn devices(&self) -> watch::Receiver<Vec<DeviceEntry>> {
        self.0.devices.clone()
    }

    /// Stop or resume probing a device. Opening a port can disturb what is
    /// behind it: many microcontroller boards reset when DTR or RTS changes.
    /// Remembered across replugging until the manager is stopped.
    pub fn set_ignored(&self, candidate: &Candidate, ignored: bool) {
        let message = Message::SetIgnored(candidate.clone(), ignored);
        let _ = self.0.messages.send(message);
    }
}

struct Slot {
    entry: DeviceEntry,
    probe_running: bool,
    next_probe: Instant,
}

impl Slot {
    fn close(&self) {
        if let DeviceState::Ready(instrument) = &self.entry.state {
            instrument.close();
        }
    }
}

struct Worker {
    drivers: Arc<[Arc<dyn Driver>]>,
    sources: Vec<Box<dyn DiscoverySource>>,
    slots: Vec<Slot>,
    ignored: HashSet<Candidate>,
    next_id: u64,
    messages: Sender<Message>,
    publish: watch::Sender<Vec<DeviceEntry>>,
}

impl Worker {
    fn run(mut self, inbox: Receiver<Message>) {
        let mut next_scan = Instant::now();
        loop {
            if Instant::now() >= next_scan {
                self.scan();
                next_scan = Instant::now() + SCAN_INTERVAL;
            }
            self.start_probes();
            self.publish_changes();

            let timeout = next_scan.saturating_duration_since(Instant::now());
            match inbox.recv_timeout(timeout) {
                Ok(Message::SetIgnored(candidate, ignored)) => self.set_ignored(candidate, ignored),
                Ok(Message::Probed(id, result)) => self.probed(id, result),
                Err(RecvTimeoutError::Timeout) => {}
                Ok(Message::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        self.slots.iter().for_each(Slot::close);
    }

    fn scan(&mut self) {
        let present: Vec<Candidate> = self
            .sources
            .iter_mut()
            .flat_map(|source| source.scan())
            .filter(|candidate| self.drivers.iter().any(|d| interested(d, candidate)))
            .collect();

        self.slots.retain(|slot| {
            let keep = present.contains(&slot.entry.candidate);
            if !keep {
                tracing::info!("{} removed", slot.entry.candidate.address);
                slot.close();
            }
            keep
        });

        for candidate in present {
            if self.slots.iter().any(|s| s.entry.candidate == candidate) {
                continue;
            }
            tracing::info!("{} attached", candidate.address);
            let state = if self.ignored.contains(&candidate) {
                DeviceState::Ignored
            } else {
                DeviceState::Probing
            };
            self.slots.push(Slot {
                entry: DeviceEntry {
                    id: self.next_id,
                    candidate,
                    state,
                },
                probe_running: false,
                next_probe: Instant::now(),
            });
            self.next_id += 1;
        }

        // Replugged faster than we scan, or some other connection problem.
        for slot in &mut self.slots {
            if matches!(&slot.entry.state, DeviceState::Ready(i) if !i.is_alive()) {
                tracing::info!("{} connection lost", slot.entry.candidate.address);
                slot.close();
                slot.entry.state = DeviceState::Probing;
                slot.next_probe = Instant::now();
            }
        }
    }

    fn start_probes(&mut self) {
        for slot in &mut self.slots {
            let wanted = matches!(
                slot.entry.state,
                DeviceState::Probing
                    | DeviceState::Unidentified { .. }
                    | DeviceState::NoAccess { .. }
            );
            if !wanted || slot.probe_running || Instant::now() < slot.next_probe {
                continue;
            }
            slot.probe_running = true;
            let id = slot.entry.id;
            let candidate = slot.entry.candidate.clone();
            let drivers = self.drivers.clone();
            let messages = self.messages.clone();
            // One thread per candidate, so a slow one does not hold up others.
            thread::spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    probe(&drivers, &candidate)
                }))
                .unwrap_or_else(|_| DeviceState::Unidentified {
                    error: Some("driver crashed while probing".into()),
                });
                if let Err(unsent) = messages.send(Message::Probed(id, result))
                    && let Message::Probed(_, DeviceState::Ready(instrument)) = unsent.0
                {
                    instrument.close();
                }
            });
        }
    }

    fn probed(&mut self, id: u64, result: DeviceState) {
        let slot = self.slots.iter_mut().find(|s| s.entry.id == id);
        let Some(slot) = slot else {
            // Unplugged in the meantime.
            if let DeviceState::Ready(instrument) = result {
                instrument.close();
            }
            return;
        };
        slot.probe_running = false;
        slot.next_probe = Instant::now() + RETRY_INTERVAL;
        if slot.entry.state == DeviceState::Ignored {
            if let DeviceState::Ready(instrument) = result {
                instrument.close();
            }
            return;
        }
        if let DeviceState::Ready(instrument) = &result {
            let address = &slot.entry.candidate.address;
            tracing::info!("{address} is a {}", instrument.driver_id());
        }
        slot.entry.state = result;
    }

    fn set_ignored(&mut self, candidate: Candidate, ignored: bool) {
        for slot in &mut self.slots {
            if slot.entry.candidate != candidate {
                continue;
            }
            if ignored {
                slot.close();
                slot.entry.state = DeviceState::Ignored;
            } else if slot.entry.state == DeviceState::Ignored {
                slot.entry.state = DeviceState::Probing;
                slot.next_probe = Instant::now();
            }
        }
        if ignored {
            self.ignored.insert(candidate);
        } else {
            self.ignored.remove(&candidate);
        }
    }

    fn publish_changes(&self) {
        let entries: Vec<_> = self.slots.iter().map(|s| s.entry.clone()).collect();
        self.publish.send_if_modified(|current| {
            let changed = *current != entries;
            *current = entries;
            changed
        });
    }
}

fn interested(driver: &Arc<dyn Driver>, candidate: &Candidate) -> bool {
    candidate.driver.is_none_or(|id| id == driver.id()) && driver.matches(candidate)
}

/// Ask every interested driver in turn until one recognises the candidate.
fn probe(drivers: &[Arc<dyn Driver>], candidate: &Candidate) -> DeviceState {
    let mut error = None;
    for driver in drivers.iter().filter(|d| interested(d, candidate)) {
        tracing::debug!("probing {} for {}", candidate.address, driver.name());
        match driver.probe(candidate) {
            Ok(Some(instrument)) => return DeviceState::Ready(instrument),
            Ok(None) => {}
            Err(Error::NoAccess(path)) => return DeviceState::NoAccess { path },
            Err(e) => {
                tracing::debug!("{}: {}: {e}", candidate.address, driver.name());
                error = Some(e.to_string());
            }
        }
    }
    DeviceState::Unidentified { error }
}
