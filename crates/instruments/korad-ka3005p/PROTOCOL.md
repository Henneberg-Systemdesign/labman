# Korad KA3005P protocol

Sources: the command list of the identical RND 320-KA3005P, the Korad user
manual, <https://sigrok.org/wiki/Korad_KAxxxxP_series>, and queries to a supply
with firmware 2.0.

## Link

- USB id `0416:5011`, a generic Winbond virtual COM port. 9600 baud, 8N1.
- ASCII without any terminator in either direction. A pause ends a command, so
  commands must not follow each other too quickly. Line ends are errors.
- While commands arrive, the front panel of the supply is blocked.

## Commands

| Command             | Reply                | Remark                          |
|---------------------|----------------------|---------------------------------|
| `*IDN?`             | `KORADKA3005PV2.0\0` | Newer ones differ in spacing and add a serial number |
| `STATUS?`           | 1 byte               | See below                       |
| `VSET1?` `VOUT1?`   | `28.00`              | Setting and measured value      |
| `ISET1?` `IOUT1?`   | `3.000`              | `ISET1?` adds a stray 6th byte after `*IDN?` was used |
| `VSET1:28.00`       |                      |                                 |
| `ISET1:3.000`       |                      |                                 |
| `OUT1` `OUT0`       |                      | Output                          |
| `OCP1` `OVP1` ...   |                      | Protections                     |
| `BEEP1` `BEEP0`     |                      | Said not to work reliably       |
| `RCL1` `SAV1` ...   |                      | Memory 1 to 5                   |

## Status

| Bit  | Meaning                                           |
|------|---------------------------------------------------|
| 0x01 | Constant voltage, else constant current           |
| 0x10 | Beep                                              |
| 0x20 | Documented as lock, according to sigrok OVP or OCP. Not used. |
| 0x40 | Output on                                         |

Only the queries, and the status `10` with the output off, have been checked
with a real supply so far.
