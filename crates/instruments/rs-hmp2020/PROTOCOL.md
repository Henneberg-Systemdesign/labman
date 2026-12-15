# Rohde & Schwarz HMP2020 protocol

Sources: the user manual of the HMP series (1178.6833.02, version 05), and
queries to a supply with firmware 2.70 and the HO732 Ethernet/USB interface.

## Link

- SCPI over TCP, port 5025 unless changed in the interface menu of the supply.
- Commands and replies are lines that end with `\n`.
- Only one connection is served at a time. Others are accepted, but get no
  reply.
- Several commands can be sent at once as separate lines, but not in one line
  separated by `;`.
- A reply takes 6 ms, or 10 ms together with the selection of a channel.

## Channels

`INST:NSEL 1` or `2` selects the channel that most other commands refer to. The
driver sends it together with every such command, since it may also be changed
by somebody else.

## Commands

| Command                      | Reply     | Remark                           |
|------------------------------|-----------|----------------------------------|
| `*IDN?`                      | `ROHDE&SCHWARZ,HMP2020,<serial>,HW50010003/SW2.70` | |
| `SYST:ERR?`                  | `0, "No error"` | Oldest error               |
| `SYST:MIX`                   |           | The front panel works along with remote control |
| `SYST:LOC`                   |           | Back to the front panel only     |
| `VOLT?` `CURR?`              | `28.000` `3.0000` | Settings                 |
| `VOLT? MAX`                  | `32.050`  |                                  |
| `CURR? MAX`                  | `10.0100` | Channel 2: `5.0100`              |
| `CURR? MIN`                  | `0.0010`  |                                  |
| `VOLT 28.000` `CURR 3.0000`  |           |                                  |
| `MEAS:VOLT?` `MEAS:CURR?`    | `0.000` `0.0000` |                           |
| `OUTP:SEL 1` `OUTP:SEL?`     | `1`       | Channel key                      |
| `OUTP:GEN 1` `OUTP:GEN?`     | `0`       | Output key, for all selected channels |
| `FUSE 1` `FUSE?`             | `0`       | Switch off at the current limit  |
| `STAT:QUES:INST:ISUM1:COND?` | `0`       | See below, `ISUM2` for channel 2 |

The manual describes `OUTP:SEL` and `OUTP:GEN` as "setting only", but they can be
queried.

## Condition

| Bit | Meaning                     |
|-----|-----------------------------|
| 0   | Constant current            |
| 1   | Constant voltage            |
| 4   | Too hot                     |
| 9   | Overvoltage protection tripped |
| 10  | Fuse tripped                |

When a protection trips, the supply deselects the channel, while the output stays
on for the other one. `OUTP:SEL 1` resets the protection and switches the channel
on again. With a low current limit, the fuse may then trip at once, because the
output capacitors of the supply are charged.

Everything except the bit for overheating has been checked with a real supply,
without a load.
