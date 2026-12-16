// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

// Sends true when Ctrl+Q is pressed, with or without Shift. Listens on the
// window, since nothing needs to have the focus.

window.addEventListener(
    "keydown",
    (event) => {
        if (!event.ctrlKey || event.altKey || event.metaKey) return;
        if (event.key.toLowerCase() !== "q") return;
        event.preventDefault();
        event.stopImmediatePropagation();
        if (!event.repeat) dioxus.send(true);
    },
    { capture: true },
);

// The channel closes when the script ends.
await new Promise(() => {});
