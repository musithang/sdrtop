# IQ Bench · *IQ balance (`Receiver 1`)*

← [The Lab presets](../lab.md)

---

Everything here is about **quadrature**: whether the I and Q channels your radio
produces are really equal in amplitude and really 90° apart. When they're not,
every signal grows a mirror image on the opposite side of centre, and a spectrum
with fake signals in it is worse than a noisy one.

Three panels ask the same question three ways, and then the focus mode lets you
do something about the answer.

## IQ Diagnostics *(focus `i`)*

Three blocks and a verdict, top to bottom.

**DC at the LO.** A DC offset is a tone at 0 Hz, right in the middle of your
spectrum, and what decides whether it matters is how loud it is *against the
signal*. The same offset is a small spike under a strong station and the loudest
thing in the capture under a weak one: a HackRF on FM at a modest gain can carry
its DC 12 dB over everything it receives. So the block gives the DC's level in
dBFS, how far over or under the signal's rms that is, a scale showing it
(green well under, amber closing in, red within 10 dB or over), and the I and Q
split as a percentage of full scale.

**Quadrature.** Two analog **null-meters**, where the centre tick is perfect and
the needle deflects by how far off you are:

- **gain**: whether I and Q carry the same power.
- **phase**: whether I and Q are exactly 90° apart.

Either one puts a mirror image of every signal on the opposite side of the LO, and
right under them is how far down that image should be, the **IRR** those two
predict, as a red-to-green bar with its 60-second trend. 30 dB or more is good;
below 20 dB the images become a problem. It is a prediction from the imbalance
figures; the [Image-Rejection Scope](#image-rejection-scope) is where an image is
measured.

**The verdict** says the one thing that matters most, in plain words, and the chips
under it show which corrections are on, with how long ago the auto-cal was taken.
The DC counts as high when it is over 2 % of full scale *or* within 10 dB of the
signal.

## IQ Constellation

Where the diagnostics give you numbers, the constellation gives you *shape*, and
shape is often faster to read.

- A **circle** centred on the origin means healthy quadrature.
- An **ellipse** means amplitude imbalance (I and Q at different levels).
- A **tilt** means phase imbalance (I and Q not 90° apart).
- The cloud's **offset** from centre is the DC offset, marked with a crosshair.
- A cloud pushed **flat against the edge** is clipping.

The picture is **square**, so a circle is drawn as a circle and an ellipse means
the hardware, not the terminal's cells. It is **zoomed to the cloud**: the outer
ring sits about 5 dB above the signal's rms, on a 3 dB step, and the rings inside
it are 6 dB apart, each labelled in dBFS. Full scale is drawn in red when it is in
view, and so is the clip of a radio that clips before its converter (an
[Airspy R2](../airspy-r2.md) at about −3 dBFS, dashed). The zoom follows a
growing signal at once but waits a second before zooming in on a fading one, so
the picture does not flicker between two scales, and it holds still while the
cloud is frozen with `F`. A weak signal on an 8-bit radio, zoomed this far, shows
the converter's grid of counts: that is the quantisation, not a fault.

The cloud is coloured by **point density**, a phosphor-scope look where sparse
edges are cool blue and the dense core glows orange. A measured **imbalance
ellipse** is fitted over it: its axis ratio is the amplitude imbalance and its tilt
the phase imbalance, the same two faults the diagnostics quantify, drawn straight
onto the cloud. The numbers for those, and for the DC offset, are one panel to the
left and nowhere else.

Beside the square is the one thing only this panel measures, the **envelope**:
how far from the centre the points sit. A radial profile from the centre out to the
outer ring, the envelope's rms in dBFS, and its **spread**: 0 % is a perfect ring
(a constant envelope, like FM), about 52 % is Gaussian noise, and a clipped signal
piles up at the outer edge.

## Image-Rejection Scope

The empirical check on everything above. The other two panels *calculate* image
rejection from the measured imbalance figures. This one goes and looks at a real
image.

It finds the strongest carrier in the frame (`▼`) and the bin that mirrors it
about the centre, the LO (`▽`), and draws the gap between them where it is: the
carrier's level is carried across to the mirror's column as a dashed tick, and the
drop from there down to the mirror is the image rejection, written beside it. The
chart's scale follows the capture, from just under the noise floor to just over
the strongest bin. Under it, the carrier and the mirror with their frequencies and
levels, and one verdict:

- **IMAGE 32 dB DOWN**: the mirror stands clear of the floor, so the image is
  measured. The measured counterpart of the computed IRR next door.
- **IMAGE ≥ 17 dB DOWN**: the mirror is the noise floor, so the real image is
  somewhere under it and the figure is a lower bound. A weak carrier can only ever
  give you this; a stronger one, or more gain, turns it into a measurement.
- **MIRROR 5 dB DOWN**: within 6 dB of the carrier, which no working front end
  lets an image do. It is far more likely a signal of its own sitting there, so
  there is no image figure.
- **NO IMAGE TO MEASURE**: the carrier is part of a signal that runs across the LO,
  say a station you tuned to, so the "mirror" is the signal's own other half. Tune
  so the signal sits off to one side, a megahertz or two, and its image appears on
  the other.

When this and the computed IRR disagree, trust this one for "what will actually
appear in my spectrum" and the computed IRR for "how imbalanced is the hardware".
They're answering slightly different questions. The DC offset is IQ Diagnostics'
to report; here it is simply the LO's column.

Two more things stop it lying to you. It ignores a small guard band around centre,
so the DC spike can never be mistaken for a carrier. And on the automatic path it
requires the strongest bin to stand at least 10 dB clear of the noise floor;
below that there is no carrier, only noise, and reporting the loudest noise bin as
a carrier would produce an alarming suppression figure about nothing. Place a
marker or pin one with `M` and that gate is bypassed, because an operator
deliberately probing a weak signal outranks the heuristic.

## Correcting, not just measuring

This is the part that's easy to miss: two of the focus keys change the *samples*,
not the display.

- **`D`, DC-block.** Subtracts the live DC estimate from the stream. That
  permanent spike at your centre frequency is the front end's own DC offset, not a
  signal. Turn this on and watch it drop. Worth having on whenever the DC spike is
  interfering with a measurement near centre, which includes the demodulator on
  the signal bench.
- **`C`, auto-cal.** Measures the amplitude and phase imbalance in the current
  sample window and applies the inverse correction from there on. Mirror images
  fade and IRR improves. It's a one-shot snapshot that stays fixed until you press
  `C` again to clear it.

  Because it estimates from whatever is in the window at that moment, capture it
  with a decent signal present rather than on an empty band. The natural workflow
  is: tune to a strong clean carrier, look at the image scope, press `C`, watch
  the image drop, then go back to what you were doing with the correction still
  applied.
- **`F`** freezes the constellation cloud so you can study a shape while RX keeps
  running.
- **`M`** pins the carrier and image markers instead of letting them auto-track,
  so they stay on the signal you chose rather than on whatever is loudest right
  now.

Both corrections are display-session state, not hardware settings, and neither is
saved. A fresh launch is an uncorrected radio, which is the honest default.

---

## IQ Amplitude Distribution · *optional panel (`iq_histogram`)*

> Not in any built-in preset any more; the image scope took its slot in IQ balance.
> Add `iq_histogram` to a [custom layout](../presets.md) if you
> want the exact Low/Mid/Clip percentages.

A histogram of incoming sample amplitudes across 32 bins, log-scaled vertically so
both rare strong peaks and the bulk of weak samples are visible at once. The
colour zones are dim (low amplitude, ADC under-utilised), green (healthy) and red
(approaching clipping), and below the chart a numeric breakdown gives the exact
percentages so you can set gain precisely.

**PAPR**, the Peak-to-Average Power Ratio (crest factor) in dB, is estimated from
the distribution. It's a quick fingerprint of *what kind* of signal you're looking
at:

| PAPR | Likely signal |
|------|---------------|
| under 3 dB | CW / FM (constant envelope) |
| 3–8 dB | AM / mixed |
| 8–15 dB | wideband / spread-spectrum |
| over 15 dB | bursty / impulsive |

---

← [The Lab presets](../lab.md)
