# Rohde & Schwarz RTB2004 protocol

Sources: the reply to `SYST:TREE?`, the web interface of the oscilloscope and
its script `screencam.js`, and tests with an oscilloscope with firmware 02.400.

The oscilloscope is operated by touch, which SCPI cannot do. The front in the
application uses the remote front panel of the web interface instead, which
passes on keys, knobs and touches. Scripts use SCPI.

## SCPI

- TCP port 5025, lines that end with `\n`, several commands in one line
  separated by `;`, like the HMO1202.
- `*IDN?` replies `Rohde&Schwarz,RTB2004,1333.1005k04/111342,02.400`: part number
  and serial number, then the firmware.
- `SYST:COMM:INT:ETH:HTTP?` is the port of the web server, normally 80.
- Unknown headers give no reply, and error -113 in `SYST:ERR?`.
- Connecting does not lock the keys or the touch screen.

The commands that scripts use are those of the HMO1202, see its `PROTOCOL.md`.
The differences:

| Command                  | Values                                 | Remark |
|--------------------------|----------------------------------------|--------|
| `CHAN1` to `CHAN4`, `PROB1` to `PROB4` |                          | Four channels |
| `TRIG:A:LEV1` to `LEV4`, `LEV5` |                                 | Channels, 5 is the external input |
| `TRIG:A:SOUR`            | `CH1` to `CH4` `EXT` `LINE` `SBUS1` ... | Must suit the type: channels fail with error -221 while the type is `BUS` |
| `TRIG:A:TYPE`            | `EDGE` `WIDT` `TV` `LOG` `BUS` `TIM` `LINE` |    |
| `MEAS1:ENAB` to `MEAS6`  |                                        | Six places, `MEAS7` is error -114 |
| `MEAS1:MAIN`             | as the HMO1202, and `NONE`             | `NONE` can be set |
| `CALC:QMAT`, `TRIG:A:EDGE:FILT:LPAS`, `DISP:VSCR` |               | Do not exist |
| `HCOP:DATA?`             |                                        | PNG of 1280 by 824 pixels, the top 24 lines are a header that is not on the screen. Takes 600 ms |

Scripts use measurement places 3 to 6 for channels 1 to 4, and put back their
settings when they disconnect.

## Remote front panel

HTTP on the port above. The server closes the connection after each reply, and
does not send `Content-Length`.

| Request                                   | Reply |
|-------------------------------------------|-------|
| `GET /screencam_sfp.htm`                  | Opens a session. The page contains `screenCamInit(true, KEY, r)`. 503 if another computer has a session, with "remote controlled by: ADDRESS" in the page |
| `POST /screencam_unlock?key=KEY`          | 204, closes the session |
| `GET /sfp`                                | JSON with `buttons`, `leds` and `view`: the areas of keys, knobs, lights and the screen in a picture of the front of 2110 by 900 pixels |
| `GET /screenshot?img=N&key=KEY`           | What has changed on the screen, see below. `N` counts from 0 |
| `POST /button?index=I&pressed=1`, `=0`    | 204. Key `I` of `buttons` goes down and up. Holding it works as on the oscilloscope |
| `POST /button?index=I&angle=A`            | 204. Turns knob `I` by `A - h / 2` clicks, where `h` is its value in `buttons`: 180 for positions and the level, 15 for the others. Positive is clockwise |
| `POST /mouse?x=X&y=Y&type=T`              | 204. Touch at pixel X, Y of the screen: 1 down, 2 move, 0 up. A tap needs some time between down and up |
| `POST /wheel?x=X&y=Y&delta=D`             | 204. Scrolls at X, Y, 1 up and -1 down |

A session ends by itself after about 5 seconds without screenshots. The
requests for keys, knobs and touches are accepted without a session too.

Turning the vertical position stops at 0, like the knob of the oscilloscope.

### Screenshots

Screenshots of a session are differences to the one before, so the first one is
the whole screen of 1280 by 800 pixels. A whole screen is about 20 to 30 kB,
small changes about 2 kB, and a screenshot takes about 20 ms. Less than 8 bytes
means that nothing has changed.

The first 8 bytes are left, top, width and height of the area that has changed,
each 16 bits, little endian. The pixels of the area follow line by line, as codes.
The lowest 2 bits of the first byte of a code are its kind, the next 2 bits say
where its value is:

| Bits 2 and 3 | Value |
|--------------|-------|
| 0            | the upper 4 bits of the byte |
| 1            | the next byte |
| 2            | the next 2 bytes, little endian |
| 3            | the next 4 bytes, little endian |

| Kind | Meaning |
|------|---------|
| 0    | Copy value pixels from the line above |
| 1    | Repeat the pixel before value times |
| 2    | The color at index value in the list of colors of this screenshot, which starts with transparent at 0 |
| 3    | The color value as `0xAARRGGBB`, which is added to the list |

Transparent pixels stay as they were. After the area, the screenshot may have
the colors of all lights, 4 bytes each in the order of `leds`: blue, green, red
and one more byte. Black means off. The first screenshot has them, later ones
only when one has changed.

The lights are those in keys, and four others: `TRIGGERED`, the rings
`VERTPOS` and `VERTSCALE` around the vertical knobs in the color of the
selected channel, and `SCROLLBAR` beside the universal knob.
