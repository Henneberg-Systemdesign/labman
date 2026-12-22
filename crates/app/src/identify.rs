// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Which instrument is which, shown over all of them for a while after the key
//! I, see `arrange.js`. Stays while the mouse is on it.

use std::time::Duration;

use dioxus::prelude::*;
use labman_core::{Address, InstrumentId, Mark};

/// Lines that tell this instrument apart from others of its kind: the name the
/// user gave it, the kind, where it is connected, and what its name belongs to
/// if that is not the address.
fn lines(
    name: Option<&str>,
    kind: &str,
    address: &Address,
    id: Option<&InstrumentId>,
) -> Vec<String> {
    let mut lines: Vec<_> = name.into_iter().map(str::to_owned).collect();
    lines.push(kind.to_owned());
    lines.push(match address {
        // Always with a port, the default one if the user entered none.
        Address::Tcp(host) => host.clone(),
        _ => address.to_string(),
    });
    if let Some(InstrumentId {
        mark: mark @ (Mark::Serial(_) | Mark::UsbPort(_)),
        ..
    }) = id
    {
        lines.push(mark.to_string());
    }
    lines
}

/// How long "Copied" is shown on the button.
const COPIED_TIME: Duration = Duration::from_secs(2);

/// Puts the text it receives on the clipboard. The clipboard API of the browser
/// is not available everywhere.
const COPY: &str = "
    const text = await dioxus.recv();
    const area = document.createElement('textarea');
    area.value = text;
    area.style.position = 'fixed';
    area.style.opacity = '0';
    document.body.appendChild(area);
    area.select();
    document.execCommand('copy');
    area.remove();
";

/// Covers the instrument, invisible until the application has the class
/// `identifying`. The text can be selected, and copied as a whole.
#[component]
pub fn Identity(
    name: Option<String>,
    kind: &'static str,
    address: Address,
    id: Option<InstrumentId>,
) -> Element {
    let lines = lines(name.as_deref(), kind, &address, id.as_ref());
    let text = lines.join("\n");
    let named = name.is_some();
    // Copies so far, to reset only after the last one
    let mut copies = use_signal(|| 0_u32);
    let mut copied = use_signal(|| false);
    let copy = move |_| {
        let copy = document::eval(COPY);
        if let Err(e) = copy.send(text.clone()) {
            tracing::warn!("cannot copy the identity: {e}");
            return;
        }
        copied.set(true);
        copies += 1;
        let copy = copies();
        spawn(async move {
            tokio::time::sleep(COPIED_TIME).await;
            if copies() == copy {
                copied.set(false);
            }
        });
    };
    rsx! {
        div { class: "identity",
            div {
                for (index, line) in lines.into_iter().enumerate() {
                    div { class: if index == 0 && named { "name" }, "{line}" }
                }
                button { onclick: copy, if copied() { "Copied" } else { "Copy" } }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(mark: Mark) -> InstrumentId {
        InstrumentId {
            driver: "korad-ka3005p".into(),
            mark,
        }
    }

    #[test]
    fn named_with_serial_number() {
        let serial = id(Mark::Serial("ABC123".into()));
        let address = Address::Serial("/dev/ttyACM0".into());
        assert_eq!(
            lines(Some("left"), "Korad KA3005P", &address, Some(&serial)),
            [
                "left",
                "Korad KA3005P",
                "/dev/ttyACM0",
                "serial number ABC123"
            ]
        );
    }

    #[test]
    fn unnamed_on_usb_port() {
        let port = id(Mark::UsbPort("0000:00:14.0/4.2".into()));
        let address = Address::Serial("/dev/ttyUSB0".into());
        assert_eq!(
            lines(None, "Korad KA3005P", &address, Some(&port)),
            ["Korad KA3005P", "/dev/ttyUSB0", "USB port 0000:00:14.0/4.2"]
        );
    }

    #[test]
    fn address_only_once() {
        let address = Address::Tcp("192.168.1.2:5025".into());
        let by_address = id(Mark::Address(address.to_string()));
        assert_eq!(
            lines(None, "R&S HMP2020", &address, Some(&by_address)),
            ["R&S HMP2020", "192.168.1.2:5025"]
        );
    }
}
