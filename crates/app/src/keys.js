// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

// Sends "quit" when Q or Ctrl+Q is pressed, with or without Shift. While the
// running script waits for a key, it gets all keys without Ctrl, sent as
// { key: name }. Listens on the window, since nothing needs to have the focus.

const MODIFIERS = ["Shift", "Control", "Alt", "AltGraph", "Meta", "CapsLock", "NumLock"];
// Do not say which key it is.
const UNKNOWN = ["Dead", "Process", "Unidentified"];

function meaning(event) {
    if (event.altKey || event.metaKey) return null;
    const isQ = event.key.toLowerCase() === "q";
    if (event.ctrlKey) return isQ ? "quit" : null;
    // Typed into a script or a name
    if (event.target.closest?.("input, textarea")) return null;
    if (!document.querySelector(".app.wants-key")) return isQ ? "quit" : null;
    // These have keys of their own.
    if (document.querySelector(".overlay") || event.target.closest?.(".help")) return null;
    if (MODIFIERS.includes(event.key) || UNKNOWN.includes(event.key)) return null;
    return { key: event.key === " " ? "Space" : event.key };
}

window.addEventListener(
    "keydown",
    (event) => {
        const pressed = meaning(event);
        if (!pressed) return;
        // Must not press the button that has the focus, either.
        event.preventDefault();
        event.stopImmediatePropagation();
        if (!event.repeat) dioxus.send(pressed);
    },
    { capture: true },
);

// The channel closes when the script ends.
await new Promise(() => {});
