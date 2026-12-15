// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

// Drag instruments with Ctrl and the left mouse button, resize them with Ctrl
// and the wheel. Sends
// { drop: [moved, target] } when one is dropped on another,
// { resize: [instrument, steps] } with positive steps to enlarge.
//
// Listens on the window while events are still on their way down, so that the
// instrument below the mouse does not notice: its keys act on mouse down, and
// knobs on the wheel.

const instrumentOf = (element) => element?.closest?.(".bench .instrument");
const id = (instrument) => Number(instrument.dataset.id);

// A wheel notch is at least this much, touchpads send many smaller steps.
const SCROLL_STEP = 30;

let drag = null;
// Instrument being resized, until the mouse moves. Its size changes the layout,
// which may put another one below the mouse.
let resize = null;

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
    if (resize && (event.clientX !== resize.x || event.clientY !== resize.y)) {
        resize = null;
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
        if (!resize?.instrument.isConnected) {
            const instrument = instrumentOf(event.target);
            if (!instrument) return;
            const { clientX: x, clientY: y } = event;
            resize = { instrument, x, y, scrolled: 0 };
        }
        resize.scrolled += delta;
        if (Math.abs(resize.scrolled) >= SCROLL_STEP) {
            const steps = -Math.sign(resize.scrolled);
            resize.scrolled = 0;
            dioxus.send({ resize: [id(resize.instrument), steps] });
        }
    }
});

// The channel closes when the script ends.
await new Promise(() => {});
