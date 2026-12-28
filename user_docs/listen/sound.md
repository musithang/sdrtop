# What Happens to the Sound

← [Listen](../listen.md)

---

## A weak FM station

A weak FM broadcast comes out closer to mono than it was sent. Stereo picks
up about 20 dB more hiss than mono does, so sdrtop measures that hiss and
narrows the stereo until it is out of the way. From about 30 dB over the
noise you get the full width; under that you get the music and lose some of
the distance between the violins, which on a station that weak I could never
hear for the hiss anyway. Strong echoes narrow it too, even on a strong
station.

## Sideband

LSB and USB listen to a sideband with its carrier left out, which is how
radio amateurs talk on short wave: LSB under 10 MHz, USB above. The
frequency is the one the carrier would have had, and the passband starts
300 Hz from it, on the sideband's side, so the glass on the spectrum sits
beside the frequency rather than on it. Its edges are steep: the other
sideband, even 50 Hz past the carrier, comes out some 70 dB down. It used
to come through at about 7 dB down, which I had been hearing for weeks as
a slightly muddy voice and blaming on the band. `b` widens it away from
the carrier, 1.8 to 3.6 kHz. The step is 100 Hz, because a voice 100 Hz off
sounds like a cartoon and 1 kHz off sounds like nobody at all. The gain
follows the voice and holds for a second through each pause, and however
long the pause runs it never brings the noise above -26 dBFS, 20 dB under
a voice's peaks: it knows where the noise is from the spectrum beside the
channel. A weak voice comes out quieter than a strong one because of
that, which beats the hiss rising to meet it every time somebody draws
breath. It also hears 5 ms ahead, so a word after silence starts at its
level instead of arriving as a bang, and LISTEN says how much it is
adding.

## A steady whistle

A steady whistle in the passband (someone tuning up, a carrier, a Morse
signal beside the voice) is taken out by a notch once it has held still
for about a second and a quarter. A voice's pitch never holds still that
long, so the voice stays. While it is notching, the ham screen says so
under the volume (`notch 1537 Hz`), because what you hear is then not
everything on the air.

## Clicks

Clicks from a power line, a switching supply or the neighbour's car are
cut out of the radio's whole stream before the channel filter gets to
smear them into the voice: a sample 20 dB over the stream's average
goes, with a few microseconds either side. Plain noise never gets that
high and neither does a voice, so the blanker is simply on. Anything
louder for longer than 100 µs is a signal, not a click, and is left
alone. When it cuts, the ham screen says how much (`blanker 0.4 %`).
FM doesn't get one; its limiter flattens clicks already. If your noise is
not clicks but a plasma TV, I am sorry, this is not that kind of filter.

## Hiss

The hiss is a different matter. AM, sync AM, LSB and USB run a noise
reduction ahead of the detector (`n` switches it on the shortwave,
airband and ham screens; on the plain Listen screen it is simply on): it learns the band's noise from the
quietest moments of each frequency over the last second and a half, and
brings it down 12 dB while leaving whatever stands over it alone. A weak
voice 10 dB over the noise ends up standing about 9 dB further out of it,
losing under 2 dB of its own faintest harmonics on the way. A strong
station is not touched at all, and a carrier is not mistaken for noise
just because it holds still. Nor is a broadcaster's music, which never
pauses long enough to show the noise under it: the channel's meter reads
the real noise beside the channel, and nothing louder than that is taken
for it. It never takes more than those 12 dB, so the
band sounds quieter rather than gone, and you don't get the underwater
birdsong that the greedier kind of noise reduction is famous for. The
title says `[NR]` while it is working, because what you hear is then no
longer exactly what came down the coax.

## Morse

CW is Morse. The frequency is the carrier's own, and you hear it as a
700 Hz tone, keyed as the carrier is keyed, through a filter 500 Hz wide
(`b` goes from 200 Hz to 1 kHz). The step starts at 10 Hz, because in a
filter that narrow, 100 Hz is the difference between a signal and the one
next to it. Reading the Morse is still your job; sdrtop only makes the
beeps.

---

← [Listen](../listen.md)
