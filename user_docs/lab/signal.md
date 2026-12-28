# Signal Quality · `Receiver 4`

← [The Lab presets](../lab.md)

---

Two panels share this bench, one that looks at a signal from the outside and one
that opens it up: [Signal Characterization](#signal-characterization--signal-quality-receiver-4)
and [FM MPX · Demod](#fm-mpx--demod--signal-quality-receiver-4).

## Signal Characterization · *Signal quality (`Receiver 4`)*

Where the demod panel opposite opens the channel up and reads what is inside it,
this one answers the question you ask first: what *is* that, and how clean is it?
The channel figures come from the same FFT frames the spectrum beside it draws,
taken four times a second: often enough to follow the signal, slowly enough that a
number can actually be read before it changes. Press `x` to focus it, then `C` to
write the current readings to the log.

**The carrier figures wait for a carrier.** Occupied bandwidth, the adjacent
channels and the verdict describe a carrier, and in the gap between two bursts
there is none: measured there, the adjacent channels are noise against noise at
about 0 dB, and the occupied bandwidth is noise spread over the whole span. So
these come only from frames with a carrier in them and are held through a gap of
up to a second; after a second of nothing they are dashes and the verdict says
`NO SIGNAL`. While they are being held the verdict card says for how long
(`held 0.8 s`). The verdict is what most of the last second's frames say, so a
station right on the line gets one too. It also holds a second before it changes
its mind, and a carrier heard for less than that reads `◌ CARRIER HEARD` while it
is judged. The card keeps one height whatever it says, so nothing above it moves. A
walkie-talkie keying up does not get a new diagnosis every time it takes a breath.

**Radio headline.** Peak-to-noise in dB with a status lamp, and the classifier's
guess at the modulation (`WFM`, `NFM`, `AM`). Green at 20 dB or better, amber down
to 10, red below that. The guess is told apart by occupied bandwidth, which
scatters from one burst to the next. Wider than any one broadcast can be (334 kHz,
Carson's rule with the widest subcarrier), there is no guess at all and the verdict
says `MANY SIGNALS`: on a crowded HF band the measurement walks from one station to
the next, and a whole band is not a very wide FM transmitter, however much it would
like to be. A guess shows once it has held for a second,
a different one has to hold for two to replace it, and the badge stays two seconds
after the carrier goes.

**Signal metrics.**

- **Channel power**, the total power in the occupied channel. Unlike a single bin,
  this does not change when you change the sample rate. It is the same reading as
  the S-meter on the Command Rail, through the same meter movement and marked `~`
  the same way, so the two never disagree.
- **Peak**, the strongest real bin near centre and its frequency. "Real" because
  the front end's own LO leakage sits exactly at centre and is usually the tallest
  thing there; naming it would report the tuned frequency as a station every time
  the channel is quiet. The search also stays near centre, so this row cannot
  wander off and name somebody else's transmitter.
- **Noise floor**, in dBFS per bin, with the same figure as a **density** in
  dBFS/Hz next to it. The per-bin number is the one that matches where the noise
  sits on the trace, but it is not a property of your radio: it rises with the bin
  width, so it changes when you change the sample rate and says as much about the
  analyser as about the receiver. The density divides that out. Measured on one
  station at two rates, the floor read −81.1 dBFS at 2 Msps and −73.8 at 10 Msps,
  which looks alarming and is entirely the wider bin. As densities the same two
  readings are −112.8 and −112.5 dBFS/Hz: the same radio, correctly reported as
  the same radio.
- **Occupied BW**, the 99 % occupied bandwidth (ITU-R SM.328), measured over the
  carrier rather than the whole captured span. See the note below.
- **Peak hold**, the highest level seen since the trace was last reset.

**Adjacent channel (ACPR).** How far down the neighbouring channels sit relative
to this one, one bar per side, more fill meaning closer to the carrier and so
worse. The ratio is averaged over half a second, up and down alike: measured on
the noise in the neighbouring bands it scatters a few dB from frame to frame even
on a rock-steady carrier, and a bar that chased every scatter would mostly be
showing you the noise. Averaged in power, that still springs up in well under a
second and settles back gently. The digits beside it change four times a second.
When the carrier goes the bar holds for the same second the other carrier figures
do, then its digits turn to a dash and the bar sinks back to empty in the stale
colour over a few seconds: a needle returning to rest, not a reading. The row
names the spacing the bar was measured at, even in the gap after it. The
spacing follows the modulation (±200 kHz for broadcast FM, ±25 kHz for
NFM, ±9 kHz for AM) and the row labels name whichever offset was actually used, so
they cannot drift apart. The bar's floor is sdrtop's own display range, not a
regulatory mask: no limit is being asserted, the bar just shows the measurement.

**Spectral shape.** A 60-second trend of carrier-to-noise, and the crest factor
(peak-to-RMS) of the ADC stream, which is the same honest "constant-envelope
versus peaky" proxy the RF bench shows.

**Verdict.** A plain-language read of the four zones above: modulation, SNR, ACPR
and occupied bandwidth. Rule-based and nothing more. `ADJACENT SPLATTER` needs
something next door that stands 10 dB over the noise. Beside a weak station there
is usually only noise, the ACPR then says how weak the station is, and the verdict
says `No more than noise beside it`. There is no model here and no demodulation; it
is a sentence describing numbers that are already on the panel.

### About occupied bandwidth

**A broadcast station reads narrower than its allocation, and that is correct.**
Broadcast FM is allocated 200 kHz and designed around 180, but a real programme
measures less: my strongest local station wandered between 38 and 116 kHz of 99 %
occupied bandwidth within a minute, without anybody touching anything. The reason is
that the time-averaged spectrum of an FM signal is strongly peaked at the carrier:
the deviation only reaches its extremes on loud passages, so most of the energy
spends most of the time near the middle. The allocation is what the signal may
occupy at its widest; this is what it occupies now. Carson's rule gives the first
number, a spectrum analyser gives the second, and they are not supposed to match.

**It varies with sample rate.** The same station measured 101.6 kHz at 2 Msps and
65.9 kHz at 5 Msps, because a wider span means coarser bins and a different view of
the carrier's skirts. That is worth knowing before you compare two readings: they
are only comparable at the same rate.

**The badge goes by the middle width of the last second**, not by the latest one,
and calls it broadcast from 34 kHz up: narrow FM stays under that, and the pilot
of a stereo station, 19 kHz to each side, sits above it. A weak station close to the noise loses its
skirts and can still read as `NFM`. Then force the mode with `T`.

---

## FM MPX · Demod · *Signal quality (`Receiver 4`)*

This panel actually demodulates the channel and reads out what is inside it. It is
a **measurement instrument, not a receiver**: it plays nothing, and it exists
to tell you things about a transmission that a
spectrum plot cannot: how hard it is deviating, whether it is in stereo, which
subaudible tone opens the squelch, what the station calls itself.

Press `m` to focus it. It only runs while the panel is actually on screen, so it
costs nothing on any other layout. That means it also works in a
[custom preset](../presets.md) of your own, as long as you list
`fm_demod` in it.

**What it shows depends on the modulation.** Each mode is shown only what it
actually has, rather than a fixed grid where most rows read as permanently empty:

| Mode | Sections |
|------|----------|
| **WFM** (broadcast) | MPX baseband · Pilot/stereo · Deviation · RDS |
| **NFM** (voice) | Deviation · CTCSS |
| **AM** | Depth · Carrier |

There is no audio section. A section a mode does not have is
simply absent rather than sitting there empty.

**It holds still on a bursty signal.** A mode shows once it has held for a second,
has to hold for two to replace another and is kept two after the carrier, so one
odd frame from the classifier does not swap the broadcast sections for the NFM
ones. When the signal drops under the detection threshold,
the last readings stay where they are and the headline turns from `DEMOD LOCK`
to `◌ DEMOD HELD`, counting how long they have been held. A second and a
half without a new one and they go, and the headline says why. A figure that is
missing shows as a dim dash on its own row instead of taking the row with it, so
nothing below it moves. A panel that does a little dance every time a walkie-talkie
unkeys is exciting, just not in the way an instrument should be.

- **MPX baseband**: the demodulated composite from 0 to 60 kHz as a braille
  profile, with ticks at 19 k (pilot), 38 k (stereo difference) and 57 k (RDS).
  This is the audio-side spectrum, not the RF one. You are looking *inside* the FM
  channel. The picture is averaged over half a second so it moves smoothly
  instead of jumping with every update; the pilot figures below are measured from
  the spectrum as it is, not from the smoothed picture.
- **Pilot / stereo**: `● STEREO`, `◐ MARGINAL` or `○ MONO`, plus the pilot's own
  deviation and its **injection percentage**. Broadcast practice is 8 to 10 %, so
  a figure well outside that is a transmitter fault rather than a reception
  problem.
- **Deviation**: peak (quasi-peak, with decay) and RMS deviation measured *about
  the carrier*, plus a **Carrier** row giving how far the carrier sits from the
  centre of the demodulated channel. Measuring about the carrier is what makes a
  mistuned radio report its tuning error there instead of inflating the modulation
  figure. The bar is drawn against the mode's nominal limit, ±75 kHz for broadcast
  and ±5 kHz for NFM, and turns amber then red as you approach and exceed it.
- **CTCSS**: the subaudible tone that opens a repeater's squelch, identified from
  the standard 40-tone table, with its deviation and the **margin** it beat its
  nearest rival by. It needs half a second of unbroken audio, so it shows
  `◌ SEARCHING n%` while filling its window. That is not the same thing as
  `○ NO TONE`, and the panel says which one it means.
- **Depth** (AM): modulation depth with positive and negative peaks reported
  separately, because they fail differently. A negative peak approaching 100 %
  pinches the carrier off and splatters.
- **RDS**: see below.

### RDS

For broadcast FM the panel decodes the **RDS** data stream on the 57 kHz
subcarrier, and shows:

- the **Programme Service** name, the 8-character station name,
- **PI**, the station's unique hex identity code,
- **PTY**, the programme type (`Pop Music`, `News`, `Culture` and so on),
- **Traffic** flags beside the programme type, when TP or TA is set,
- **Groups**, which is two numbers: the total accepted on this channel, and after
  it the length of the current unbroken run. `Groups 1400  +1` means fourteen
  hundred groups have been decoded here, but the run in progress is one group long,
  so something keeps interrupting reception. When the two agree, only the total is
  shown.
- **RadioText**, the free 64-character field stations use for now-playing
  information, wrapped across two rows.

**Accented characters come through.** RDS is not ASCII: it uses its own character
set (IEC 62106 table G0), where the accented Latin letters live above the ASCII
range. A Hungarian title reads as a Hungarian title rather than one with holes
punched in it.

The headline distinguishes three states. `● NAME` is the answer. `◌ DECODING`
means bits are arriving and the name is a second or two away. `○ NO RDS` means
that as far as we can tell this station carries none.

A name does not outlive its station. RDS accumulates over seconds, which is
exactly what lets it sit on screen looking confident after reception has stopped,
so the panel ages it: a few seconds without a new group and the headline says how
old it is, and past thirty seconds nothing is shown at all. Retuning drops
everything at once, since none of it describes the new frequency.

Nothing is shown until it has been **confirmed twice**. RDS has only a block CRC
and no error correction beyond it, so a block can pass its check with an undetected
error. Requiring a second identical sighting costs under a second and removes
almost all of the wrong-glyph flicker a naive decoder shows on a weak signal. The
same rule guards the PI code, because a random 26-bit window matches a valid block
pattern often enough that a single hit is not evidence of anything.

RDS needs a decent signal. It rides about 20 dB below the main programme audio, so
a station you can hear perfectly may still decode nothing.

**If the demod says blocks were dropped, believe it.** RDS and CTCSS both need an
unbroken run of samples, and the demod is fed through a small queue that discards
blocks when the machine cannot keep up. A busy host and a station without RDS look
identical otherwise, so the panel counts them and says so, noting that RDS and
CTCSS need a clean run. The line appears only while blocks are actually being lost,
so an old glitch does not leave a warning pinned there. A lower sample rate, or
closing whatever else is competing for the CPU, is the fix.

### Tuning the demod channel

While focused (`m`):

- `Space` toggles the demod on and off.
- `←` / `→` move the demodulated channel ±25 kHz *within* the captured spectrum,
  without retuning the radio.
- `P` snaps the channel onto the strongest carrier in view. The DC spike at centre
  is excluded, or it would snap to the radio's own LO leakage every time.
- `0` re-centres the channel.
- `T` forces the demodulator: auto → WFM → NFM → AM → auto. The automatic
  classifier goes by the width of the carrier at centre and nothing else: fine for
  a broadcast station of decent strength, a guess for a weak one, and AM and narrow
  data look alike to it. A forced mode is
  marked `✱` so a reading is never mistaken for the classifier's own conclusion.
- `C` writes a snapshot of the current readings to the log.

If the panel warns **"on DC spike"**, the channel is sitting on the front end's own
DC offset and LO leakage, which swamps the phase detector and inflates every
deviation figure. Either enable the DC block (`D` in IQ balance) or walk the channel
off centre with `←` / `→`.

---

← [The Lab presets](../lab.md)
