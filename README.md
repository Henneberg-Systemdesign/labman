# Lab Manager application

A modular UI application to control your lab instruments from your computer.

## List of supported modules
- PeakTech 4390 USB DMM (display only, the meter cannot be controlled remotely)

## Build and run

Needs Rust 1.88 or later. On Linux also WebKitGTK 4.1, GTK 3 and libudev, and
access to serial ports (group `uucp` on Arch, `dialout` on Debian).

    cargo run

Instruments can be connected and disconnected at any time.

### PeakTech 4390

Hold REL/USB for 2 seconds until USB appears on the display. Without that the
meter sends nothing and cannot be recognised.

Its USB id is that of a generic CP2102 bridge, so the application briefly opens
every device with this id to listen, and repeats that every few seconds until a
meter is found. If this disturbs another device, for example a microcontroller
board that resets, click "Ignore" next to it.

### Simulators

Without an instrument at hand, start its simulator and pass on the variable it
prints. The application then uses only this port and leaves real instruments
alone.

    cargo run -p peaktech-4390 --example simulator
    LABMANAGER_SERIAL_PORTS=/dev/pts/N cargo run

## Structure

| Path                   | Content                                                  |
|------------------------|----------------------------------------------------------|
| `crates/core`          | Connections, discovery, probing, hotplug. No UI.         |
| `crates/ui`            | Interface between the application and the modules        |
| `crates/instruments/*` | One crate per instrument: protocol, driver, front view   |
| `crates/app`           | The application, with the list of modules in `main.rs`   |

To add an instrument, create a crate in `crates/instruments` that implements

- `Driver`: which devices to probe, and how to recognise the instrument,
- `Instrument`: the connected instrument,
- `Module`: the driver together with its front view,

and add it to `modules()` in `crates/app/src/main.rs`. Several drivers may claim
the same USB id, they are probed one after the other.

Discovery covers USB serial ports. Other interfaces are added as
`DiscoverySource` and, if needed, as `Address`. TCP connections can already be
opened, but nothing searches the network yet.
