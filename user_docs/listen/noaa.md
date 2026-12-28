# NOAA Weather Radio: Seven Channels at Once

← [Listen](../listen.md)

---

NOAA Weather Radio (Radio, then Weather radio) is the National Weather
Service reading the forecast out loud, all day, all over the United States,
on seven channels between 162.400 and 162.550 MHz. I live in Hungary, where
the nearest one is an ocean away, so this screen is built from its published
channels and tested on signals I made up. Then Jason, who lives where it can
be heard, turned it on and it landed on his local station by itself. The
alerts are still waiting for their first real one.

| Key | What it does |
|-----|-------------|
| `1` to `7` | That channel, numbered up from 162.400 MHz |
| `←` `→` | The next channel down or up |
| `Shift+S` | The strongest channel right now |
| `Shift+W` | How far back the waterfall goes: 30 seconds, 10 minutes or an hour |
| `z` | How far the map reaches: fitted to the likely transmitters, then 50, 100, 200 or 400 km to the edge |
| `p` | Play the message after the warning on show, or after the last alert; again, or `Esc`, and you are back to live |
| `Backspace` | Put the warning on the top panel aside, or show it again |
| `<` `>` | The squelch, a decibel at a time |
| `x` | The squelch on or off |
| `+` `-` | Volume |
| `0` | Mute, or not |
| `o` | Tune back, when the radio has been moved off the seven channels |

These stations never stop talking, so there is nobody to follow. The screen
measures all seven at once instead and opens on the strongest, as soon as one
stands 10 dB over the noise. Pick a channel yourself and it stays picked. A
click on a card or on its waterfall does the same as the digit.

The big number on a card is the level over the noise in dB, averaged over
five seconds. Beside it is how that moved in ten minutes, so it takes ten
minutes to appear. Colours mean the same level everywhere: a yellow
number is as strong as a yellow waterfall. On a tall enough terminal each card
also draws its last hour, which is handy for finding out what turning the
aerial actually did. The hour starts over when you leave the screen.

The name on a card is not something the radio heard. It is the nearest
transmitter on NOAA's own list for that channel within 400 km, which is why
it says `likely`, and it needs your position under Options › Station. On a
strange evening a farther one can win, and the card will not know.

From 180 columns there is a map beside the channels: you in the middle, north
up, and the seven likely transmitters where NOAA's list puts them. The dashed
line is which way to aim for the one you hear. The glow round each is the
level measured on its channel and nothing more; it is not a coverage map,
however much it looks like one. The small dots are the other transmitters on
the list. A click on a name listens there. Your coordinates are nowhere on
the screen, but the names of the towns are: a screenshot tells people who can
read a map roughly where you live.

Alerts begin with a burst of data, the noise that makes people jump, saying
what it is, which counties it is for and how long it holds. All seven channels
are listened to for it, whichever one you hear, and the message read out after
it is kept, in memory only, until you quit. ALERTS lists them, newest first,
and a click plays one. Under 180 columns the last one is a line under the
waterfall instead. The same alert off two transmitters is one row with two
channel numbers.

A warning still in force takes the top panel: the big number is how long the
message holds, not how long the storm does. Nothing changes what you are
listening to; `p` plays the message, and `Backspace` gives you the frequency
back until a newer warning comes. Watches, statements and the weekly test stay
in the list. A burst I could not read is listed as that, with its message,
since your ears may do better than my decoder.

I have tried this on alerts I made up and on NOAA's own sample, and never on
the air. This is a radio on a desk, not a warning device. For the warnings
that matter, keep a certified weather receiver too.

---

← [Listen](../listen.md)
