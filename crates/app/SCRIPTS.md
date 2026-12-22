# Scripts

A script sets up instruments, runs through a sequence and records measured
values:

```
let supply = instrument("rs-hmp2020");
let meter = instrument("peaktech-4390");
on_stop(|| supply.set("output", false));

supply.set("ch1.voltage", 0);
supply.set("ch1.current", 0.1);
supply.set("ch1.selected", true);
supply.set("ch2.selected", false);
supply.set("output", true);

for volts in [1, 2, 5] {
    supply.set("ch1.voltage", volts);
    sleep(1);
    record(#{ set: volts, measured: meter.read("value") });
}
```

A longer example is in `examples/sweep.rhai`.

## Writing and running

Click "Scripts" in the sidebar to write, open, save and run scripts. The
instruments stay visible and can still be operated while a script is running.

Below the script are its messages and recorded values, which can be saved as CSV.
The next run replaces them. If something is wrong with the script, the error is
shown there and its line is marked.

"Stop" ends the script and then runs what it has registered with `on_stop`.
Closing the application does the same, but asks before.

In the text field, Ctrl+S saves the script, Tab indents, and Shift+Tab leaves the
field.

### In the terminal

`labman --script sweep.rhai` opens the application with this script. With `--run`
it runs without the window, and writes the values to the standard output:

```
labman --script sweep.rhai --run > sweep.csv
```

Close the application before, an instrument can only be used by one of them.
Instruments on the network have to be entered in the application once.

## Functions

The language is [Rhai](https://rhai.rs/book/language/), with these additions. `i`
is an instrument.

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
| `wait_key()`, `wait_key("Next?")` | Waits for a key and returns it, see below |
| `i.collapse()`, `i.expand()`      | Shows only the display of the instrument, or all of it. No effect in the terminal |
| `on_stop(\|\| i.set("output", false))` | Runs at the end in any case: when the script is done, after an error, after "Stop", and after Ctrl+C |
| `print("text")`                   | Shows a message, which is not part of the CSV |

A script that switches something on should call `on_stop` before. It does not
help if the connection to the supply is lost or the process is killed: the supply
then keeps its output on.

`set` does not wait until the voltage has settled, so use `sleep` before
measuring.

### Keys

`wait_key` returns the character, like `"a"`, `"A"` or `"1"`, or the name of the
key: `"Enter"`, `"Space"`, `"Escape"`, `"Tab"`, `"Backspace"`, `"ArrowUp"`,
`"F1"` and so on. Ctrl, Alt and Shift alone do not count, nor do keys pressed
before the call.

```
while wait_key("Space to measure, any other key to end") == "Space" {
    record(#{ volts: meter.read("value") });
}
```

In the application, a text field that has the cursor gets the keys instead, so
click somewhere else first. While a script waits, Q and C go to the script and do
not close the application or collapse an instrument. Ctrl+Q still works, and so
does Ctrl+C in the terminal.

## Instruments

Scripts call an instrument by the name that was given to it with "Name…" in the
sidebar, or by its kind if there is only one. Values are in V, A, Ω and so on,
without prefix.

### Rohde & Schwarz HMP2020

The kind is `rs-hmp2020`.

| Parameter                                | Value      | Meaning              |
|------------------------------------------|------------|----------------------|
| `output`                                 | true/false | Of all selected channels |
| `ch1.selected`, `ch1.fuse`               | true/false | Same for `ch2`       |
| `ch1.voltage`, `ch1.current`             | number     | Settings             |
| `ch1.voltage_measured`, `ch1.current_measured` | number | Read only          |
| `ch1.constant_current`, `ch1.fuse_tripped`, `ch1.ovp_tripped` | true/false | Read only |

### Korad KA3005P

The kind is `korad-ka3005p`.

| Parameter                              | Value      | Meaning                |
|----------------------------------------|------------|------------------------|
| `output`                               | true/false |                        |
| `voltage`, `current`                   | number     | Settings               |
| `voltage_measured`, `current_measured` | number     | Read only              |
| `constant_current`                     | true/false | Read only              |
| `ocp`, `ovp`                           | true/false | Protections. An error when read before they have been set, since the supply does not tell |

The supply does not acknowledge anything, so `set` reads the value back and
fails if it is not right. This is not possible for `ocp` and `ovp`.

### Rohde & Schwarz HMO1202

The kind is `rs-hmo1202`. Settings:

| Parameter                           | Value      | Meaning                   |
|-------------------------------------|------------|---------------------------|
| `ch1.enabled`                       | true/false | Same for `ch2`            |
| `ch1.scale`, `ch1.position`         | number     | V per division, divisions |
| `ch1.coupling`                      | text       | `"DC"`, `"AC"` or `"GND"` |
| `ch1.bandwidth_limit`, `ch1.inverted` | true/false |                         |
| `ch1.probe`                         | number     | Attenuation, like 10      |
| `time.scale`, `time.position`       | number     | s per division, s         |
| `trigger.mode`                      | text       | `"auto"` or `"normal"`    |
| `trigger.type`                      | text       | `"edge"`, `"pulse"`, `"logic"` or `"video"` |
| `trigger.source`                    | text       | `"ch1"`, `"ch2"`, `"external"` or `"line"` |
| `trigger.level`                     | number     | V, of the present source  |
| `trigger.slope`                     | text       | `"rising"`, `"falling"` or `"either"` |
| `trigger.coupling`                  | text       | `"DC"`, `"AC"` or `"HF"`  |
| `peak_detect`                       | true/false | For both channels         |
| `running`                           | true/false | Like the key RUN/STOP     |
| `single`                            | true/false | Starts a single acquisition. False again when it is complete |

Measured values, which are read only:

| Parameter                                                   | Unit |
|-------------------------------------------------------------|------|
| `ch1.peak_to_peak`, `ch1.maximum`, `ch1.minimum`, `ch1.amplitude`, `ch1.mean`, `ch1.rms` | V |
| `ch1.frequency`                                             | Hz   |
| `ch1.period`, `ch1.rise_time`, `ch1.fall_time`, `ch1.pulse_width` | s |
| `ch1.duty_cycle`                                            | %    |

They refer to what is visible on the screen. Other than for the other
instruments, they may be from just before the call. To be sure, use a single
acquisition:

```
scope.set("single", true);
while scope.read("single") { sleep(0.1); }
let volts = scope.read("ch1.peak_to_peak");
```

Reading something else of the same channel takes about 0.3 seconds longer than
reading the same again. The measurements use places 5 and 6 of the oscilloscope,
and appear on its screen. The previous settings of these places are put back when
the instrument is disconnected.

### Rohde & Schwarz RTB2004

The kind is `rs-rtb2004`. Settings and measured values are those of the
HMO1202, for the channels `ch1` to `ch4`, with these differences:

| Parameter          | Value | Meaning                                       |
|--------------------|-------|-----------------------------------------------|
| `trigger.type`     | text  | Also `"bus"` and `"timeout"`                  |
| `trigger.source`   | text  | `"ch1"` to `"ch4"`, `"external"` or `"line"`. Has to suit the type: a channel cannot be the source of a bus trigger |

The measurements use places 3 to 6 of the oscilloscope, for channels 1 to 4.

### Voltcraft VC650BT

The kind is `voltcraft-vc650bt`.

| Parameter                   | Value      | Meaning                           |
|-----------------------------|------------|-----------------------------------|
| `value`                     | number     | Read only. `inf` if out of range, an error in HOLD |
| `unit`, `function`          | text       | Read only, like `"V"` and `"DC voltage"` |
| `auto_range`, `hold`, `rel` | true/false |                                   |

### PeakTech 4390

The kind is `peaktech-4390`. It has the same parameters as the VC650BT, but all of
them are read only, since the meter cannot be controlled. `value` is also an error
while it shows MIN or MAX. Reading takes up to a second, because the meter sends
its display only twice per second.
