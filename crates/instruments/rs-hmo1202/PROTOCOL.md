# Rohde & Schwarz HMO1202 protocol

Sources: the SCPI programmers manual and the user manual (version 04) of the
HMO1002 and HMO1202, the reply to `SYST:TREE?`, which lists all commands, and
tests with an oscilloscope with firmware 5.886.

## Link

- SCPI over TCP, port 5025 unless changed in the interface menu ("IP Port").
- Commands and replies are lines that end with `\n`.
- Several commands or queries go into one line, as in `CHAN1:SCAL 1;:TIM:SCAL?`.
  The replies come in one line, separated by `;`. Queries that are sent as
  separate lines without waiting for the replies are lost.
- A line of queries takes 50 ms, all 53 settings the driver needs 80 ms. A
  command takes 0.1 to 0.8 s, `AUT` more than 1 s.
- The keys of the oscilloscope keep working.
- `SYST:ERR?` replies `0,"No error"`, or the oldest error.

## Screen

`HCOP:DATA?` returns the picture as a block of binary data, `#535506...`, within
250 ms. The format depends on `HCOP:LANG` (`BMP`) and `HCOP:COL:SCH` (`COL`),
which the driver sets if necessary and puts back when it disconnects.

It is a bitmap of 640 by 520 pixels with 8 bits and RLE compression. The first 40
lines are a header with the logo, which is not on the real screen.

There is no command that tells which channel is selected. The driver sees it by
the color of its name above the short menu, in the rightmost 20 pixels: yellow
is channel 1, cyan is channel 2 and red is quick math. Without such a name, some
other menu is open, or everything is switched off.

## Keys

There is no command to press a key, or to operate the menus of the oscilloscope.
The driver uses the commands with the same effect:

| Command                      | Values                    | Remark             |
|------------------------------|---------------------------|--------------------|
| `CHAN1:STAT`                 | `1` `0`                   | `1` also selects the channel |
| `CHAN1:COUP`                 | `DCL` `ACL` `GND`         | No command for 50 Ω |
| `CHAN1:BAND` `CHAN1:POL`     | `FULL` `B20`, `NORM` `INV` |                   |
| `CHAN1:SCAL` `CHAN1:POS`     | V, divisions              | A new scale also changes the trigger level |
| `PROB1:SET:ATT:MAN`          | `1.0000E+01`              | Also changes the scale |
| `CALC:QMAT:STAT`, `:OPER`    | `ADD` `SUB` `MUL` `DIV`   | `:SCAL?` was always `9.91E+37` (not a number) |
| `TIM:SCAL` `TIM:POS`         | s                         | Larger positions move the trigger to the left |
| `TIM:ZOOM:STAT`, `:SCAL`, `:POS` | s, %                  |                    |
| `TRIG:A:MODE`                | `AUTO` `NORM`             |                    |
| `TRIG:A:SOUR`                | `CH1` `CH2` `EXT` `LINE` `PATT` |              |
| `TRIG:A:LEV1`, `LEV2`, `LEV5` | V                        | 5 is the external input |
| `TRIG:A:TYPE`                | `EDGE` `WIDT` `TV` `LOG`  |                    |
| `TRIG:A:EDGE:SLOP`           | `POS` `NEG` `EITH`        |                    |
| `TRIG:A:EDGE:COUP`           | `DC` `AC` `HF`            |                    |
| `TRIG:A:EDGE:FILT:LPAS`, `NREJ` | `1` `0`                | Switch each other off |
| `RUN` `STOP` `SING`          |                           |                    |
| `ACQ:STAT?`                  | `RUN` `STOP` `BRE` `COMP` | `STOP` while a single acquisition is armed, `COMP` after it, `BRE` after `STOP` |
| `STAT:OPER:COND?`            | Bit 3                     | Waiting for a trigger |
| `CHAN:ARIT`                  | `OFF` `AVER` `ENV` `FILT` | For all channels. `ACQ:TYPE AVER` changes this as well |
| `ACQ:TYPE`                   | `REFR` `ROLL`             |                    |
| `CHAN:TYPE`                  | `SAMP` `PDET` `HRES`      | For all channels   |
| `MEAS:AON` `MEAS:AOFF` `MEAS:ALL?` |                     | Quick View         |
| `CURS:STAT`, `:FUNC`         | `HOR` `VERT` `PAIR` ...   | `HOR` measures voltage |
| `CURS:X1P`, `X2P`, `Y1P`, `Y2P` | s, V                   | Only kept while cursors are on |
| `DISP:VSCR:ENAB`, `:POS`     | Divisions, 2 to -10       | Virtual screen     |
| `DISP:INT:WAV`               | 0 to 100                  |                    |
| `TST:SET` `NEXT` `PREV` `ACL` |                          | Markers. Error -200 if there are none |
| `AUT`                        |                           | Autoset            |

Values out of range cause error -222, positions and levels are limited then.

All of this has been tried with a real oscilloscope, without a signal.

## Measurements

For scripts. These are from the programmers manual, and have not been tried with a
real oscilloscope yet.

| Command                     | Values                    | Remark              |
|-----------------------------|---------------------------|---------------------|
| `MEAS1:ENAB`                | `1` `0`                   | Places 1 to 6       |
| `MEAS1:SOUR`                | `CH1` `CH2` ...           | A second one only matters for delay and phase |
| `MEAS1:MAIN`                | `FREQ` `PER` `PEAK` `UPE` `LPE` `AMPL` `MEAN` `RMS` `RTIM` `FTIM` `PPW` `PDCY` ... | `NONE` after a reset |
| `MEAS1:RES? FREQ`           |                           | `9.91E+37` if there is no result |

The driver uses place 5 for channel 1 and place 6 for channel 2, so that it does not
have to change the source all the time. It puts back the settings of these places
when it disconnects.
