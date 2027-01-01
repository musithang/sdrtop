# Castaway · Radio › Satellites › Iridium

← [User guide](README.md)

Put a radio on a desert island, or on my windowsill. It has no GPS, no
internet, no list of satellites, and nobody has told it where it is. How much
can it find out by listening?

Quite a lot, it turns out. Iridium's 66 satellites call to everybody, all the
time, and each call says which satellite it is and where. A satellite flying
towards you sounds a little high and one flying away a little low, exactly as
an ambulance does. From how that pitch bends, this screen works out **where
the radio is**, **how far off its crystal is**, **which way the window looks**
and **how much of the sky is in the way**.

> **Only just tried off the air.** On 1 January 2027 my Airspy R2 read its first ring
> calls, indoors, with an ordinary antenna not made for this band. It has not yet heard
> enough there to find a place. The places below were measured on [somebody else's
> recording](#how-it-was-checked) and on made-up signals.

![Castaway after two hours](pics/castaway/dome.png)

*The dome after two hours. The calls are real, received in Doha, Qatar; the
radio named in the header is only the test's. Data: G. Oligeri and S.
Sciancalepore, [Physical layer data acquisition of IRIDIUM satellites
broadcast messages](https://doi.org/10.17632/xcxspv8c2r.2), CC BY 4.0.*

## Before you listen

**The aerial matters more than the radio.** The calls are at 1626 MHz, so you
want an antenna made for that, an Iridium or a wide L-band patch, where it sees some
sky. Out of a window will do, and is in fact the point. Many GPS antennas
have a filter that removes exactly this. An ordinary antenna in my room does read calls, but only from the best
passes. If nothing comes, after ten silent minutes the screen says so.

**The radio** has to give IQ samples, reach 1626.27 MHz and run at 1 MS/s or
more. One that cannot is refused on the menu, with the reason. Some RTL-SDR
sticks give up a little below this frequency when they get warm.

**What is read and what is not.** Only the ring call's own announcement:
satellite, beam, place. A ring call goes on with the numbers of the phones being
called, and that part is not even demodulated, let alone shown. Nobody's messages
are decoded either. Check your own country's rules on receiving
all the same.

## Getting there

Open the menu, choose **Radio**, then **Satellites › Iridium**. Arriving tunes
the radio so that the ring channel is in the upper half of what it hears; start RX with `Space`, and go and
make a coffee. It takes three passes of satellites, about a quarter of an hour,
before there is a place.

Going to another screen does not lose the night: what was heard is kept, up to
the last 48 hours, and goes on when you come back. Quitting does lose it.

## The first minutes

There is no sky yet, because where to look depends on where you are, and that
is the question. So the calls are drawn as they come: how far each is off the
channel, against time. Each satellite makes a falling curve. The steeper it
falls, the nearer it passes.

WHERE meanwhile says which beam of which satellite was heard, and so which few hundred
kilometres of the Earth you are in. For a castaway that is already something.

## The sky

Then the dome. The middle is straight up, the rim is the horizon, north is up
and **east is on the right**, as on a map. Every pass is a thread:

- **bright** where it was heard in the last two hours, quieter before that;
- **grey** where the satellite was there and nothing came;
- **dark** where nobody has flown yet, which says nothing about that part of the sky.

The house in the way is never drawn. You see it as the bite it takes out of
the threads. `◆` is a satellite heard just now, `◇` one that is up and silent.
`↑` `↓` choose one, and the way it will go is dashed until it sets.

`v` unrolls the same sky into a panorama, the horizon along the foot and your
window's way in the middle. It has more room low down, where the houses are.

![The panorama after twelve hours](pics/castaway/panorama.png)

*The same recording after twelve hours, as the panorama.*

## The questions

**WHERE.** The place, and how far off it may be. It never says less than 2 km,
because that is as far as I could show it to be right. The ring beside it is
that distance, and the dots are the places it said before, so you can see
whether it has made up its mind.

**CRYSTAL.** How far off your radio's frequency is, in ppm, and how it moved by
the hour. The motion of a satellite and a wrong crystal shift a call alike,
which is why this comes together with the place and never before it.

**WINDOW.** Which way the antenna sees, with no compass. It waits until
satellites have passed on every side, since a side nobody flew past is not a
side that is shut. On an open roof it says `all round`.

**IN THE WAY.** How much was heard in each of eight directions, and how high a
satellite must be before at least half of it comes in. What stands there is
not known: a house, a hill and your own wall are the same silence.

**OVERHEAD NOW.** The satellites that are up, and the next to rise, from orbits worked
out of their own calls. One it has not heard yet it cannot foretell, and it
says so until it knows all 66.

**WHEN.** The time, as the satellites tell it, and how far off your computer's clock is by
it. The ring calls themselves carry no time, but each says on which other channel its beam does,
so the radio listens there as well, on the side. Three of those broadcasts must agree before I
believe any of them. Then it looks again for one minute in ten, and in between
your computer's crystal carries the time on, which the ± admits.

It is never said to be better than a tenth of a second, because I do not know how
long your radio and its cable sit on the samples. It never sets your computer's clock; it only
has opinions about it.

Which channels are in reach depends on the sample rate. In the Doha recording, 22 % of the
calls named one that fits at 2.4 MS/s and 81 % at 10; well under 2 MS/s hardly any does. More would fit if
the ring channel sat at the very edge, but there my Airspy R2 loses 6 dB at 2.5 MS/s, and the
ring calls come first. If your computer
has its hands full, the time is dropped first and the ring calls go on.

This is **the least tried part of the screen**. My decoder has read two real broadcasts
that somebody else received, from their bits. It has never pulled one out of real noise, and
neither of those two happened to tell the time.

The count they send is not a date either: it runs from a day Iridium picks, and every few
years they pick another. When that happens this panel says it does not know, until I
teach it the new one.

On a smaller terminal some of these give way. The place and the window are told
at every size.

## One satellite

`Enter` on a chosen satellite opens a screen about that one, and `Enter` again
goes back to the sky. With none chosen it takes the highest one that is heard. It stays with it after it has
set, until you pick another with `↑` `↓`.

![One satellite followed](pics/castaway/satellite.png)

*SV 23 over Doha, from the same recording.*

**PASS** is the part I like most. Before the satellite rises, sdrtop works out from its
earlier passes how its pitch will fall, and then leaves that curve alone. The
calls then come and either lie on it or do not, and the screen says how many
seconds late they are. A curve fitted to the calls themselves would always fit, and
prove nothing. The lower strip is the same calls less the forecast, because on
the whole pass a second is too little to see.

A dimmer mark, `too weak to read`, is a call that was found and not read. A satellite calls
in a strict beat, and its pitch moves on a smooth curve, so one that falls on both is taken for
its. What it said stays unknown, but its pitch counts for the place, and it counts as heard in the sky. The same
beat catches a call read under the wrong number.

It takes one pass to learn a satellite, so the first one of each is
`not foretold`. On two days of the recording half of the forecasts were right to a
quarter of a second when made within the hour, and to 0.4 seconds when made 3 to 14 hours
before. The worst was off by 9 seconds, a satellite known from
two hours of calls and foretold for eight hours later.

**BEAMS.** A satellite calls down 48 beams, and each call names one and the
ground under it. Nobody gave sdrtop a drawing of them: it puts each beam where the calls say, as soon as
three have named it. After twenty minutes of the recording about twenty were there,
after two hours all 48. The lit one is the beam heard last. It is **not** the beam you are
under: strong ones come in from their sides, and the one heard was the nearest one only in
a quarter of the calls.

**IT SAYS** lists its calls with everything they tell everybody: the beam and the ground
under it, or the satellite's own place and height, how strong it came, when each beam is called again, and on which slot and
sub-band its broadcast channel is. One more bit there has no meaning I know of, so it is not
shown. The satellite's number is Iridium's own and not its name in the catalogues.

**ITS PASSES** says when it comes again, up to 14 hours ahead, and how much was heard of those before.

## Keeping a sky, and comparing

Move the antenna and you want to know whether it helped. `k` keeps the sky in
a small file. Then move the antenna, press `0` to begin again, wait, and press
`c`: IN THE WAY shows what changed in each direction, and WINDOW whether it
turned.

**Most small changes are chance**, because other satellites pass each night. I
compared the recording with itself, a window that never moved: two pieces of
three hours differed by up to 34 points in some direction, two of twelve by up
to 10. So only a larger change is lit, the panel says how much may be chance,
and under three hours it does not compare at all.

The file holds counts by direction and height, and no place. How thickly the
satellites cross does hint at your latitude, if someone cares enough to work it out.

## Your place stays yours

It is not written to the log, and not to the kept skies. It is only on the
screen, and in `GET /v1/castaway` and the routes under it if you run [monasd](monas/monasd.md)
([the API](api.md)). `u` makes it your station, for FT8 and ADS-B to measure from,
after asking.

## How it was checked

The recording holds two months of ring calls from Doha, received with an antenna
out of a window that faces 220°. Its publishers give the place and the window, so there is
something to be wrong against. I tuned the method on two of its days, froze it, and then ran it
on six days it had not seen:

| Listening | Off by, usually | Off by, worst |
|---|---|---|
| a whole day (6 of them) | 0.09 km | 0.13 km |
| 6 hours (24 pieces) | 0.42 km | 0.96 km |
| 1 hour (72) | 0.72 km | 1.30 km |
| 20 minutes (48; three gave no place) | 0.80 km | 2.61 km |

The window came out between 211° and 217° against the 220° given. The first try
was 3 to 4 km off for whole days, until the calls themselves showed that the
orbits are not circles.

**Off the air, in my room.** Five minutes of one satellite, with the wrong antenna: 34 calls
found, 17 read, one of those wrongly. The beat and the pitch gave all 17 unread ones to that
satellite, and found the wrong one out. On made-up listenings where two calls
of three could not be read, counting them took the error of the place from 0.80 to 0.45 km.

**What the recording does not show.** It is one window, in one city, in 2020, and
another receiver had already picked those calls out of the air. Mine has read
20 000 of them from their recorded symbols without a mistake, but finding them in
the noise it has only done on signals I made and in those five minutes. The error at another latitude,
or high in the mountains, is not known: the screen takes you to be at sea level.

## Keys

`↑` `↓` satellite, `Enter` follow it, `v` look, `k` keep, `c` compare, `u` use the place, `0`
forget. The whole list is in [the keyboard guide](keys/radio.md#castaway).
