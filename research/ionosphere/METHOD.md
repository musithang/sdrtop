# The method

How the ionosphere page gets its lines, why a pair of carriers is worth
more than one, how the sun's moments are worked out, and what the page does
not show. If you only want to run it, the [README](README.md) is enough.

## One line per window

monasd's doppler lab mixes each carrier down to zero, filters it down to a
band just wider than the ±25 Hz it watches, and takes a spectrum of ten
seconds of it at a time, a new one every five seconds. Ten seconds gives
bins 0.1 Hz wide, fine enough to see the ionosphere move and short enough
that the layer barely moves inside one window. In each window it finds the
strongest line and searches the spectrum around it for the peak, well
between bins. The sigma the page prints is the Cramér-Rao bound for a tone
at the signal-to-noise ratio that window measured, a few thousandths of a
hertz when the carrier is strong; monasd's tests hold it honest on a steady
tone through the whole chain. A peak under a threshold set so that noise
alone makes a false line about once in a thousand windows (11.6 dB over the
noise at these settings) is no line, and a peak with a second one too close
to tell apart is refused as a blend. Either way monasd says why, and the
page draws a tick at the foot of the strip instead of a point.

The strongest line is the carrier only when nothing louder is in the span.
On a shared frequency, or with a broadcaster's splatter nearby, it may be
something else, and the page cannot tell.

Everything comes from monasd's `/v1/doppler` route (in
[the API reference](../../user_docs/monas/api/decoders.md#doppler)), asked every two seconds
for the windows newer than the last one the page has. Windows monasd had
already let go before the page asked are drawn as a grey band marked
"missed", never as quiet sky.

## Why the sky moves a carrier

A signal that bounces off the ionosphere travels a path whose length, in
wavelengths, is set by how high the reflecting layer is and how dense it is
on the way. When that path shortens, more wavelengths arrive per second
than left, and the carrier comes in high; when it lengthens, low. The shift
is

  Δf = −(f / c) · dP/dt

where P is the path's length in phase. At 10 MHz one hertz of shift is the
path shortening by 30 metres every second. A carrier that sits 0.2 Hz high
for a minute has had its path shortened by 360 metres in that minute.

The layer moves all day, with the wind and with waves that roll through it,
and the lines wander by a few hundredths of a hertz. It moves most when the
light changes. At dawn the sun's ultraviolet starts making ions faster than
they recombine, the reflecting layer comes down, the path shortens, and the
carrier swings high, sometimes by a good part of a hertz. At dusk it goes
the other way, more slowly. Amateurs have recorded this on WWV for years;
[HamSCI](https://hamsci.org/)'s network of receivers does it across the
United States.

## Your radio's oscillator, and the pair

monasd measures every frequency against your radio's own oscillator, which
is off by some fraction and drifts with its temperature. An error of ε (say
0.1 ppm, ordinary for a TCXO as it warms) moves every frequency it measures
by ε times that frequency: 1 Hz on 10 MHz, the same size as what the sky
does. On one carrier you cannot tell the two apart. That is why the
evening recording's 10 MHz line climbs a hertz in eleven minutes: the
radio had just been switched on.

Two carriers in one capture share the same oscillator, so the same ε moves
them both. RWM's 9996 kHz and 10 MHz are 4 kHz apart, and in their
difference the error shrinks to ε times 4 kHz: 0.4 mHz for that 0.1 ppm,
far under the sigma. The bottom strip, the differential, is that
difference, drawn only for windows where both carriers had a line. What is
left in it is the sky: the path from one transmitter against the path from
the other. It does not say which of the two paths moved, only that they did
not move together.

The buttons tune pairs that fit in the Airspy HF+'s 768 kS/s capture, clear
of its edges and of the spike at its centre: RWM with the 5, 10 and 15 MHz
carriers, and on 15 MHz CHU's 14670 kHz as well. CHU on 7850 and 3330 kHz and
WWV on 20 MHz have no partner within reach and are shown alone, with their
radio's drift in them.

## Who transmits where

| Station | Where | Frequencies |
|---|---|---|
| RWM | Taldom, near Moscow | 4996, 9996, 14996 kHz |
| WWV | Fort Collins, Colorado | 2.5, 5, 10, 15, 20, 25 MHz |
| WWVH | Kekaha, Kauai, Hawaii | 2.5, 5, 10, 15 MHz |
| BPM | Pucheng, Shaanxi, China | 2.5, 5, 10, 15 MHz |
| CHU | Ottawa | 3330, 7850, 14670 kHz |

The coordinates in the page are the sites to about a kilometre, which is far
finer than anything drawn from them. On 2.5, 5, 10 and 15 MHz three stations
share the frequency. What you hear on 10 MHz in Europe may be any of them,
or more than one, at different times of day, so the page draws all three
paths faintly and gives no distance or sun times for them.

## The sun's moments

The sun's position comes from the low-precision formulas of the
Astronomical Almanac, good to about a hundredth of a degree for decades
either side of 2000. The tests check it against the June solstice and the
March equinox, and against the sunrise NOAA's solar calculator gives for
Budapest on 2026-11-28, 06:06:40 UTC, to within a minute.

For a carrier with one transmitter and a known receiver, the page takes the
midpoint of the great circle between them: where a single hop would reflect.
Two moments are marked there.

- **Sunrise, 300 km up.** Sunlight reaches a point 300 km above the ground
  while the sun is still 17.25° below that ground's horizon, the angle whose
  cosine is 6371 / (6371 + 300). Around then the F layer above the midpoint
  starts to be lit. That is a geometric moment: the light reaching a height
  is not the same as the layer having changed, and the change takes a while
  to show.
- **Sunrise, ground.** The sun's upper edge on the refracted horizon, 0.833°
  below it, as a sunrise table means it.

The strip's background lightens with the first. The big SUNRISE on the
globe appears when the data's clock passes either one, and says it is
computed. Whether the line moves around those moments is the only part
that is measured.

For paths over about 3500 km a signal takes more than one hop, and the
midpoint is just the middle of the path. The page still marks it, and the
kilometres beside the carrier's name say how long the path is, so you can
judge.

## The globe

The land is Natural Earth's 1:110m map (public domain), sampled on 32,000
points spread evenly over the sphere: `land.py` turns the map into one bit
per point, which the page carries in a few kilobytes. Each dot is lit by the
sun's elevation over it at the data's time. The solid line is where the sun
is on the horizon; the dashed one, where its light just reaches 300 km.

The paths are great circles drawn as hops of up to 3500 km, 300 km up, with
the height drawn three times over so it can be seen at all. The dots that
travel along them are there to show which way the signal comes, not how
fast. Neither is a ray trace: the real paths bend, split and change their
hops through the day.

## What the page does not show

- How high the layer is. The shift says how fast a path changes, not where
  it is.
- Which path moved in the differential, or which station you hear on a
  shared frequency.
- Anything absolute on one carrier. A carrier alone carries your radio's
  drift, and the page says so under every strip.
- That the sun caused a particular movement. It shows them side by side;
  over enough dawns the pattern is hard to miss, but one dawn is one dawn.
