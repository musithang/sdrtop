# Keys: Lab Panels

← [Keyboard shortcuts](../keys.md)

---

## Lab panel focus modes

| Key | Panel | Where it lives | What it adds |
|-----|-------|----------------|--------------|
| `b` | Measurement banner | every lab preset | `↑↓` reference level · `[ ]` trace averaging · `C` capture or clear the reference trace · `R` clear the reference level |
| `i` | **I**Q Diagnostics | `Receiver 1` | `D` DC-block · `C` auto-cal · `F` freeze the constellation · `M` pin the carrier/image markers |
| `d` | RF **D**iagnostics | `Receiver 2` | `A` auto-gain · `K` measure the noise step · `⎵` or `F` freeze the histogram and level diagram |
| `t` | **T**iming Diagnostics | `Receiver 3` | `R` reset the session jitter peak · `C` clear the jitter and throughput history |
| `v` | Hardware **V**itals | `Receiver 3` | `R` reset the session drop counter · `C` clear the trend sparklines |
| `x` | Signal Characterization | `Receiver 4` | `C` log a snapshot of the modulation, SNR, occupied bandwidth and ACPR |
| `m` | FM **M**PX · Demod | `Receiver 4` | `Space` demod on/off · `←/→` move the channel ±25 kHz · `P` snap to the strongest carrier · `0` re-centre · `T` force WFM / NFM / AM or auto · `C` log a snapshot |
| `n` | Signal Metrics | `Sweep 1` | `C` log a snapshot |
| `g` | Sweep | `Sweep 1` | `←/→` cursor · `S` / `E` set start / end frequency · `M` peak or mean curve · `+/-` dwell time · `C` log a snapshot · `Enter` tune to the cursor frequency |

The two panels worth a longer word are the ones that change something rather than
just reporting it.

### The measurement banner (`b`)

The strip across the top of every lab preset is not decoration, it's a control
panel, and it brings the three habits of a bench spectrum analyser:

| Key | Control | Range |
|-----|---------|-------|
| `↑` / `↓` | **Reference level**: a horizontal line across the spectrum at the level you pick | 0 to −120 dBFS, 1 dB per press, starts at −10 |
| `R` | Clear the reference level | |
| `[` / `]` | **Trace averaging**: smooths the spectrum across successive FFT frames | 1 (no smoothing) to 16, default 5 |
| `C` | **Reference trace**: capture the current spectrum as a ghost behind the live one, or clear it | |

What each one is *for*, and why averaging finds signals a single frame buries, is
in [The Lab presets](../lab.md#the-measurement-banner).

One wrinkle if you build [your own layout](../presets.md): the
reference line and the ghost trace are drawn only in **instrument mode**, which
sdrtop turns on for presets whose name begins with `lab_`. The banner and its keys
work anywhere you place it, and averaging affects the spectrum everywhere, but if
you want the two overlays to appear, give your preset a name beginning with
`lab_`.

### IQ Diagnostics (`i`): it corrects, not just measures

`D` and `C` don't change the display, they change the samples.

- **`D`, DC-block** subtracts the live DC estimate from the stream. The permanent
  spike at your centre frequency is the front end's own DC offset, not a signal;
  this takes it out. Turn it on and watch the spike drop.
- **`C`, auto-cal** measures the amplitude and phase imbalance between I and Q in
  the current sample window, then applies the inverse correction to the stream
  from there on. Mirror images fade, IRR improves. It's a one-shot snapshot that
  stays fixed until you press `C` again, which clears it and shows you the
  uncorrected radio. Since it estimates from whatever is in the window at that
  moment, capture it with a decent signal present rather than on an empty band.
- **`F`** freezes the constellation cloud so you can study a shape while RX keeps
  running.
- **`M`** pins the carrier and image markers instead of letting them auto-track,
  which is useful when you want them to stay on the signal you chose rather than
  on whatever is loudest right now.

What each reading means is in [The Lab presets](../lab.md).

### Auto-gain (`A` in RF Diagnostics)

One press jumps LNA and VGA to the staging target. Once you're already at the
optimum, pressing `A` again latches a **continuous auto-track** that re-nudges the
gain as the level drifts. It drives the same global gain controls you use by hand
(`↑↓`, `[ ]`, `a`, `r`), so touching any of them drops the latch immediately. It
never fights a manual tweak.

### The noise step (`K` in RF Diagnostics)

`K` runs a short measurement instead of reporting one. sdrtop walks the front
gain stage across its settings, waits at each for the display to settle, and
records what the noise floor did. Six settings takes about five seconds on a
HackRF.

What comes back is the **knee**: the lowest gain from which the noise floor
follows the gain, which is the lowest gain at which your radio's front end, and
not its converter, decides how faint a signal you can hear. Below the knee you
are throwing sensitivity away. Above it you are only spending headroom.

It needs RX running, and it takes the chain over while it runs: the auto-track
latch drops, because auto-gain exists to undo exactly what the sweep is doing.
Press `K` again to stop early. However you leave it, by finishing, by stopping,
by stopping RX or by quitting the app, the stage goes back where it was. Stopping
early reports nothing at all: an interrupted measurement has no answer.

See [the RF bench](../lab/gain-noise.md#the-noise-step-k) for what the reading says and,
just as importantly, what it does not.

---

← [Keyboard shortcuts](../keys.md)
