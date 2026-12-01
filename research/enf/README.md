<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../user_docs/pics/monas/monas-mark-on-dark-512.png">
    <img src="../../user_docs/pics/monas/monas-mark-on-light-512.png" alt="Monas" width="72">
  </picture>
</p>

<h1 align="center">The hum as a clock</h1>

<p align="center">
  <b>When was this recorded? The mains hum knows, to about a second.</b><br>
  <sub>Every recording made near the grid carries its frequency, and the grid never holds still.</sub>
</p>

## What you are looking at

The grid in continental Europe runs at 50 Hz, except that it never quite
does. It wanders by a few hundredths of a hertz as load and generation chase
each other, the same wander everywhere from Portugal to Poland, and
Fraunhofer ISE logs it once a second. A microphone near anything plugged in
hears that wander as hum at 50, 100, 150 Hz and up. So does a camera under a
light that flickers with the mains, but that is another story (see below).

`index.html` takes a recording and a day of the grid's log, follows every
harmonic of the hum on every channel, averages the ones that hold a line
into one trace, and slides that trace along the log, one second at a time.
Where it fits, and fits clearly better than anywhere else, is when the
recording started. Every step is drawn as it happens: the spectrum with the
grid's bands marked, a strip per harmonic with each window's reading or the
reason there is none, the trace, the search, the fit, and the rules the
answer had to pass. When one fails, the page says which one and gives no
estimate. Your files stay in the browser.

## Try the demo

Open `index.html` in a browser (no server needed) and press **Try the
demo**, or open it as `index.html?demo`. It makes up five minutes of a room
that hums at 100 and 200 Hz beside a motor turning a little slow, hides its
start somewhere in an hour of the real Freiburg log, and then goes looking.
It finds it 0.07 s from where it was hidden, which is easy to do when the
room never existed.

## Your own recording

1. **Record five to ten minutes** near something that hums: a phone
   charger, a transformer, an old fluorescent tube, a cheap LED lamp. A
   phone video is fine; the sound is what gets measured. Avoid the fridge.
   Mine turns out to be a very good motor and a very bad clock, and a motor
   runs a few percent slower than the mains, so its hum falls just outside
   where the grid can be.
2. **Fetch the grid's frequency** for the day from Energy-Charts:

   ```sh
   curl -fsSL 'https://api.energy-charts.info/v2/frequency?region=DE-Freiburg&start=2026-11-29T00%3A00Z&end=2026-11-30T00%3A00Z' \
     -o grid.json
   ```

   with your own date. Freiburg serves for anywhere on the continental
   European grid. Britain, Ireland, the Nordic countries and the Baltics
   run grids of their own and need a log of theirs.
3. **Drop both on the page.** If the file's name or its container carries a
   time, the page shows it beside the grid's answer, and **near the file's
   own time** searches only two minutes either side of it.

Be patient with short clips. Under 170 seconds of trace a stretch of grid
looks too much like too many others, so the page shows the best start and
withholds the estimate. My own two-minute phone video, in a room with an
LED that flickers, put the right start first or second of the whole day,
depending on exactly where the four-second windows fell. The same phone
names its videos three or four seconds before the first frame it keeps, so
the file name is not the answer either.

## What it does not tell you

- **The start of the sound, on the log's clock.** Whether that is also when
  the camera rolled, and how Fraunhofer ISE dates each second, are
  separate questions. The ± is from the trace's own noise and covers neither.
- **Only the sound.** Rolling-shutter cameras see the light's flicker as
  stripes, and `optical.py` reads them on the command line. It works on a
  steady scene under a light that flickers with the mains; the LED in my
  video flickers to its own clock instead.
- **A grid it has a log of.** The page checks that the recording and the
  log are both near 50 Hz or both near 60, and nothing finer.

## On the command line

The page is the friendly face of three tools here: `enf_trace` (in the
Monas crate) turns a WAV into a trace, `match.py` searches a reference for
it, and `optical.py` reads flicker from video. The page's search is a port
of `match.py` and its tests hold the two to the same answers. How they all
work, what was measured along the way and what went wrong is in
[METHOD.md](METHOD.md).

## In this folder

| File | |
|---|---|
| `index.html` | The page: open it, drop a recording and a log, or try the demo |
| `METHOD.md` | How the numbers are made, the measurements behind the rules, and the command-line recipe |
| `match.py`, `optical.py` | Search a reference for a trace; read mains flicker from rolling-shutter video |
| `fixtures.py`, `video_fixture.py` | Make test recordings, with a known start, from a downloaded log |
| `test/` | `node test/static.mjs` and `node test/engine.mjs`: PASS or FAIL. `python3 -B -m unittest discover -s research/enf` from the repository root runs the Python tests |

The demo's log is the grid frequency Fraunhofer ISE measured in Freiburg on
9 November 2026 from 19:00 to 20:00 UTC, from Energy-Charts.info, under
CC BY 4.0.
