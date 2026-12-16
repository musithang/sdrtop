<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../user_docs/pics/monas/monas-mark-on-dark-512.png">
    <img src="../../user_docs/pics/monas/monas-mark-on-light-512.png" alt="Monas" width="72">
  </picture>
</p>

<h1 align="center">The ionosphere, live</h1>

<p align="center">
  <b>Time signals off the sky, measured to a few thousandths of a hertz.</b><br>
  <sub>The ionosphere moves them. At dawn you can watch it happen.</sub>
</p>

## What you are looking at

A time-signal station like RWM near Moscow or WWV in Colorado transmits a
carrier whose frequency is about as exact as anything man-made gets. By the
time it reaches my desk it is not exact any more. It came by way of the
ionosphere, a few hundred kilometres up, and the ionosphere is never still.
When the layer that reflects the signal rises or sinks, the path gets longer
or shorter, and the carrier arrives a little off: a Doppler shift of
hundredths to tenths of a hertz on 10 MHz, and more when the sun comes up
over the path and the layer pours down into the new daylight.

The page shows each carrier as a strip, ten-second windows across and
tenths of a hertz up and down, with the line monasd found in each window
traced through it. Beside it is the globe: the transmitters, your radio,
the paths between them, and where the day ends right now. The strips
lighten where the sky 300 km above the path is sunlit, and the moments the
sun rises there and on the ground below are marked. Those moments are
worked out from the clock and the map, not measured. Whether the line
moves when they come is the measurement.

The catch is that a receiver measures every frequency against its own
oscillator, which drifts too. So the buttons tune pairs: RWM on 9996 kHz
and the 10 MHz carrier sit 4 kHz apart in one capture, the oscillator's
error shifts both by the same amount, and in their difference, the bottom
strip, it cancels. [METHOD.md](METHOD.md) has the numbers.

## No radio? Watch the recording

You need only Python 3 and a copy of this repository:

```sh
cd research/ionosphere
python3 -I server.py
```

and open <http://127.0.0.1:7380/?fixture> (it prints that too). It plays
eleven minutes of an evening, sixty times faster. I will be honest: it is
a quiet one. RWM stayed under the noise the whole time, so the differential
says "none yet" and why, and the 10 MHz line climbs about a hertz, which is
my radio warming up and not the sky. `&speed=1` plays it in real time, and
`&at=` with a locator draws the paths.

## Try it with a radio

You need an Airspy HF+ Discovery, an antenna that hears 10 MHz (a few
metres of wire out of the window will do), and Python 3. Other radios that
reach HF may work at their own sample rates, but I have only tried the HF+.

1. **Get monasd** 0.8.2 or newer: `cargo install monasd --locked`, or the
   [installer](../../README.md) with `--airspyhf`, which also puts in
   libairspyhf.
2. **Plug the radio in, and start the page live** from this folder:

   ```sh
   cd research/ionosphere
   python3 -I server.py --live
   ```

   It starts monasd for you, on a copy of `config.toml` in a folder of its
   own, and Ctrl-C stops both.
3. **Open it with your place**:
   <http://127.0.0.1:7380/?at=JN97&city=Budapest>, with your own
   [Maidenhead locator](https://en.wikipedia.org/wiki/Maidenhead_Locator_System)
   (or `?at=47.5,19.0`) and the name you want beside the dot. The page keeps
   it nowhere but in the address, so bookmark it.

The first window comes ten seconds after the start, then one every five.
The buttons along the top tune elsewhere: RWM with 5 MHz, RWM and CHU with
15 MHz, CHU alone, WWV on 20 MHz. Which ones you hear depends on the hour
and the season, and the page says so plainly when a carrier stays under the
noise. On 5, 10 and 15 MHz WWV, WWVH and BPM share the frequency, and from
here nobody can tell which of them a line is, so the page draws all three
paths and does not pick one.

## When to look

Most of the day the lines wander by a few hundredths of a hertz, which is
real but will not make anyone spill their coffee. The show is at dawn and
dusk over the path. For RWM heard in central Europe in winter, the sky
300 km above the path's midpoint catches the sun about two hours before
sunrise on the ground, so start a couple of hours before your
sunrise. During the day, a solar flare can make a sunlit path jump within
minutes; if one comes while you watch, you will see it.

## Your own recording

With `server.py --live` running, from this folder in a second terminal:

```sh
python3 -I capture.py dawn.json 180 --at JN97 --city Budapest
```

records three hours. It keeps your locator to its first four characters (a
square of about 150 by 110 km), the radio's name without its serial number,
and only the ±6 Hz the page draws, so three hours come to a few megabytes.
If you press a station button while it records, it stops there, because a
recording holds one set of carriers. Ctrl-C ends it early and keeps what it
has. Play it with <http://127.0.0.1:7380/?fixture=dawn.json>; `&speed=120`
gets three hours into a minute and a half, and `&from=60` starts an hour in.

## If it does not work

- **monasd stopped: no radio found.** Is the HF+ plugged in? It also needs
  libairspyhf: the installer's `--airspyhf` puts it in. The page and the
  terminal both say what monasd said last.
- **The radio is busy.** One program at a time: close SDR++, GQRX or anything
  else that has it open.
- **No line on any carrier.** At night the higher frequencies close, and in
  daytime the lower ones fade. Try another pair, or another hour. A longer
  antenna helps more than anything in `config.toml`.
- **Windows.** monasd runs on Linux, and unofficially on macOS. The
  [recording](#no-radio-watch-the-recording) plays anywhere Python does.

## In this folder

| File | |
|---|---|
| `index.html`, `server.py`, `config.toml` | The page, the little server that joins it to monasd, the radio's settings |
| `METHOD.md` | How the numbers are made, what the sun's moments are, and what the page does not show |
| `fixture.json` | Eleven minutes of an evening, the quiet one |
| `capture.py` | How to make your own |
| `land.py` | How the globe's land was made, from Natural Earth's public-domain map |
| `test/` | `node test/static.mjs`, `node test/scripts.mjs` and `node test/replay.mjs index.html fixture.json`: PASS or FAIL. `test/synth.mjs` makes a made-up dawn for them, and says so in the file |
