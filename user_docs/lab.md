# The Lab Presets

← [Back](README.md)

sdrtop's **lab presets** are the bench-engineer views. Instead of just a live
spectrum, they surface the measurements sdrtop can derive about your receiver's
*signal quality* and *hardware health*. They're built for setting up a clean
capture and for watching for trouble during a long run.

Four benches under **Lab › Receiver**, plus the band sweep under **Lab ›
Sweep**. The key is the number to press while you are in that group:

| Key | View | The question it answers |
|-----|--------|--------------------------|
| `Receiver 1` | **[IQ balance](lab/iq.md)** | Is the quadrature clean, and can I make it cleaner? |
| `Receiver 2` | **[Gain & noise](lab/gain-noise.md)** | Is the front end staged properly for what I'm chasing? |
| `Receiver 3` | **[USB & timing](lab/timing.md)** | Is my computer keeping up with the radio? |
| `Receiver 4` | **[Signal quality](lab/signal.md)** | What is that signal, and what's inside it? |
| `Sweep 1` | **[Band sweep](lab/sweep.md)** | What's out there across a band too wide to see at once? |

One mode has a Lab of its own: **Lab › FT8** measures what the FT8 decoder
hears, and lives with the rest of FT8 in [its page](radio-ft8.md#the-ft8-lab).

[What you see on screen](screens.md) says which panel is which and where it sits.
These pages are about what the readings *mean* and what to do about them. Each
bench has its own; this one has what they all share.

Every panel turns its border and title **[STALE]** when RX is not streaming, so
you always know whether you're looking at live data or a frozen snapshot. Panels
with extra controls announce it with a highlighted letter in the title; the full
list is in [Keyboard Shortcuts](keys/lab.md#lab-panel-focus-modes).

---

## The measurement banner

The thin strip across the top of every lab preset is a control panel, not a
label. Focus it with `b`. It brings three habits from a bench spectrum analyser,
and they're the difference between reading numbers and actually measuring
something.

### Reference level (`↑` / `↓`, `R` to clear)

Draws a horizontal line across the spectrum at a level you choose, so "above the
line" and "below the line" become something you see rather than something you work
out. It starts at −10 dBFS, moves 1 dB per press, and runs from 0 down to −120.

Use it as a threshold you've decided on: set it at the level a signal has to reach
to be worth chasing, then anything poking above the line is a candidate.

### Trace averaging (`[` / `]`)

Smooths the spectrum across successive FFT frames, from 1 (no smoothing) up to 16.
The default is 5.

This works because noise and signal behave differently under averaging. Noise is
random, so successive frames disagree about it and averaging pulls it down toward
its mean. A real carrier is in the same bin at the same level every frame, so it
stays exactly where it is. Turn averaging up and the floor gets visibly flatter
while the signal doesn't move, which is how you find something a single frame
buries.

The cost is reaction time. At 16 the display is smooth and calm and about a
second behind reality, which is wrong for watching a burst and right for measuring
a steady carrier. Drop it back to 1 when you need to see something happen.

### Reference trace (`C` to capture, `C` again to clear)

Captures the current spectrum and keeps it on screen as a ghost behind the live
trace. This is the before/after tool: capture, change one thing (an antenna, a
filter, a length of coax, a gain setting), and read the difference directly off
the screen instead of trying to remember what the floor looked like a minute ago.

Averaging first, then capture, gives the cleanest comparison. Two averaged traces
differ by what you changed; two single frames differ by that plus a lot of noise.

### The marker bar

The strip along the bottom is the read-out half of the same idea. It shows your
placed markers with frequency and level, and the **Δ** between two of them in both
axes at once, which is the fastest way to answer "how far apart, and how much
weaker?" without arithmetic.

Each bench adds its own field. Signal quality carries occupied bandwidth and a quality
verdict, Gain & noise reads the ADC window (clip ceiling, peak, headroom, the noise floor
the FFT measured with the bandwidth it was measured in, SNR), and IQ balance shows how
far the image sits under the carrier, where the image scope can say (a dash where
it cannot). The clip ceiling is 0 dBFS on most radios; one whose tuner clips
before its converter shows that lower figure and names the part, and headroom
counts from there. A radio whose own AGC holds the level below full scale (the
[Airspy HF+](airspy-hf.md)'s digital AGC does) shows `HOLD` instead of `CLIP`, as a span
(`-14 to -12`) where the radio holds at different levels depending on what came
before, with headroom counted to the lower one, and a peak that reaches it reads
`HELD`: nothing was lost, the radio quietly turned its own gain
down, and from there on the level is no longer the antenna's. Polite, but not
a measurement.

> **If you build your own preset**, note that the reference line and the ghost
> trace are drawn only in **instrument mode**, which sdrtop turns on for presets
> whose name begins with `lab_`. The banner keys work anywhere, and averaging
> affects the spectrum everywhere, but the two overlays need the name.

---

## Using the lab presets in practice

A typical setup flow, switching presets as you go:

1. Tune to your target and start RX (`Space`).
2. In **IQ balance (`Receiver 1`)**, watch the **constellation**: adjust LNA and VGA until the
   cloud is a bright, well-filled ring with no red ring in sight (full scale, or
   the radio's clip, only appears when the signal gets near it). Glance at **IQ Diagnostics**:
   a centred needle on each null-meter, an image predicted 30 dB or more down,
   and the DC well under the signal mean clean quadrature. If the DC is in your
   way, press `D`; if the images are, park on a strong carrier and press `C`.
3. In **Gain & noise (`Receiver 2`)**, focus **RF Diagnostics** (`d`) and press `A` to auto-stage
   the gain, then read **NF** and **MDS** to confirm the receiver is sensitive
   enough for what you're chasing. Watch the **ADC Loading** ladder put the peak
   on the green stretch, short of where the radio clips.
4. In **USB & timing (`Receiver 3`)**, confirm the timing verdict is Good or Excellent, and
   that the ring-buffer fill isn't trending upward, before committing to a long
   run.
5. On the bench you're actually working at, set the banner up: averaging up if the
   thing you're chasing is near the floor, and a reference trace captured before
   you change anything.
6. During a long capture, keep **Hardware Vitals** in view. CPU, buffer fill and
   drops together tell you whether the run is sustainable, and buffer fill tells
   you first.

---

← [Back to all screens](screens.md)
