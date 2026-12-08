<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../user_docs/pics/monas/monas-mark-on-dark-512.png">
    <img src="../../user_docs/pics/monas/monas-mark-on-light-512.png" alt="Monas" width="72">
  </picture>
</p>

<h1 align="center">The hum as a clock</h1>

<p align="center">
  <b>When was this recorded? The mains hum knows, to about a second.</b><br>
  <sub>Anything recorded near a socket carries the grid's frequency, and the grid never sits still.</sub>
</p>

## What you are looking at

The grid in continental Europe runs at 50 Hz. Except it doesn't, quite.
Every second somebody switches a kettle on and a power station somewhere
leans into it a moment later, so the frequency wanders by a few hundredths
of a hertz all day long. It wanders the same way in Lisbon as it does in
Warsaw, and Fraunhofer ISE in Freiburg writes it down once a second.

A microphone in the same room as anything plugged in hears that wander as a
hum at 50 Hz, 100 Hz, 150 Hz and so on up. Take a few minutes of that hum,
slide it along the grid's log until the two wiggle together, and you know
when the recording was made. Forensic labs have done this for years to
check whether a recording is what it claims to be. I wanted to see how far
a phone, a browser and an evening get you.

The page does the whole thing in front of you. You see the spectrum with
the places the grid can be, a strip for every harmonic on every channel
with a dot wherever it found a line, the trace those dots make together,
how well it fits at every second of the day, and the fit itself. At the end
it gives a time, or tells you which of its rules the recording failed and
gives none. Your files never leave the browser.

## Start it

You need Python 3 and a copy of this repository:

```sh
cd research/enf
python3 -I server.py
```

and then <http://127.0.0.1:7380/>, which it also prints. The server is
there so you don't have to download the grid's log by hand: when the page
wants a day, the server asks Energy-Charts for that day and that's all it
sends them. Double-clicking `index.html` works too, you just have to bring
the log yourself.

## Try the demo

Press **Try the demo**, or open <http://127.0.0.1:7380/?demo>. It invents
five minutes of a room humming at 100 and 200 Hz next to a motor that runs a
bit slow, hides it somewhere in a real hour of the Freiburg log, and goes
looking. It lands 0.07 s from where it was hidden. Admittedly that is easy
when the room never existed.

## The film

Once a recording has an answer, the page plays it back as a film of
about fifty seconds: what the file claims, the hum in the spectrum, the line
followed four seconds at a time, the trace, the search sliding it along the
whole day, the fit, and the verdict with the file's own times set beside it.
Every number in it is the page's own, it just takes them one at a time.
Space pauses, the arrows skip scenes, F goes full screen, Esc goes back to
the page, and **Record 1080p** saves the film itself as a video, so nobody
has to watch my mouse pointer. Add `?still` to the address if you'd rather
it waited for **Play it as a film**.

## Your own recording

1. **Record five to ten minutes** next to something that hums: a phone
   charger, an old transformer, a fluorescent tube, a cheap LED lamp. A
   phone video is fine, the page only listens to it. Leave the fridge out
   of it. Mine turned out to be a very good motor and a very bad clock: a
   motor turns a few percent slower than the mains, so its hum lands just
   outside where the grid can be, and the page rightly ignores it.
2. **Drop it on the page.** If the file name or the video's container has a
   date in it, the page fetches that day of the log by itself. If not, pick
   the day (in UTC) and press **Fetch from Energy-Charts**. The Freiburg log
   is good for the whole of continental Europe. Britain, Ireland, the
   Nordics and the Baltics each have a grid of their own, so they need a log
   of their own, dropped on the page as JSON or as a CSV of
   `unix_s,frequency_hz`.
3. **Read the verdict.** The page puts the file's own idea of the time next
   to the grid's, and **near the file's own time** limits the search to two
   minutes either side of it. If you opened the page without the server,
   this gets you a day of the log:

   ```sh
   curl -fsSL 'https://api.energy-charts.info/frequency?region=DE-Freiburg&start=2026-11-29T00%3A00Z&end=2026-11-30T00%3A00Z' \
     -o grid.json
   ```

Short clips need patience, or rather, longer clips. Two minutes of grid
looks a lot like plenty of other two minutes in a day, so under 170 seconds
of trace the page shows you its best guess and keeps the verdict to itself.
My own two-minute video of an LED lamp is the cautionary tale: the right
start came first or second out of the whole day, depending on nothing more
than where the four-second windows happened to fall. That phone also names
its videos three or four seconds before the first frame it actually keeps,
so don't trust the file name either.

## What it can't tell you

The time it gives is when the sound starts, on the clock of the log. Whether
the camera started at the same moment, and exactly which instant
Fraunhofer ISE means by each second, are questions for another day, and the
± on the page doesn't cover them. It only knows how noisy your trace was.

It only listens. A camera with a rolling shutter sees a mains-driven light
flicker as stripes across the frame, and `optical.py` can read those on the
command line, as long as the scene holds still and the light really
flickers with the mains. The LED in my video flickers to its own clock, so
it was no help at all.

And it can't tell grids apart beyond 50 versus 60 Hz. Give it a recording
from London and a log from Freiburg and it will happily look for a match
that can't be there, because both hum at 50 Hz and only one of them is
yours.

## On the command line

Under the page are three tools. `enf_trace`, in the Monas crate, turns a WAV
into a trace, `match.py` looks for that trace in a log, and `optical.py`
gets one from video instead. The page's search is a straight port of
`match.py`, and a test keeps the two giving the same answers. How it all
works, what I measured along the way and what broke is in
[METHOD.md](METHOD.md).

## In this folder

| File | |
|---|---|
| `index.html`, `server.py` | The page, and the little server that serves it and fetches the log |
| `METHOD.md` | How the numbers are made, what the rules are based on, and the command-line recipe |
| `match.py`, `optical.py` | Find a trace in a log; get a trace from a flickering light on video |
| `fixtures.py`, `video_fixture.py` | Make test recordings with a known start from a downloaded log |
| `test/` | `node test/static.mjs`, `node test/engine.mjs` and `node test/server.mjs`: PASS or FAIL. `python3 -B -m unittest discover -s research/enf` from the repository root runs the Python tests |

The demo's hour of grid is what Fraunhofer ISE measured in Freiburg on
9 November 2026 from 19:00 to 20:00 UTC, from Energy-Charts.info, under
CC BY 4.0.
