# PeakTech 4390 protocol

The vendor does not document the protocol. This description was derived from
PeakTech's "DMM Tool" 2.0.2025.0324 and from the photos on
<https://sigrok.org/wiki/PeakTech_4390>.

Checked against a real meter so far: link settings, frame layout and timing,
and the display "0.L MΩ AUTO" (`A5 A5 03 70 ED 08 40 20 00 00`). The remaining
symbols have not been checked yet.

## Link

- Silicon Labs CP2102 USB/UART bridge, USB id `10c4:ea60`, serial number `0001`.
  These are the chip's defaults and do not identify the meter.
- 4800 baud, 8N1, DTR on, RTS off.
- One way, meter to PC. The adapter contains a single phototransistor (PT204)
  and an empty footprint where a transmitter would be. The vendor software
  never sends anything to this model.
- The meter transmits only while "USB" is shown on its display. Hold REL/USB
  for 2 seconds to switch that on or off.

## Frame

10 bytes in 21 ms, every 0.5 seconds, a copy of the LCD segments. The two sync bytes are always `A5`.

| Byte | 80   | 40 | 20  | 10   | 08 | 04  | 02   | 01    |
|------|------|----|-----|------|----|-----|------|-------|
| 0, 1 | sync |    |     |      |    |     |      |       |
| 2    | −    | 1e | 1f  | 1a   | AC | DC  | AUTO | USB?  |
| 3    | P1   | 2e | 2f  | 2a   | 1d | 1c  | 1g   | 1b    |
| 4    | P2   | 3e | 3f  | 3a   | 2d | 2c  | 2g   | 2b    |
| 5    | P3   | 4e | 4f  | 4a   | 3d | 3c  | 3g   | 3b    |
| 6    | F    | Ω  | REL | HOLD | 4d | 4c  | 4g   | 4b    |
| 7    | m    | %  | M   | beep | µ  | n   | k    | diode |
| 8    | °F   | °C | ?   | ?    | A  | V   | Hz   | batt  |
| 9    | ?    | ?  | ?   | ?    | ?  | MIN | MAX  | ?     |

`USB?` was set in the recorded frames and is probably the USB symbol.

`1a` is segment a of the leftmost digit, `P1` the decimal point after it.

Not transmitted, or not known to be:

- Bar graph. Like the vendor software, we calculate it from the reading.
- TRMS. Like the vendor software, we show it together with AC.
- Switch position. It follows from the unit symbols, except that plain Ω can
  also be selected in the diode/continuity position. That is shown as Ω.
  Without data we show OFF, although possibly only the USB mode is off.
