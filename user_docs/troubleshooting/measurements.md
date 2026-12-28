# Troubleshooting: Measurements That Look Wrong

← [Troubleshooting](../troubleshooting.md)

---

## The demod says blocks were dropped

Believe it. The demodulator is fed through a small queue that discards blocks when
the machine can't keep up, and RDS and CTCSS both need an unbroken run of samples
to decode anything. Without that warning, a busy computer and a station with no
RDS look identical.

The fix is the same as for drops generally: lower the sample rate, or close
whatever else is using the CPU. The warning only appears while blocks are actually
being lost, so if it's gone, the problem is gone.

## RDS shows nothing

- **RDS needs a decent signal.** It rides about 20 dB below the programme audio,
  so a station that sounds perfect can still decode nothing.
- **Check the mode.** If the badge says `NFM` on a broadcast station, the
  classifier has been fooled by a wide span. Press `T` in demod focus to force
  WFM.
- **Check the channel.** If the panel warns "on DC spike", the demodulated channel
  is sitting on the radio's own LO leakage. Press `D` in IQ balance for the DC block,
  or walk the channel off centre with `←` / `→`.
- **Give it a moment.** `◌ DECODING` means bits are arriving and the name is a
  second or two away. `○ NO RDS` is the real "this station carries none".
- **Check `Groups`.** Two numbers means the total decoded here and the current
  unbroken run. A big total with a run of 1 means reception keeps breaking, which
  points at signal or CPU rather than at the station.

## Occupied bandwidth changed when I changed the sample rate

It does, and that's a known limitation rather than a glitch. A wider span means
coarser FFT bins and a different view of the carrier's skirts, so the same station
can measure 101.6 kHz at 2 Msps and 65.9 kHz at 5 Msps. Two readings are only
comparable at the same rate.

It also drags the modulation badge along, which is why a broadcast station on a
very wide span can classify as `NFM`. Force the demodulator with `T` rather than
trusting the badge. Full explanation in
[The Lab presets](../lab/signal.md#about-occupied-bandwidth).

## The noise floor jumped when I changed the sample rate

Look at the **density** figure in dBFS/Hz beside it instead. The per-bin noise
floor rises with the bin width, so it genuinely changes with sample rate and
describes the analyser as much as the radio. The density divides that out and
reports the same receiver as the same receiver.

## DC offset or DC spike is high

Every radio has some DC offset from component tolerances. What makes it a problem
is how loud it is against your signal, which IQ Diagnostics shows: well under the
signal it is a small spike at the centre, within 10 dB of it it is the loudest
thing you are receiving. Either way, press `D` in IQ balance focus and it's subtracted
from the stream. Some sample rates also show less of it
than others, so `s` and a bit of experimenting is worth a try.

## IRR is low

Below 20 dB means quadrature imbalance is significant and mirror images will be
visible. Two things to try:

- **Press `C` in IQ balance focus** with a strong clean carrier on screen. That
  captures a quadrature correction and applies it, which is exactly what this is
  for. Watch the image drop on the Image-Rejection Scope.
- **Try another sample rate.** Some are better than others on the same hardware.

Beyond that, IRR is largely a property of the hardware. If you're just watching a
strong signal it doesn't matter much; for clean spectrum work, aim for 30 dB or
better.

---

← [Troubleshooting](../troubleshooting.md)
