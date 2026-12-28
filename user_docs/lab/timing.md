# Timing Bench · *USB & timing (`Receiver 3`)*

← [The Lab presets](../lab.md)

---

The question no other bench can answer: is your computer keeping up with the radio
in real time? Samples arrive in steady USB bursts, and your machine has to keep
taking them or the buffer backs up and samples drop.

**There are two ways a radio hands samples over, and this bench measures them
differently.** A HackRF or an RTL-SDR *pushes*: the driver calls you when a block
is ready, and the useful question is whether your code answered in time, so the
panel talks about callbacks and deadlines. A SoapySDR device *pulls*: your code
asks for a block and waits until there is one, and there is no deadline to miss,
because a slow reader just waits less. The useful question there is the opposite
one, how much of each cycle was spent **waiting** rather than working, and that is
what the panel measures instead. The words on screen change with the transport.

Getting this wrong is what made an entirely healthy SoapySDR link report a
permanent USB overload: it was being marked late against a deadline that does not
exist on a pull backend.

## Timing Diagnostics *(focus `t`)*

- **Arrival** (push): a block every so many milliseconds against the period
  your sample rate implies, the jitter around it and its 60-second trend.
- **Late by** (push): how late the worst callbacks came (p95, p99, peak), each a
  bar on one logarithmic scale from 1 % of the budget to ten times it, with the
  time and the multiple written beside it, and a count of the ones past it. The
  **budget** is the radio's slack, and the nameplate says which: a slice of one
  block where the driver holds its USB transfer until the callback returns (the
  HackRF, an RTL-SDR), and the depth of the driver's queue less one block where it
  queues blocks before calling back (an [Airspy R2](../airspy-r2.md):
  libairspy keeps eight, so a callback may come seven blocks late, about 46 ms at
  10 Msps, before anything is lost).
- **Read loop** (pull): the share of the read loop spent working rather than
  waiting. Low is healthy and means there is slack. Climbing toward 100 % means
  the reader has stopped having spare time, and the driver's buffer is about to
  start filling, which is the same warning a late callback gives on the other
  transport.
- **Sample clock**: the rate the radio actually delivers and how many ppm that is
  off the one you set, measured over a long baseline: the one clock figure on the
  bench, also the `CLOCK` in the bars above and below. A steady few ppm is a
  crystal being a crystal, a wandering figure is not. Then the throughput it
  produces, with its trend.
- **The verdict** names its own reason rather than just a grade, so
  `Sample clock is off the configured rate / 182 ppm out, nothing lost` is
  distinguishable at a glance from `Overrun, samples lost`. A clock that is a
  little off and a link that is dropping samples used to read the same.

`R` resets the session jitter peak, `C` clears the history.

## Interval Strip Chart

Every point is one real block, plotted by how far its arrival drifted from the
expected interval. Late deliveries climb, early ones dip, and anything past the
deadline band gets tagged. A host hiccup becomes something you watch happen rather
than something you infer from a counter afterwards. The panel is titled
**Callback Interval** or **Read Interval** to match the transport, and so is its
caption.

This is the panel to have open when you suspect the problem is your computer and
not your radio. A scheduler stall, a CPU frequency step, another process waking up
on a timer: they all have a shape here, and the shape repeats.

## Hardware Vitals *(focus `v`)*

The supporting cast, all on a 60-second rolling window:

- **Sample drops**: per second plus the session total. Non-zero means something
  upstream is not keeping up, and a line under it says who: the **driver**
  (samples its library or the radio's link lost before handing them over) or
  **sdrtop** (its own intake had no room for a block).
- **ADC saturation**: how often samples hit the ADC ceiling, with the session
  peak.
- **CPU load and RAM**: sdrtop's own use. CPU is a system-wide percentage, so
  100 % means every core is maxed and a healthy figure on a multi-core machine is
  well under it.
- **USB link**: bus throughput, link utilisation against the device's real
  ceiling, and USB errors (zero-length transfers, usually a cable or hub problem).
  Bus throughput is what crossed the link, which is not always what arrived: an
  Airspy R2 packing its samples to 12 bits carries 3 bytes for every 4 its library
  hands over. Through SoapySDR the wire is the driver's secret, so the line says
  **Delivered** instead and counts what reached sdrtop.
  The errors are coloured by recent rate rather than session total, so one old
  glitch doesn't pin the panel red forever.
- **Ring buffer**: peak fill and overrun margin. This is the leading indicator.
  Fill climbing toward the ceiling is the warning that drops are about to start,
  and it arrives before the drop counter does.

`R` resets the session drop counter, `C` clears the sparklines.

---

← [The Lab presets](../lab.md)
