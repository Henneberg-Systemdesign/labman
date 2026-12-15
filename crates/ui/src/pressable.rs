// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

use std::time::Duration;

use dioxus::prelude::*;

const HOLD: Duration = Duration::from_secs(2);

/// SVG group that works like a key with an optional second function when held
/// for 2 seconds. Has the class `key`.
#[component]
pub fn Pressable(
    onpress: EventHandler<()>,
    /// Without this, `onpress` already fires when the key goes down.
    onhold: Option<EventHandler<()>>,
    children: Element,
) -> Element {
    // Number of the press in progress, to tell it from later ones.
    let mut pressed = use_signal(|| None::<u32>);
    let mut presses = use_signal(|| 0_u32);
    rsx! {
        g {
            class: "key",
            onmousedown: move |e| {
                e.prevent_default();
                let Some(onhold) = onhold else {
                    onpress.call(());
                    return;
                };
                presses += 1;
                let this = presses();
                pressed.set(Some(this));
                spawn(async move {
                    tokio::time::sleep(HOLD).await;
                    if pressed() == Some(this) {
                        pressed.set(None);
                        onhold.call(());
                    }
                });
            },
            onmouseup: move |_| {
                if pressed().is_some() {
                    pressed.set(None);
                    onpress.call(());
                }
            },
            onmouseleave: move |_| pressed.set(None),
            {children}
        }
    }
}
