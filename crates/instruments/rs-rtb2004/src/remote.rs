// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! The remote front panel of the web interface: screenshots, and pressing keys,
//! turning knobs and touching the screen. See `PROTOCOL.md`.

use std::{
    io::{self, ErrorKind, Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(3);
/// More than a screenshot of the whole screen should be.
const MAX_REPLY: u64 = 1 << 24;

/// What a touch of the screen does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touch {
    Down,
    Move,
    Up,
}

/// Whether the remote front panel could be opened.
#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    /// The key of the session.
    Session(u64),
    /// Somebody else uses it, from this address.
    Busy(String),
}

/// The web server of the oscilloscope.
pub struct Remote {
    address: SocketAddr,
}

impl Remote {
    pub fn new(address: SocketAddr) -> Self {
        Self { address }
    }

    /// Only one remote front panel can be open at a time. It closes by itself
    /// after a few seconds without screenshots.
    pub fn open(&self) -> io::Result<Opened> {
        let (status, page) = self.request("GET", "/screencam_sfp.htm")?;
        let page = String::from_utf8_lossy(&page);
        match status {
            200 => parse_key(&page)
                .map(Opened::Session)
                .ok_or_else(|| invalid("the remote front panel has no session key")),
            503 => Ok(Opened::Busy(parse_holder(&page).unwrap_or_default())),
            _ => Err(invalid(&format!("the remote front panel replied {status}"))),
        }
    }

    pub fn close(&self, session: u64) -> io::Result<()> {
        self.post(&format!("/screencam_unlock?key={session}"))
    }

    /// Where the keys are, see [`crate::layout::Numbers`].
    pub fn description(&self) -> io::Result<String> {
        let (status, data) = self.request("GET", "/sfp")?;
        if status != 200 {
            return Err(invalid(&format!("the description replied {status}")));
        }
        Ok(String::from_utf8_lossy(&data).into_owned())
    }

    /// What has changed on the screen. `number` counts the screenshots of the
    /// session, from 0.
    pub fn screenshot(&self, session: u64, number: u64) -> io::Result<Vec<u8>> {
        let path = format!("/screenshot?img={number}&key={session}");
        let (status, data) = self.request("GET", &path)?;
        match status {
            200 => Ok(data),
            _ => Err(invalid(&format!("the screenshot replied {status}"))),
        }
    }

    pub fn key(&self, index: usize, pressed: bool) -> io::Result<()> {
        self.post(&format!(
            "/button?index={index}&pressed={}",
            u8::from(pressed)
        ))
    }

    /// Positive clicks are clockwise. `steps` is the number of clicks of a
    /// full turn, around which the oscilloscope expects the value.
    pub fn knob(&self, index: usize, clicks: i32, steps: u32) -> io::Result<()> {
        let angle = f64::from(clicks) + f64::from(steps) / 2.0;
        self.post(&format!("/button?index={index}&angle={angle}"))
    }

    /// In pixels of the screen.
    pub fn touch(&self, x: u16, y: u16, touch: Touch) -> io::Result<()> {
        let kind = match touch {
            Touch::Up => 0,
            Touch::Down => 1,
            Touch::Move => 2,
        };
        self.post(&format!("/mouse?x={x}&y={y}&type={kind}"))
    }

    /// Positive scrolls up.
    pub fn wheel(&self, x: u16, y: u16, delta: i32) -> io::Result<()> {
        self.post(&format!("/wheel?x={x}&y={y}&delta={delta}"))
    }

    fn post(&self, path: &str) -> io::Result<()> {
        match self.request("POST", path)? {
            (200..300, _) => Ok(()),
            (status, _) => Err(invalid(&format!("{path} replied {status}"))),
        }
    }

    /// Returns status and content. The server closes the connection after
    /// each reply and does not say how long the content is.
    fn request(&self, method: &str, path: &str) -> io::Result<(u16, Vec<u8>)> {
        let mut stream = TcpStream::connect_timeout(&self.address, TIMEOUT)?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let host = self.address.ip();
        let host = if host.is_ipv6() {
            format!("[{host}]")
        } else {
            host.to_string()
        };
        let length = if method == "POST" {
            "Content-Length: 0\r\n"
        } else {
            ""
        };
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{length}Connection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes())?;
        let mut reply = Vec::new();
        stream.take(MAX_REPLY).read_to_end(&mut reply)?;
        tracing::trace!("RTB2004: {method} {path}: {} bytes", reply.len());
        parse_reply(reply)
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message.to_owned())
}

fn parse_reply(mut reply: Vec<u8>) -> io::Result<(u16, Vec<u8>)> {
    let end = reply
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| invalid("the reply has no end of the header"))?;
    let header = String::from_utf8_lossy(&reply[..end]).into_owned();
    let status = header
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .ok_or_else(|| invalid("the reply has no status"))?;
    reply.drain(..end + 4);
    let length = header.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        let named = name.trim().eq_ignore_ascii_case("content-length");
        named.then(|| value.trim().parse::<usize>().ok()).flatten()
    });
    if let Some(length) = length {
        reply.truncate(length);
    }
    Ok((status, reply))
}

/// In the page, as `screenCamInit(true, 456418834, ...`.
fn parse_key(page: &str) -> Option<u64> {
    let start = page.find("screenCamInit(")? + "screenCamInit(".len();
    let mut arguments = page[start..].split(',');
    arguments.next()?;
    let key = arguments.next()?.trim();
    let end = key.find(|c: char| !c.is_ascii_digit()).unwrap_or(key.len());
    key[..end].parse().ok()
}

/// In the page, after "remote controlled by:".
fn parse_holder(page: &str) -> Option<String> {
    let start = page.find("remote controlled by:")? + "remote controlled by:".len();
    let rest = page[start..].replace("&nbsp;", " ");
    let holder = rest.trim_start().split(['<', ' ', '\n']).next()?;
    (!holder.is_empty()).then(|| holder.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        let reply = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{}".to_vec();
        assert_eq!(parse_reply(reply).unwrap(), (200, b"{}".to_vec()));
        let reply = b"HTTP/1.1 204 No Content\r\n\r\n".to_vec();
        assert_eq!(parse_reply(reply).unwrap(), (204, Vec::new()));
        let reply = b"HTTP/1.0 200 OK\r\ncontent-length: 2\r\n\r\nabc".to_vec();
        assert_eq!(parse_reply(reply).unwrap(), (200, b"ab".to_vec()));
        assert!(parse_reply(b"HTTP/1.1 200 OK\r\n".to_vec()).is_err());
        assert!(parse_reply(b"nonsense\r\n\r\n".to_vec()).is_err());
    }

    #[test]
    fn session_keys() {
        let page = "\t$.get( \"/sfp\", function(r) {\n\tscreenCamInit(true, 456418834, r );";
        assert_eq!(parse_key(page), Some(456418834));
        assert_eq!(
            parse_key("screenCamInit( false, 839020249 ) );"),
            Some(839020249)
        );
        assert_eq!(parse_key("<html></html>"), None);
    }

    #[test]
    fn who_has_it() {
        let page = "remote controlled by:&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;192.168.178.83</td></tr>";
        assert_eq!(parse_holder(page).as_deref(), Some("192.168.178.83"));
        assert_eq!(parse_holder("Service unavailable!"), None);
    }
}
