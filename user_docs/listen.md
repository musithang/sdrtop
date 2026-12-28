# Listen

← [Back](README.md)

sdrtop was not going to have sound. It was an instrument, and instruments
don't play music. Then I wanted to hear the thing I was measuring, just once,
and now there are six screens for it.

| You want to hear... | Go to | In the menu, under Radio |
|---|---|---|
| any frequency, an FM station, marine, CB, 2 m FM | this page | Any frequency, FM broadcast, Marine, Ham bands, Walkie-talkies |
| walkie-talkies, all sixteen channels at once | [PMR446](listen/pmr446.md) | Walkie-talkies |
| broadcasters from the other side of the world | [Shortwave](listen/shortwave.md) | Shortwave |
| the weather, read out by the United States | [NOAA Weather Radio](listen/noaa.md) | Weather radio |
| a tower and its aeroplanes | [Airband](listen/airband.md) | Aviation |
| radio amateurs, on sideband | [Ham bands](listen/ham.md) | Ham bands |

What is done to the sound on its way to you (sideband, the notch, the clicks,
the hiss, Morse) has [a page of its own](listen/sound.md).

---

## The keys

The Listen screen (Radio, then Listen) is a receiver. With nothing in focus,
`←` `→` step the listening frequency by the step, and `f` types a frequency
to listen to rather than one to tune the radio to. The radio itself only
moves when the channel would leave what it is taking in, and the log says
where it went.

`n` focuses the big readout:

| Key | What it does |
|-----|-------------|
| `←` `→` | Choose the digit the arrows move (it lights up) |
| `↑` `↓` | Move that digit, and only that one |
| `m` | Next mode: AM, NFM, WFM, LSB, USB, CW |
| `b` | Next bandwidth for the mode |
| `t` | Next step for the mode (100 Hz, 10 Hz or 1 kHz on a sideband, 10 Hz first on CW) |
| `<` `>` | Squelch down or up a dB, in dB over the channel's own noise |
| `x` | Squelch on or off |
| `+` `-` | Volume |
| `0` | Mute, or not |

The radio's own gain has the readout's rightmost column, a slider per stage
by the name its driver gives it (LNA, VGA, MIXER and so on), and the
front-end amplifier; the sound has the column beside it. Where the screen
is too narrow for three columns, the gain shrinks to one RF line under the
sound. `↑` `↓` set it here as anywhere, `,` `.` pick one stage
for the arrows (it gets a ▸), and `a` turns the amplifier on or off. In
LISTEN's focus the arrows belong to the digits, so set the gain with nothing
in focus.

## The waterfall and the mouse

The waterfall here colours from the band's own noise up to its strongest
station, and its scale says so: with one band to look at, a fixed
-120 to 0 dB scale spent most of the palette on levels nothing reached,
and a station a few dB over the noise was the same blue as the noise.
So the waterfall's own `↑` `↓` have nothing to set here, and say so.

The mouse works here as on the Tuning desk: click the spectrum, the waterfall
or the dial to listen there (snapped to the step), turn the wheel over any of
them to step, turn it over a digit of the readout to move just that digit,
click a mode to switch to it. `Ctrl+O` lets the mouse go.

## The bands

The bands under Radio (FM broadcast, Marine, Ham bands, Walkie-talkies)
open the same screen on a band, except PMR446 and the airband, which have
screens of their own (above). There the arrows and the wheel
go channel by channel instead of by a step, a click lands on the nearest
channel, and the readout and the dial name the channel the way the band's
rulebook does: Marine ch 16, 2 m V40, or 118.035 for the 8.33 kHz airband
channel that is really on 118.0333 MHz. Aviation has the most confusing
channel names of any of these bands, and they were not my idea.

2 m FM and 70 cm FM go by where you are, from the position in your settings.
In Europe and Africa, or with no position set, you get the V and U channels
and start on 145.500 or 433.500 MHz. In the Americas it is 146.520 or
446.000, and the band goes in plain steps, because the plan there gives the
channels no names. In Asia and Oceania the plan names neither a channel nor
an FM calling frequency, so the steps start where Europe does. If your
repeater sounds clipped, `b` makes the filter 25 kHz wide.

LISTEN's
frame names the band (`LISTEN · PMR446`), the dial's says how many channels
it has and where they run, and the spectrum draws a dotted rule where the
band starts and ends, so it is obvious when a signal is just outside it.
`f` still types any frequency, on the band or off it, and the frame then
says `off the band`.

---

← [Back](README.md)
