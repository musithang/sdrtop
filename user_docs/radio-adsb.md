# The sky · Radio › Aircraft › ADS-B

← [User guide](README.md)

Every airliner above you says, twice a second and to anyone listening, who
it is, where it is, how high and how fast. That is **ADS-B**, at 1090 MHz.
Most programs that read it draw a map, as if you were the air traffic
controller. I am not, and neither, I suspect, are you. So this screen draws
the sky the way you see it from the garden: the horizon unrolled across the
top, every aircraft where to look for it, and the one question a map never
answers at a glance: when will it be closest to me?

The receiver is sdrtop's own, written from the published standards: no
dump1090 underneath, no library. What it cannot read, it says it cannot
read.

![The Sky screen on made-up traffic over Budapest](pics/adsb/sky.png)

*The screen at 191 by 41, on made-up traffic over Budapest: the panels'
test sample, none of it received. What a real recording gives is
[further down](#how-it-was-checked).*

## Before you listen

ADS-B is sent in the clear for anyone to receive, and in most places
receiving it is fine. Check your own country's rules if you mean to publish
what you hear. None of it is for navigating anything: a position on this
screen is what an aircraft said, read by a hobby receiver.

**Set your position first:** Options, Station. Without it there is no sky
to draw: the aircraft are still decoded and their card still fills, but
where to look and when each comes closest need a place to look from, and
the screen says so instead of guessing one.

## Getting there

Open the menu, choose the **Radio** tile, and go in: **Aircraft › ADS-B ·
1090 MHz**. Arriving tunes the radio to 1090 MHz and sets 2.5 MS/s; start RX
with `Space`.

**The radio has to give IQ samples, reach 1090 MHz and offer 2.5 MS/s
exactly**, the one rate the receiver is qualified to keep up with live.
A radio that cannot is refused on the menu, with the one reason that
applies. The receiver also reads 10 MS/s, but at one and a half times the time
the samples took on my laptop, so live it would miss a third of the sky.
That waits until it is faster.

If you tune away while the screen is up, or change the rate, nothing is
decoded and the sky says why, rather than looking empty.

## The sky

The top panel is the horizon as you would turn on the spot: north at the
left edge, south in the middle (the title says which way the middle
faces; `←` `→` turn it 45° at a time). Up is elevation, on a scale that
gives the low sky the room, because that is where nearly everything is:
an airliner at cruise 250 km away is under 2° up. On a wide terminal the panel is
17 rows tall, 13 under 150 columns.

- **Each aircraft** is a mark pointing the way it flies across your sky,
  its callsign (or its address, until a name is heard) beside it, and
  under that how high to look and how far it is.
- **The chosen aircraft** is drawn in the accent colour, with a solid line
  behind it, where it was, and a dashed one ahead: where it will be **if it
  holds its course**, which the legend says, because it is a forecast and
  not something heard. The line behind is broken where the aircraft went
  unheard for more than 20 seconds. I was not there either.
- **A position that has gone stale** (no new one for 15 seconds) is drawn
  as a hollow mark and dated: `25 s ago`.
- **The sun**, so you know which part of the sky you will be squinting
  into.
- **The skyline** along the bottom is your aerial's horizon, as this session measured
  it: in each direction, the lowest an aircraft has been placed at. Under
  the shade, nothing has been heard yet. A direction nobody has flown
  through is marked `unknown`, not drawn as a wall.

## Passes

Under the sky, one lane per aircraft, ordered by **who comes closest to
you, and when**. Each lane runs from five minutes ago to ten minutes ahead.
Left of `now` is what was heard, bright; right of it is the forecast, dim,
on the same elevation scale as the sky, so a bar is how high it is in your
sky at that minute. Then the closest point: how long until it, how far, and
where to look then.

A pass already behind you says `passed 2:34 ago`. An aircraft that has not
said its speed over the ground gets no forecast, and the lane says that
instead. More aircraft than rows: the last line says how many are further
down the order.

**While nothing has passed the checksum**, this panel is the quiet
account instead: blocks in, what was lost on the way, how many preambles
were seen and what became of them. An empty sky and a deaf aerial look the
same from the outside, and this is how you tell them apart.

## The map

North up, you at the cross, rings around you, how far apart at the foot of
the map. The rings are ground distance, not how far your aerial reaches. `z` steps the range: 25, 50,
100, 150, 250 and 400 km to the edge. The chosen aircraft has its course
ahead dashed, as on the sky, and every aircraft a line behind it. The large and medium airports nearby are drawn
as `△` from [OurAirports](../CREDITS.md#data), and always give way to an
aircraft wanting the same spot. The chosen aircraft beyond the edge sits on
the rim, in the direction it is; the others out there are counted at the foot.

## The aircraft card

The chosen aircraft: its address, how many frames were heard from it and
how long since the last. Then **LOOK** and **UP** in big digits, the bearing
and the elevation, for when you are standing outside with the laptop.

Every row beside a value says how old it is. A row nothing has been heard
for says that, in words: `no airspeed heard`, `one CPR half heard, the
other not yet`. **CLOSEST** is the forecast again, with *if it holds its
course* on its own line under it, so it cannot be mistaken for a
measurement. **LEVEL** is the frame's preamble contrast, which is how
clearly the pulses stood out, not a power in dBm.

An aircraft is listed from its second frame, and let go when nothing has
been heard from it for 60 seconds.

## Keys and the mouse

`↑` `↓` choose an aircraft down the passes' order, `←` `→` turn the sky, `z`
the map's range. A click on an aircraft, on the sky, on the map or on its
lane, chooses it. The choice follows the aircraft, not the row, so it stays
on the same aircraft when the order changes or the window is resized. The
whole list is in [the keyboard guide](keys.md#general).

## How a frame is read

A Mode S frame is 120 µs of on-off pulses. The receiver looks for the four
pulses of its preamble on the power of the samples, fits where they start
to an eighth of a sample, and reads the 112 bits by the energy in each
half of each bit. A frame is kept only when its 24-bit checksum is exactly
right: no repaired bits, because a repaired frame from a busy sky is as
likely to be a different aircraft as the right one.

A checksum of 24 bits still lets chance through now and then. I fed the
receiver plain noise and counted: about 13 000 tries a second, so with no
aerial at all it would invent an aircraft every twenty minutes or so. That is
why one frame lists nobody. The second frame from the same address does, and
a real aircraft sends that within a second.

From a kept frame: the callsign, the altitude (pressure or GNSS, and the
card says which), the speed over the ground and the course, the airspeed
when that is what was sent, and the climb. **The position** comes in two
halves, even and odd, and only the two together say where: they are
paired when both come from the same aircraft within 10 seconds, timed by
the samples and not by when the computer got round to them. A block of
samples lost on the way does not part them, because the lost samples are
still counted. A retune or a new stream does, and a half from before it
waits for a partner that will not come rather than being paired across
it.

## How it was checked

I have listened to real traffic with it, and everything on the screen did
what it should. That is a good evening and not a measurement, because the
aircraft I missed did not write in to complain. So the receiver was also
checked against a public recording: `modes1.bin` from [antirez's
dump1090](https://github.com/antirez/dump1090/tree/efe64db3c6ba1520291331628a33c1e208e851a6/testfiles),
0.18 seconds of samples of one aircraft at 2 MS/s from an RTL-SDR, with
dump1090's own decode of it as the reference. They are cuttings and not one
stretch: the aircraft comes down 4250 ft in them, which at the rate it
gives takes about two and a half minutes.

Moved onto the receiver's 2.5 MS/s grid and fed through the same worker a
radio feeds, it gives 184 frames with a good checksum. 156 of the 157
frames dump1090 reports in the file are among them, each within one sample
of where dump1090 put it. The other 28 are frames only this receiver kept,
not yet confirmed by a second decoder.

One strong aircraft says little about the weak ones, so I also made 1500
frames of my own per level, buried them in noise, and gave both programs the
same air: dump1090 at the 2 MS/s it runs at, with its one-bit repair on,
and this receiver at its own 2.5 MS/s. The level is the pulse over the
noise in 2 MHz.

| Pulse over noise | dump1090 | sdrtop |
|---|---|---|
| 10 dB | 29 | 160 |
| 12 dB | 312 | 1029 |
| 14 dB | 733 | 1439 |
| 18 dB | 1077 | 1500 |
| 24 dB | 1228 | 1500 |

Neither made a frame up here. Much of the difference is the faster sampling: at
2 MS/s this receiver loses to dump1090 until about 24 dB, which is why it
does not run there. It is a simulation, with clean pulses and no other
traffic on top of them, and dump1090 here is antirez's original, not its
younger relatives. What the frames say was checked too: about twenty
thousand made-up callsigns, altitudes, velocities and positions, every one
read back right.

What dump1090 hears and this does not is in the next section.

![The Sky screen on a public recording](pics/adsb/replay.png)

*The recording on the screen. The station is set to Valletta for the
picture, which is my choice and not part of the recording; the aircraft,
AMC421, is what it said. The lone dot in the south is a position paired
across two of the cuttings, which nothing in the samples gives away.*

## What it does not do

Only ADS-B's own frames (DF17) are read: no replies to a radar (the Mode S
short and Comm-B frames, with the squawk), so an aircraft that sends no
ADS-B is not listed. No Mode A or C, no TIS-B or other DF18 frames, no
surface positions, no position from a single half. Nothing is sent anywhere:
no feeding of the aircraft-tracking networks, and no transmitting, ever.
monasd serves the same aircraft at `GET /v1/adsb`
([the API](api.md)).
