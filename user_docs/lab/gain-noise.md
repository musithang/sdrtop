# RF Front-End Bench · *Gain & noise (`Receiver 2`)*

← [The Lab presets](../lab.md)

---

Three panels that read the whole receive chain as one story. The thesis they
teach: **level climbs stage by stage; the gap between signal and noise is the SNR
set at the antenna; gain only positions that gap in the ADC window.** It never
improves it. Each panel restates one face of that.

> **A note on the levels.** No radio here is power-calibrated, so the lineup's
> levels are **dBFS at the converter**, walked back from the *measured* ADC level
> through the *known* stage gains. That is why the antenna reads something like
> `-75 dBFS` rather than a dBm figure it has no right to: exactly right for
> staging decisions, and not a wattmeter reading. Likewise the linearity figures
> below are datasheet-anchored estimates, not lab measurements. Both are labelled
> as such in the panel.

## RF Diagnostics *(focus `d`)*

- **Gain lineup**: the signal level after each stage (ANT, LNA, MIX, VGA, ADC),
  with each stage's gain in the middle column. You can watch the signal climb by
  each stage's gain and land at the measured ADC level. On a radio sdrtop has no
  noise model for, the stages are the ones the driver names, with the gains they
  are actually set to.
- **Gain staging**: one gradient bar per gain stage the device has, each `n / max`
  against that stage's own ceiling, each with a `┊` tick marking the *optimal*
  target. The `opt` line reads whether you're at the optimum, or names the value
  it wants for every stage.
- **Noise figure**: each stage's own NF as a bar, and the Friis **system total**
  beneath. The system total can sit *below* the worst single stage, because the
  LNA's gain suppresses the noise of everything after it. That's the whole point
  of leading with a low-noise amplifier.
- **Sensitivity**: **MDS** (Minimum Detectable Signal,
  `−174 dBm/Hz + 10·log₁₀(BW) + NF`) plus a noise-floor trend sparkline with its
  ±dB/60s spread. Narrowing the BB filter or lowering the NF improves (lowers) the
  MDS.
- **Noise step**: what the `K` measurement found, when you've run one. Described
  [below](#the-noise-step-k).
- **Verdict**: a plain-language read of the staging (`WELL-STAGED`, `HOT`,
  `CLIPPING`, `HELD`, `UNDER-UTILISED` and so on) with the action chips beside it.

**Two of those blocks need numbers no driver reports**, and only those two. Noise
figure and MDS are computed from each stage's own noise figure, which sdrtop
knows for the HackRF and for nothing else. On any other radio those two blocks are
replaced by one line saying which fact is missing and why, and the rest of the
bench, which is measured rather than modelled, stays exactly as it is. The bench
used to go blank instead: three lines on a twenty row panel.

**Some radios' gain knobs are not in the front end at all.** On the
[Airspy HF+](../airspy-hf.md) the `ATT` and `LNA` keys set digital gain after the
converter, behind the radio's own RF, IF and digital AGCs, which are always at
work (every measurement sdrtop made fits that). There the chain reads `ANT▸AGC▸ADC▸ATT▸LNA▸word`,
the lineup starts at the converter and ends at the word the samples are, the ADC
bench is called Word Loading because that is what it reads, and the verdict speaks
of where the level sits (`WELL PLACED`, `LOW IN THE WORD`, `HOT`, `HELD`), never of
signal-to-noise, which the radio settles before these knobs touch anything. The
noise step is refused there: digital gain moves the floor exactly as far as the
signal, and a measurement that can only ever say "6 dB" is not one.

## Gain-Staging Level Diagram

The lineup drawn as a picture. The chain itself is the x-axis, `ANT ─┤LNA├─┤MIX├─┤VGA├─▶ ADC`,
with each stage's gain written under it, and the signal is a **staircase** on
it: the level holds between two stages and steps up (or down, for the HackRF's
mixer) at each one. Every step is a stage's gain, every tread is the level at
that point, written just above it. The y-axis is dBFS, the converter's own
scale, with the signal walked back from the peak the converter measured. Nothing
here is calibrated to the antenna, so the antenna's figure is a level relative
to full scale, not a power in dBm.

At the right edge sits the **converter's window**, the one place where every
line is measured:

- where this radio clips (red): 0 dBFS at the ADC on a HackRF, about −3 dBFS at
  the tuner's output on an [Airspy R2](../airspy-r2.md), which flattens
  the signal before the converter's own rails;
- the signal (`●`), and the **headroom** between it and the clip;
- the **floor** the FFT measured, with the bandwidth it was measured in in the
  legend, and how far the signal sits **over the floor**. A signal under it
  says it is under it, in amber, rather than showing a negative distance.

Solid lines are measured, a dashed one is modelled. On the HackRF, whose stages
come with noise figures, the noise is walked back from the measured floor
through them (`┄`): watch the gap between it and the signal shrink at the first
stage and then stay put, because gain moves the SNR up the chain but never
improves it. **On a radio whose stages don't come with noise figures** (an
Airspy R2, anything through SoapySDR) that walk would have to be made up, so it
isn't drawn, and the panel says so on its last line.

A stage whose gain isn't a decibel figure right now, outside the band it was
measured in or while the AGC is driving it, reads as its step or `AGC` under the
axis, and the staircase starts after it rather than guessing what came before.
[Freeze the bench](#auto-gain-and-freeze) and the whole picture is held, every
stage and the floor included.

## ADC Loading

How much of the converter the signal actually uses:

- **The bit ladder**: one column for every 6 dB below full scale, which is one
  bit of the converter, the least significant at the left and full scale at the
  right. Each is as tall as its share of the samples, with the percentage on top.
  A HackRF on broadcast FM at a modest gain can turn out to be using three of its
  eight bits, which is the kind of thing a ladder says at a glance and a bell
  never did.
- **The axis** is dBFS, the same scale as every other level on the bench. The
  green stretch is where the staging verdict wants the peak, `▲` is the peak and
  `△` the rms. On a radio that clips before its converter (an
  [Airspy R2](../airspy-r2.md), at about −3 dBFS in its tuner) a red line
  runs through the ladder where it clips, so a band past it is plainly past it.
- **The verdict** and how far the peak sits from where the radio clips, then the
  **loading**: `peak` in dBFS and in the converter's counts, `rms` and the
  **crest** factor, both per axis because the converter digitises I and Q
  separately (a constant envelope reads 3 dB), how many **bits** the peak reaches,
  and the **clips** counted at the converter's rails. A clip in a tuner touches no
  rail, so on the R2 a line under it says the counter cannot see it.
- **Linearity** *(modeled)*: P1dB headroom, IIP3 / IMD3, and SFDR against the
  honest 8-bit ceiling (`6.02·8 + 1.76 ≈ 50 dB`). These need a two-tone source to
  measure for real; here they're gain-adjusted datasheet estimates for guidance,
  shown only on the HackRF they describe.

## Auto-gain and freeze

Focus RF Diagnostics with `d`, then:

- **`A`, auto-gain.** When the chain is off-optimal, one press jumps LNA and VGA
  to the staging target (signal about 8 dB under the clip ceiling, so around
  −8 dBFS on most radios, no clip), filling LNA first to
  protect the noise figure. Once you're already at the optimum, pressing `A` again
  **latches a continuous auto-track** that re-nudges the gain when the level
  drifts. Press once more to unlatch. Touching the gain manually drops the latch
  immediately, so it never fights you.
- **`⎵` or `F`, freeze.** Holds the histogram and level diagram on a snapshot so
  you can study them while RX keeps running. Both panels show `[FRZ]` in their
  title. Press again to go live.

## The noise step (`K`)

Everything else on this bench reports. This one **measures**.

Press `K` with RX running and sdrtop walks the front gain stage across its
settings, waits at each for the display to settle, averages the noise floor
there, and moves on. Six settings takes about five seconds on a HackRF. While it
runs the block shows which stage it is on and how far along it is.

What comes back looks like this:

```
├╴ NOISE STEP ╶────────────────── measured at 92.800 MHz
 knee  LNA 24 dB and up                       0.80 dB/dB
 floor ▁▁▂▃▅█                             -88 → -66 dBFS

 Under 24 dB the converter sets the floor, not the RF.
 Not a noise figure: that needs a known source.
```

**The knee is the number to read.** Below it, adding gain barely moves the noise
floor, because what you are looking at is the converter's own noise and you are
simply not driving it hard enough. Above it, every dB of gain lifts the floor by
about a dB, because now you are amplifying real noise from the front end and the
antenna along with everything else. The knee is the boundary: the lowest gain at
which your radio, and not its ADC, decides how faint a signal you can hear.

Under the knee you are throwing sensitivity away. Over it you are only spending
headroom. That is the whole of it.

The figure beside the knee is the slope measured **above** it. It should be near
1.0. If it is well under, the front end has not fully taken over even at the top
of the stage's range.

**The frequency in the heading is part of the reading.** The knee moves with the
band, because a quiet band has less noise coming in and needs more gain before
the front end clears the converter. On one HackRF it sat at LNA 24 dB on a busy
FM channel and at 32 dB on a quiet stretch of UHF, on the same afternoon and the
same antenna. So the block always names where the measurement was taken, and a
reading left on screen after you retune is telling you about somewhere else.

**What it is not.** It is not a noise figure. A noise figure says how much noise
your receiver adds in absolute terms, and getting one means putting a *known*
source at the input, which sdrtop has no way to do and no way to ask you for. The
knee tells you where the converter stops limiting you. It says nothing about how
good the front end is once it takes over. The two sit next to each other on the
panel on a HackRF precisely so you can read the modelled figure and the measured
knee as the different things they are.

Stopping early with `K` reports nothing at all. Two points do define a line, and
printing that line as the result of a measurement you interrupted would be the
instrument answering a question it was not allowed to finish asking.

However you leave the sweep, by finishing, by stopping it, by stopping RX or by
quitting sdrtop, the stage goes back where it was. Quitting mid-sweep also saves
the gain you chose rather than the step it happened to be parked on.

---

← [The Lab presets](../lab.md)
