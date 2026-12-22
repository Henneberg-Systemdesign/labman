// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

use std::{
    io::{self, ErrorKind},
    mem,
    net::{SocketAddr, ToSocketAddrs},
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};

use labman_core::{
    Address, Cancel, Candidate, Driver, Error, Instrument, Parameter, ParameterError, Value,
    scpi::{
        Scpi,
        scope::{Model, Requests, Server, execute},
    },
};
use tokio::sync::watch;

use crate::{
    layout::{LIGHTS, Numbers},
    remote::{Opened, Remote, Touch},
    screen::{Access, Picture, Screen},
};

/// Set in the menu of the oscilloscope, this is the default.
const PORT: u16 = 5025;
/// For connecting and for every reply.
const TIMEOUT: Duration = Duration::from_secs(5);
/// Without requests of scripts, the connection is checked this often.
const IDLE_TIME: Duration = Duration::from_secs(5);
/// Between screenshots, unless the user does something.
const POLL_TIME: Duration = Duration::from_millis(40);
/// At least between pictures for the front, which have to be encoded.
const FRAME_TIME: Duration = Duration::from_millis(100);
/// Before trying again to open the remote front panel.
const RETRY_TIME: Duration = Duration::from_secs(2);
/// Failed requests in a row to the web server after which the oscilloscope
/// counts as lost.
const MAX_FAILURES: u32 = 3;

/// For scripts.
static MODEL: Model = Model {
    channels: 4,
    trigger_sources: &[
        ("ch1", "CH1"),
        ("ch2", "CH2"),
        ("ch3", "CH3"),
        ("ch4", "CH4"),
        ("external", "EXT"),
        ("line", "LINE"),
    ],
    trigger_types: &[
        ("edge", "EDGE"),
        ("pulse", "WIDT"),
        ("logic", "LOG"),
        ("video", "TV"),
        ("bus", "BUS"),
        ("timeout", "TIM"),
    ],
};

pub struct RsRtb2004Driver;

impl Driver for RsRtb2004Driver {
    fn id(&self) -> &'static str {
        "rs-rtb2004"
    }

    fn name(&self) -> &'static str {
        "Rohde & Schwarz RTB2004"
    }

    fn matches(&self, candidate: &Candidate) -> bool {
        matches!(candidate.address, Address::Tcp(_))
    }

    fn network_port(&self) -> Option<u16> {
        Some(PORT)
    }

    /// Connecting does not change any setting.
    fn probe(&self, candidate: &Candidate) -> Result<Option<Arc<dyn Instrument>>, Error> {
        let Address::Tcp(host) = &candidate.address else {
            return Ok(None);
        };
        let mut scpi = Scpi::new("RTB2004", candidate.address.open_tcp(TIMEOUT)?);
        let serial = match scpi.identify()? {
            Some(id) if id.model == "RTB2004" => {
                tracing::info!("RTB2004: {}, {}", id.serial, id.firmware);
                // Part number and serial number.
                let serial = id.serial.rsplit('/').next().unwrap_or_default();
                serial.to_owned()
            }
            _ => return Ok(None),
        };
        let web = web_address(&mut scpi, host);
        Ok(Some(Arc::new(Scope::start(scpi, serial, web))))
    }
}

/// Of the web server, or why there is none.
fn web_address(scpi: &mut Scpi, host: &str) -> Result<SocketAddr, String> {
    let reply = scpi
        .query("SYST:COMM:INT:ETH:HTTP?")
        .map_err(|e| e.to_string())?;
    let port: u16 = reply
        .parse()
        .map_err(|_| format!("the web interface is switched off ({reply})"))?;
    let host = host.rsplit_once(':').map_or(host, |(host, _)| host);
    let address = format!("{host}:{port}").to_socket_addrs();
    let address = address.map_err(|e| e.to_string())?.next();
    address.ok_or_else(|| format!("{host} has no address"))
}

/// What the user does at the front, by the names of [`crate::layout::CONTROLS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Press(&'static str),
    Release(&'static str),
    /// Clicks, positive for clockwise.
    Turn(&'static str, i32),
    /// In pixels of the screen.
    Touch(u16, u16, Touch),
    /// In pixels of the screen, positive scrolls up.
    Wheel(u16, u16, i32),
}

struct Shared {
    /// Of scripts.
    requests: Requests,
    /// Of the user, not sent yet.
    inputs: Mutex<Vec<Input>>,
    input_added: Condvar,
    screen: watch::Sender<Screen>,
    stop: AtomicBool,
}

impl Shared {
    fn inputs(&self) -> MutexGuard<'_, Vec<Input>> {
        self.inputs.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn stopping(&self) -> bool {
        self.stop.load(Relaxed)
    }

    /// Returns early when there is input, or when stopping.
    fn wait(&self, timeout: Duration) {
        let inputs = self.inputs();
        let _ = self
            .input_added
            .wait_timeout_while(inputs, timeout, |inputs| {
                inputs.is_empty() && !self.stopping()
            });
    }

    /// Ends both threads, and nobody can wait for an answer any more.
    fn finish(&self) {
        self.stop.store(true, Relaxed);
        self.requests.finish();
        self.input_added.notify_all();
    }

    fn update(&self, change: impl FnOnce(&mut Screen)) {
        self.screen.send_if_modified(|screen| {
            let before = screen.clone();
            change(screen);
            *screen != before
        });
    }
}

/// A connected oscilloscope. All methods return immediately.
pub struct Scope {
    shared: Arc<Shared>,
    serial: String,
}

impl Scope {
    fn start(scpi: Scpi, serial: String, web: Result<SocketAddr, String>) -> Self {
        let screen = Screen {
            lights: vec![[0; 3]; LIGHTS.len()],
            ..Screen::default()
        };
        let shared = Arc::new(Shared {
            requests: Requests::new(&MODEL),
            inputs: Mutex::default(),
            input_added: Condvar::new(),
            screen: watch::Sender::new(screen),
            stop: AtomicBool::new(false),
        });
        let worker = shared.clone();
        thread::spawn(move || {
            if let Err(e) = serve_scripts(scpi, &worker) {
                tracing::info!("RTB2004: {e}");
            }
            worker.finish();
        });
        let worker = shared.clone();
        thread::spawn(move || {
            let result = match web {
                Ok(address) => operate(&Remote::new(address), &worker),
                Err(reason) => {
                    worker.update(|screen| screen.access = Access::Unavailable(reason));
                    Ok(())
                }
            };
            if let Err(e) = result {
                tracing::info!("RTB2004: the web interface: {e}");
                worker.finish();
            }
        });
        Self { shared, serial }
    }

    pub fn screen(&self) -> watch::Receiver<Screen> {
        self.shared.screen.subscribe()
    }

    /// Turns that have not been sent yet add up, and only the last move of a
    /// touch is sent.
    pub fn send(&self, input: Input) {
        let mut inputs = self.shared.inputs();
        match (inputs.last_mut(), input) {
            (Some(Input::Turn(last, clicks)), Input::Turn(id, more)) if *last == id => {
                *clicks += more;
            }
            (Some(last @ Input::Touch(_, _, Touch::Move)), Input::Touch(_, _, Touch::Move)) => {
                *last = input;
            }
            _ => inputs.push(input),
        }
        self.shared.input_added.notify_one();
    }
}

impl Instrument for Scope {
    fn driver_id(&self) -> &'static str {
        RsRtb2004Driver.id()
    }

    fn serial_number(&self) -> Option<String> {
        Some(self.serial.clone())
    }

    fn is_alive(&self) -> bool {
        self.shared.requests.is_alive()
    }

    /// The oscilloscope keeps its settings and goes on.
    fn close(&self) {
        self.shared.stop.store(true, Relaxed);
        self.shared.input_added.notify_all();
    }

    fn parameters(&self) -> Vec<Parameter> {
        self.shared.requests.parameters()
    }

    fn read(&self, name: &str, cancel: &Cancel) -> Result<Value, ParameterError> {
        self.shared.requests.read(name, cancel)
    }

    fn set(&self, name: &str, value: &Value, cancel: &Cancel) -> Result<(), ParameterError> {
        self.shared.requests.set(name, value, cancel)
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        self.close();
    }
}

fn serve_scripts(mut scpi: Scpi, shared: &Shared) -> io::Result<()> {
    let mut server = Server::new(&MODEL);
    let mut checked = Instant::now();
    while !shared.stopping() {
        shared.requests.wait(Duration::from_millis(200));
        let requests = shared.requests.take();
        if !requests.is_empty() {
            server.handle(&mut scpi, requests)?;
            checked = Instant::now();
        } else if checked.elapsed() >= IDLE_TIME {
            scpi.query("*STB?")?;
            checked = Instant::now();
        }
    }
    execute(&mut scpi, &server.restore())?;
    Ok(())
}

/// The remote front panel, while connected.
struct Session {
    key: u64,
    /// Screenshots so far.
    count: u64,
}

/// Keeps the remote front panel open, sends what the user does, and follows
/// the screen.
fn operate(remote: &Remote, shared: &Shared) -> io::Result<()> {
    let mut numbers = Numbers::default();
    let mut picture = Picture::default();
    let mut session = None::<Session>;
    let mut failures = 0;
    // Pixels have changed since the last picture for the front.
    let mut changed = false;
    let mut shown = Instant::now() - FRAME_TIME;
    while !shared.stopping() {
        let Some(open) = &mut session else {
            let opened = remote.open().and_then(|opened| {
                if numbers == Numbers::default() {
                    numbers = Numbers::parse(&remote.description()?);
                }
                Ok(opened)
            });
            let access = match opened {
                Ok(Opened::Session(key)) => {
                    session = Some(Session { key, count: 0 });
                    // The first screenshot of a session shows everything.
                    picture = Picture::default();
                    Access::Granted
                }
                Ok(Opened::Busy(holder)) => Access::Busy(holder),
                Err(e) => Access::Unavailable(e.to_string()),
            };
            let granted = access == Access::Granted;
            shared.update(|screen| screen.access = access);
            if !granted {
                // Nothing can be done with them.
                shared.inputs().clear();
                shared.wait(RETRY_TIME);
                shared.inputs().clear();
            }
            continue;
        };

        let inputs = mem::take(&mut *shared.inputs());
        let result = inputs
            .into_iter()
            .try_for_each(|input| send(remote, &numbers, input))
            .and_then(|()| remote.screenshot(open.key, open.count));
        open.count += 1;
        let data = match result {
            Ok(data) => {
                failures = 0;
                data
            }
            Err(e) => {
                failures += 1;
                if failures >= MAX_FAILURES {
                    return Err(e);
                }
                tracing::debug!("RTB2004: {e}");
                continue;
            }
        };
        match picture.apply(&data, numbers.light_count()) {
            Some(change) => {
                changed |= change.pixels;
                if let Some(lights) = change.lights {
                    let ordered: Vec<_> = numbers
                        .lights()
                        .iter()
                        .map(|n| n.and_then(|n| lights.get(n).copied()).unwrap_or([0; 3]))
                        .collect();
                    shared.update(|screen| screen.lights = ordered);
                }
            }
            None => {
                // A new session starts with the whole screen.
                tracing::warn!("RTB2004: unexpected screenshot of {} bytes", data.len());
                let _ = remote.close(open.key);
                session = None;
                continue;
            }
        }
        if changed && shown.elapsed() >= FRAME_TIME {
            let url = picture.url();
            shared.update(|screen| screen.url = url);
            changed = false;
            shown = Instant::now();
        }
        shared.wait(POLL_TIME);
    }
    if let Some(open) = session {
        remote.close(open.key)?;
    }
    Ok(())
}

fn send(remote: &Remote, numbers: &Numbers, input: Input) -> io::Result<()> {
    let control = |id| {
        numbers.control(id).ok_or_else(|| {
            let message = format!("the remote front panel has no {id}");
            io::Error::new(ErrorKind::Unsupported, message)
        })
    };
    let result = match input {
        Input::Press(id) => control(id).and_then(|(index, _)| remote.key(index, true)),
        Input::Release(id) => control(id).and_then(|(index, _)| remote.key(index, false)),
        Input::Turn(id, clicks) => {
            control(id).and_then(|(index, steps)| remote.knob(index, clicks, steps))
        }
        Input::Touch(x, y, touch) => remote.touch(x, y, touch),
        Input::Wheel(x, y, delta) => remote.wheel(x, y, delta),
    };
    match result {
        // Another firmware, which does not count as a lost connection.
        Err(e) if e.kind() == ErrorKind::Unsupported => {
            tracing::warn!("RTB2004: {e}");
            Ok(())
        }
        result => result,
    }
}
