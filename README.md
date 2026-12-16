# Lab Manager application

A modular UI application to control your lab instruments from your computer.

## List of supported modules
- PeakTech 4390 USB DMM (display only, the meter cannot be controlled remotely)
- Korad KA3005P power supply
- Voltcraft VC650BT bench multimeter
- Rohde & Schwarz HMP2020 two-channel power supply (Ethernet)
- Rohde & Schwarz HMO1202 two-channel oscilloscope (Ethernet)

## Build and run

Needs Rust 1.88 or later. On Linux also WebKitGTK 4.1, GTK 3 and libudev, and
access to serial ports (group `uucp` on Arch, `dialout` on Debian).

    cargo run

Instruments can be connected and disconnected at any time.

To rearrange them, hold Ctrl and drag one onto another with the left mouse
button. It takes the place of the other one. The mouse wheel scrolls while
dragging. Keys and knobs do not react to clicks with Ctrl held.

To resize an instrument, hold Ctrl and turn the mouse wheel over it.

Order and sizes are kept until the application is closed.

### Names

Click "Name…" next to a connected instrument to give it a name. It is shown
above the instrument and can be used in scripts, which is necessary if there are
several of the same kind. The name belongs to

- the serial number, if the instrument reports one: HMP2020, HMO1202, and newer
  KA3005P,
- otherwise the USB port, including all hubs on the way. Plug the instrument into
  the same port again to keep its name. This needs Linux.
- otherwise the address.

To give the name to another instrument, first click "Forget name" below "Not
connected". Names are stored in the configuration file described below.

### Instruments on the network

These are not found automatically. Enter the IP address or host name below the
name of the instrument in the sidebar, if needed with a port as in
`192.168.1.2:5025`. The application connects whenever the instrument is
switched on, until the address is removed.

The addresses are stored in `~/.config/labman/config.toml` on Linux, and in the
usual place for configuration files on other systems:

    [network]
    rs-hmp2020 = ["192.168.1.2"]
    rs-hmo1202 = ["192.168.1.3:5026"]

    [[instruments]]
    name = "left meter"
    driver = "voltcraft-vc650bt"
    usb-port = "0000:00:14.0/4.2"

### PeakTech 4390

Hold REL/USB for 2 seconds until USB appears on the display. Without that the
meter sends nothing and cannot be recognised.

Its USB id is that of a generic CP2102 bridge, so the application briefly opens
every device with this id to listen, and repeats that every few seconds until a
meter is found. If this disturbs another device, for example a microcontroller
board that resets, click "Ignore" next to it.

### Korad KA3005P

While the application is connected, the supply blocks its own front panel.
Closing the application does not switch the output off, the supply keeps
running with the last settings.

- Knob: scroll, or drag up and down. `<` and `>` select the digit, "Volt / Curr"
  selects what is adjusted.
- M1 to M4: click to recall, which switches the output off. Hold for 2 seconds
  to save.
- OCP: hold for 2 seconds to switch the beep on or off.
- Lock: locks the controls in the application, except for switching the output
  off. Hold for 2 seconds to unlock.

The supply does not report whether OCP and OVP are on. Their lights are only
right after they have been switched in the application.

### Voltcraft VC650BT

Hold REL/PC for 2 seconds until the meter beeps. Without that it sends nothing
and cannot be recognised.

Its USB interface is a HID device, which Linux only lets root open. The
application shows the command that grants access until the meter is unplugged:

    sudo setfacl -m u:$USER:rw /dev/hidrawN

To make this permanent, optionally create
`/etc/udev/rules.d/70-labman.rules` with this line and plug the meter in
again:

    SUBSYSTEM=="hidraw", ATTRS{idVendor}=="10c4", ATTRS{idProduct}=="ea80", TAG+="uaccess"

Keys work as on the meter, including the second function when held for 2
seconds. Holding CLEAR deletes all stored values. Not available remotely: the
rotary switch, LOAD/SETUP, the left and right keys, Low Imp., SLEEP, and
switching off the USB interface.

### Rohde & Schwarz HMP2020

The keys of the supply keep working while the application is connected. Closing
the application does not switch the output off. The supply serves only one
network connection at a time.

- Ch1, Ch2: select the channels that are switched by Output. Green means
  constant voltage, red constant current.
- Voltage, Current: press, then select the channel with Ch1 or Ch2. Change the
  value with the knob (scroll, or drag up and down) or the up and down keys, and
  select the digit with the left and right keys.
- Fuse: press, then switch the fuse of a channel with Ch1 or Ch2.

Pressing one of these three again, or waiting for 10 seconds, returns to
normal. The display shows measured values of channels that are on, otherwise
the settings. "OVP" or "FUSE" blinks when a protection has tripped and switched
the channel off. Press Ch1 or Ch2 to switch it on again. Not available: Track,
Store, Recall, Menu and Remote.

### Rohde & Schwarz HMO1202

The address needs a port if "IP Port" in the interface menu of the oscilloscope
is not 5025. Its keys keep working while the application is connected.

The application shows the real screen, about three times per second. Keys and
knobs work as on the oscilloscope:

- Knobs: scroll, or drag up and down. VOLTS/DIV and POSITION refer to the
  selected channel.
- CH1, CH2, MATH: select, or switch off what is already selected.
- The gray keys operate the menu beside them on the screen. The 50 Ω input
  cannot be switched remotely. VOLTS/DIV does not work for MATH.
- INTENS/PERSIST, CURSOR/MEASURE, DISPLAY, UTIL, MENU (vertical, for the
  probe), TYPE, SOURCE, FILTER and ACQUIRE open a menu that only exists in the
  application. MENU OFF or the same key closes it.
- SELECT knob: moves a cursor if cursors are on, otherwise it changes the
  intensity. COARSE/FINE selects the cursor, shown in red on the left of the
  knob. With SCROLL BAR, the knob moves the virtual screen.
- SET/CLR: sets a marker. Hold for 2 seconds to delete all markers.

A menu that was opened at the oscilloscope is visible, but has to be operated
there. TRIG'd only lights up in normal mode. Not available: KEYPAD, FFT, AUTO
MEASURE, SAVE/RECALL, SETUP, HELP, FILE/PRINT, POD, REF, BUS, the horizontal
MENU, and the power key.

### Scripts

A script sets up instruments, runs through a sequence and records measured
values. So far, scripts can use the HMP2020, the VC650BT and the PeakTech 4390.

Click "Scripts" in the sidebar to write, open, save and run them. The
instruments stay visible and can still be operated while a script is running.
Below the script are its messages and recorded values, which can be saved as
CSV. The next run replaces them. If something is wrong with the script, the
error is shown there and its line is marked. Ctrl+S saves the script, Tab
indents and Shift+Tab leaves the text field.

"Stop" ends the script and then runs what it has registered with `on_stop`.
Closing the application does the same, but asks before.

Scripts also run without the window, and write the values to the standard
output:

    cargo run -- run examples/sweep.rhai > sweep.csv

Close the application before, an instrument can only be used by one of them.
Instruments on the network have to be entered in the application once.

The language is [Rhai](https://rhai.rs/book/language/), with these additions:

| Function                          | Meaning                                  |
|-----------------------------------|------------------------------------------|
| `instrument("left meter")`        | The instrument with this name. Waits up to 10 seconds for it |
| `instrument("rs-hmp2020")`        | The same by kind. An error if there are several, also if one with an entered address is switched off |
| `instrument("rs-hmp2020", "192.168.1.2:5025")` | The same by address   |
| `i.set("ch1.voltage", 3.3)`       | Returns when the instrument has accepted it |
| `i.read("ch1.voltage_measured")`  | Returns a value measured after the call  |
| `i.parameters()`                  | Names of everything that can be read     |
| `record(#{ set: 1.5, meter: v })` | Writes a row. The time in seconds is added. All rows need the same columns, which are sorted by name |
| `sleep(0.5)`                      | Waits, in seconds                        |
| `prompt("Turn the switch")`       | Waits for "Continue", or Enter in the terminal |
| `on_stop(\|\| i.set("output", false))` | Runs at the end in any case: when the script is done, after an error, after "Stop", and after Ctrl+C |
| `print("text")`                   | Shows a message, which is not part of the CSV |

A script that switches something on should call `on_stop` before. It does not
help if the connection to the supply is lost or the process is killed: the
supply then keeps its output on.

`set` does not wait until the voltage has settled, so use `sleep` before
measuring. Values are in V, A, Ω and so on, without prefix.

| HMP2020                                  |            |                      |
|------------------------------------------|------------|----------------------|
| `output`                                 | true/false | Of all selected channels |
| `ch1.selected`, `ch1.fuse`               | true/false | Same for `ch2`       |
| `ch1.voltage`, `ch1.current`             | number     | Settings             |
| `ch1.voltage_measured`, `ch1.current_measured` | number | Read only          |
| `ch1.constant_current`, `ch1.fuse_tripped`, `ch1.ovp_tripped` | true/false | Read only |

| VC650BT                     |            |                                   |
|-----------------------------|------------|-----------------------------------|
| `value`                     | number     | Read only. `inf` if out of range, an error in HOLD |
| `unit`, `function`          | text       | Read only, like `"V"` and `"DC voltage"` |
| `auto_range`, `hold`, `rel` | true/false |                                   |

The PeakTech 4390 has the same parameters, but all of them are read only, since
the meter cannot be controlled. `value` is also an error while it shows MIN or
MAX. Reading takes up to a second, because the meter sends its display only twice
per second.

### Simulators

Without an instrument at hand, start its simulator and pass on the variable it
prints. The application then uses only this port and leaves real instruments
alone. It does not use the configuration file either.

    cargo run -p peaktech-4390 --example simulator
    cargo run -p korad-ka3005p --example simulator
    cargo run -p voltcraft-vc650bt --example simulator
    LABMAN_SERIAL_PORTS=/dev/pts/N cargo run

The simulators of the HMP2020 and HMO1202 print a network address instead. Enter
it in the application:

    cargo run -p rs-hmp2020 --example simulator
    cargo run -p rs-hmo1202 --example simulator
    LABMAN_SERIAL_PORTS= cargo run

Or name it when starting, which also works for scripts:

    LABMAN_NETWORK=rs-hmp2020=127.0.0.1:1234 cargo run

## Structure

| Path                   | Content                                                  |
|------------------------|----------------------------------------------------------|
| `crates/core`          | Connections, discovery, probing, hotplug. No UI.         |
| `crates/script`        | Runs scripts. No UI.                                     |
| `crates/ui`            | Interface between the application and the modules        |
| `crates/instruments/*` | One crate per instrument: protocol, driver, front view   |
| `crates/app`           | The application, with the list of modules in `main.rs`   |

To add an instrument, create a crate in `crates/instruments` that implements

- `Driver`: which devices to probe, and how to recognise the instrument,
- `Instrument`: the connected instrument,
- `Module`: the driver together with its front view,

and add it to `modules()` in `crates/app/src/main.rs`. Several drivers may claim
the same USB id, they are probed one after the other.

If the instrument reports its serial number, return it from `serial_number()`.
For use in scripts, `Instrument` also has to implement `parameters()`, `read()`
and `set()`.

Discovery covers USB serial ports and USB HID devices. Other interfaces are added as
`DiscoverySource` and, if needed, as `Address`. A driver for an instrument on the
network returns its usual TCP port from `network_port()`. The application then
has an entry field for its addresses.

For instruments that use SCPI, `labman_core::scpi` sends commands, receives
replies, and knows the parts that are the same everywhere. The commands
themselves are up to the driver.
