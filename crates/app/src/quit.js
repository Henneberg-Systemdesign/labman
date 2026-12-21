// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

// Sends true when Q or Ctrl+Q is pressed, with or without Shift. Listens on the
// window, since nothing needs to have the focus.

window.addEventListener(
    "keydown",
    (event) => {
        if (event.altKey || event.metaKey) return;
        if (event.key.toLowerCase() !== "q") return;
        // Typed into a script or a name
        if (!event.ctrlKey && event.target.closest?.("input, textarea")) return;
        event.preventDefault();
        event.stopImmediatePropagation();
        if (!event.repeat) dioxus.send(true);
    },
    { capture: true },
);

// The channel closes when the script ends.
await new Promise(() => {});
