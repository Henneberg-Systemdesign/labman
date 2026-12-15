# Voltcraft VC650BT protocol

Sources: the documentation of [dmm-tools](https://github.com/antoinecellerier/dmm-tools)
for the VC-880, which follows Voltcraft's "VC880 Protocol Rev 2.4", the manual
of the VC650BT, and tests with a real VC650BT. What the tests confirmed is
marked with ✓.

## Connection

- Silicon Labs CP2110, USB id `10c4:ea80`. This is a HID device and not a
  serial port, see `crates/core/src/cp2110.rs`. ✓
- 9600 baud, 8 data bits, **even parity**, 1 stop bit. ✓ The protocol document
  says "no parity". The meter can be heard like that, but ignores every command.
- The meter sends only after REL/PC was held for 2 seconds.

## Frames

Both directions: `AB CD`, length, type, data, checksum. The length counts
everything after it. The checksum is the 16 bit sum of all bytes before it,
high byte first. ✓

| Type | Direction | Meaning                                                   |
|------|-----------|-----------------------------------------------------------|
| `01` | meter     | Live data, every 0.25 s without being asked ✓              |
| `FF` | meter     | Result of a command: 0 done, 1 send again, 2 error ✓       |
| `00` | both      | Device id. Not used here: the meter then repeats its id and sends no live data for a few seconds ✓ |

### Live data

| Byte  | Content                                                          |
|-------|------------------------------------------------------------------|
| 0     | Function, see `Function::ALL` in `src/protocol.rs`               |
| 1     | Range, `'0'` is the lowest                                       |
| 2-8   | Main display, sign and digits as text ✓                          |
| 9-15  | Small display, right. Reference value for REL, threshold for COMP ✓ |
| 16-22 | Small display, left. Number of stored values                     |
| 23-25 | Bar graph, sign and 00 to 40 ✓                                   |
| 26-32 | Status bits, see `flags!` in `src/protocol.rs`                   |

Example, -0.0004 V DC:
`ab cd 24 01 00 30 2d 30 2e 30 30 30 34 20 20 20 20 20 20 20 20 20 20 30 30 30 30 2d 30 30 34 30 30 35 30 31 08 06 db`

## Commands

The type is the command, there is no data. It takes up to about a second until
the effect shows up in the live data.

| Code | Key                    | Tested                                       |
|------|------------------------|----------------------------------------------|
| `41` | SERIES LOG             | no                                           |
| `43` | MAX/MIN held           | ✓                                            |
| `45` | CLEAR                  | no                                           |
| `46` | RANGE                  | ✓ first press: manual, then 4, 40, 400, 1000 V and around again |
| `47` | RANGE held             | ✓                                            |
| `48` | REL                    | ✓                                            |
| `49` | MAX/MIN                | ✓ first press: MAX, then MIN, AVG and around again |
| `4A` | H                      | ✓                                            |
| `4B` | LIGHT                  | no effect, but neither has the key on the tested meter. The light bit is always on |
| `4C` | SHIFT                  | ✓                                            |
| `4D` | COMP                   | ✓                                            |
| `4E` | SAVE                   | no                                           |
| `4F` | CLEAR while comparing  | no                                           |
| `5B` | PASS BEEP              | no                                           |
| `5C` | NG BEEP                | no                                           |

`5A` (REL/PC held) ends the connection and is not used.

Not available remotely: the rotary switch, LOAD/SETUP with its arrow keys,
SLEEP, and the 400 kΩ input impedance.

## Open

- Functions other than DC volts, and their range tables.
- Meaning of the memory bit: it is on all the time with no values stored.
