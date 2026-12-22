// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

// Drag instruments with Ctrl and the left mouse button, resize them with Ctrl
// and the wheel, collapse or expand them with a double click on the display or
// with C. Shows which instrument is which for a while after I. Sends
// { drop: [moved, target] } when one is dropped on another,
// { resize: [instrument, steps] } with positive steps to enlarge,
// { collapse: instrument } to collapse it, or to expand it again.
//
// Listens on the window while events are still on their way down, so that the
// instrument below the mouse does not notice: its keys act on mouse down, and
// knobs on the wheel.

const instrumentOf = (element) => element?.closest?.(".bench .instrument");
const id = (instrument) => Number(instrument.dataset.id);

// A wheel notch is at least this much, touchpads send many smaller steps.
const SCROLL_STEP = 30;

let drag = null;
// Instrument being resized or collapsed, until the mouse moves. Its size changes
// the layout, which may put another one below the mouse.
let current = null;
// Where the mouse was last seen
let mouse = { x: 0, y: 0 };
// Hides the identities again
let identifying = null;
const IDENTIFY_TIME = 8000;
// Until the mouse leaves, to select and copy
const IDENTIFY_CHECK = 500;

// What Ctrl and the wheel or C refer to
function choose(instrument) {
    if (!current?.instrument.isConnected) {
        current = instrument && { instrument, scrolled: 0 };
    }
    return current;
}

function update() {
    const { instrument, bench, x, y, startX, startY } = drag;
    // Scrolling moves the place the instrument came from.
    const dx = x - startX + bench.scrollLeft;
    const dy = y - startY + bench.scrollTop;
    instrument.style.transform = `translate(${dx}px, ${dy}px)`;

    const target = instrumentOf(document.elementFromPoint(x, y));
    if (target !== drag.target) {
        drag.target?.classList.remove("target");
        target?.classList.add("target");
        drag.target = target;
    }
}

function finish() {
    const { instrument, target } = drag;
    drag = null;
    document.body.classList.remove("arranging");
    instrument.classList.remove("dragged");
    instrument.style.transform = "";
    target?.classList.remove("target");
    return target && [id(instrument), id(target)];
}

function swallow(event) {
    event.preventDefault();
    event.stopImmediatePropagation();
}

function listen(name, handler) {
    window.addEventListener(name, handler, { capture: true, passive: false });
}

listen("mousedown", (event) => {
    if (drag) {
        swallow(event);
        return;
    }
    const instrument = instrumentOf(event.target);
    if (event.button !== 0 || !event.ctrlKey || !instrument) return;
    swallow(event);
    const bench = instrument.closest(".bench");
    const { clientX: x, clientY: y } = event;
    drag = {
        instrument,
        bench,
        target: null,
        x,
        y,
        startX: x + bench.scrollLeft,
        startY: y + bench.scrollTop,
    };
    document.body.classList.add("arranging");
    instrument.classList.add("dragged");
});

listen("mousemove", (event) => {
    // Layout changes cause events without movement.
    if (event.clientX !== mouse.x || event.clientY !== mouse.y) {
        mouse = { x: event.clientX, y: event.clientY };
        current = null;
    }
    if (!drag) return;
    swallow(event);
    // The button was released where we could not see it.
    if (!(event.buttons & 1)) {
        finish();
        return;
    }
    drag.x = event.clientX;
    drag.y = event.clientY;
    update();
});

listen("mouseup", (event) => {
    if (!drag) return;
    swallow(event);
    if (event.button !== 0) return;
    const move = finish();
    if (move) dioxus.send({ drop: move });
});

listen("wheel", (event) => {
    // With Ctrl held, the browser turns vertical into horizontal scrolling.
    const delta = event.deltaY || event.deltaX;
    if (drag) {
        swallow(event);
        drag.bench.scrollTop += delta;
        update();
    } else if (event.ctrlKey) {
        swallow(event);
        const resized = choose(instrumentOf(event.target));
        if (!resized) return;
        resized.scrolled += delta;
        if (Math.abs(resized.scrolled) >= SCROLL_STEP) {
            const steps = -Math.sign(resized.scrolled);
            resized.scrolled = 0;
            dioxus.send({ resize: [id(resized.instrument), steps] });
        }
    }
});

listen("dblclick", (event) => {
    if (event.button !== 0 || event.ctrlKey) return;
    const instrument = instrumentOf(event.target.closest(".display"));
    if (instrument) dioxus.send({ collapse: id(instrument) });
});

// On the body, since Dioxus replaces the classes of the application.
function identify() {
    document.body.classList.add("identifying");
    clearTimeout(identifying);
    const hide = () => {
        if (document.querySelector(".identity > div:hover")) {
            identifying = setTimeout(hide, IDENTIFY_CHECK);
        } else {
            document.body.classList.remove("identifying");
        }
    };
    identifying = setTimeout(hide, IDENTIFY_TIME);
}

listen("keydown", (event) => {
    const key = event.key.toLowerCase();
    if (!["c", "i"].includes(key) || event.repeat || drag) return;
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    // For the script, see keys.js
    if (document.querySelector(".app.wants-key")) return;
    // Typed into a script or a name
    if (event.target.closest?.("input, textarea")) return;
    if (key === "i") {
        identify();
        return;
    }
    const hovered = document.querySelector(".bench .instrument:hover");
    const collapsed = choose(hovered);
    if (collapsed) dioxus.send({ collapse: id(collapsed.instrument) });
});

// The channel closes when the script ends.
await new Promise(() => {});
