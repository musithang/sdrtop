# Keyboard Shortcuts

← [Back](README.md)

These pages are the complete key reference. Every key sdrtop responds to is in
one of them, and nowhere else, so there is only ever one version to be wrong.
This one has the keys that work everywhere. They used to all be on this page,
which was complete, correct, and about as pleasant to search as a phone book.

| You are... | Go to |
|---|---|
| anywhere at all | [General](#general), further down this page |
| in the menu, in Options, or typing a number | [The menu](keys/menu.md) |
| setting the gain | [Gain](keys/gain.md) |
| on the spectrum, the waterfall or the Command Rail | [Spectrum and waterfall](keys/spectrum.md) |
| at a lab bench | [Lab panels](keys/lab.md) |
| under Bluetooth or Wi-Fi | [NET](keys/net.md) |
| on the pager, FT8 or the ADS-B sky | [Pager, FT8 and ADS-B](keys/radio.md) |
| listening to something | [Listen](#listen), further down this page |

---

**Capitals work everywhere.** Every key below is listed the way the footer shows
it, and `C` and `c` do the same thing. You never have to think about whether Shift
is down. The one place case still matters is when you are *typing* something, like
a marker name, where what you press is what you get.

---

## General

| Key | What it does |
|-----|-------------|
| `Space` | Start or stop receiving |
| `f` | Type a new center frequency (in MHz) |
| `s` | Type a new sample rate (HackRF 2–20 MHz · RTL-SDR 0.9–3.2 MHz); on a radio with a fixed list of rates (the Airspys) `←` `→` step through it |
| `r` | Reset all settings to defaults |
| `a` | Toggle the front end boost: RF amplifier (HackRF) / tuner AGC (RTL-SDR). Absent on a device that reports neither |
| `w` | Pause or resume the waterfall |
| `h` | Freeze the spectrum (hold the current frame behind the live one) |
| a letter | Focus the panel whose title highlights it. `e` `l` `c` `i` `d` `t` `v` `x` `m` `n` `g` `b`, under Bluetooth `k` `j` `z` `u` `e` `v` `b` `c`, and on FT8 `m` (the map), all listed [below](#focus-modes) |
| `y` | On a standard station (WWV at 2.5, 5, 10, 15 or 20 MHz): measure our own oscillator's error and take it out of every offset in the app. See [what an offset is worth](net-trust.md#what-an-offset-is-worth) |
| `1` to `9` | The nth view **of the group you are in** |
| `p` | Next view in the same group, wrapping at the end |
| `Esc` | Leave panel focus, or open the menu when nothing is focused |
| `Tab` | Show or hide the footer bar |
| `q` | Quit and save settings |
| `Ctrl+R` | Record the raw IQ stream to a SigMF file pair, or stop ([recording](recording.md)) |
| `Ctrl+O` | On a screen that takes the mouse, let it go so you can select text, and take it back ([the mouse](#the-mouse)) |

`q` **saves**. Quitting is how your frequency, gains, markers and sweep band
persist to the [config file](config.md); `Ctrl+C` exits without saving anything.
Closing the terminal counts as `Ctrl+C`: the radio is stopped, nothing is saved.

`p` stays inside the group. It used to walk every preset in the app in
alphabetical order, which meant leaving the benches for a compact view halfway
through and no way to predict what came next. Cycling through the Receiver
benches is a thing you might actually want to do.

`Esc` steps out one level at a time: out of a focused panel first, and only then
into the menu. So a focused panel is never one keystroke away from a full screen
you did not ask for.

If something goes wrong and the screen tells you nothing, look in
`~/.config/sdrtop/sdrtop.log`. sdrtop redirects its own error output there for the
whole session, because the alternate screen has no room for a stack trace. See
[Troubleshooting](troubleshooting.md).

---

## Focus modes

A **focus mode** hands one panel the keyboard. Most panels have measurements to
show and nothing to press, but the ones that do have their own controls announce
it with a **highlighted letter in the panel title**: the **I** in "**I**Q
Diagnostics", the **D** in "RF **D**iagnostics". Press that letter to enter.

While a panel is focused its border lights up, the footer lists exactly the keys
that panel adds, and `Esc` leaves.

Leaving puts the panel back the way it was before the first key: a cursor, a
selection, a history scrolled back or a time scrubbed away all go, so nothing
is left hanging on a panel you have stopped steering. What you *chose* stays: a
filter, a hold, a sort, a zoom. The one selection that survives is the
Census's, and only long enough to travel: switch to the Advertising view and the list
arrives filtered to the device you had picked. Switching to a layout that does
not show the focused panel leaves its focus the same way. Anything the focused panel does not claim falls
straight through to the general keys above, so you can still change gain, retune,
or switch presets without leaving focus first.

The focus key only works when the panel is actually on screen. If you press one
and nothing happens, the panel it belongs to isn't in the current preset.

---

## The mouse

The Tuning desk (`1` in its group) takes the mouse. Click the spectrum or the
waterfall and the radio tunes to the frequency under the pointer, snapped to
the step, so you land on 145.500 MHz and not on 145.49731. The wheel over
either one steps the tuning, exactly as `←` and `→` do in their focus modes.
Everything else on that screen ignores the mouse for now.

The [ADS-B sky](radio-adsb.md) takes it too: click an aircraft on the sky
or the map, or its lane under the sky, and it is the chosen one.

A screen with nothing to click leaves the mouse to your terminal, so selecting
text works the way it always did. On a screen that takes it, `Ctrl+O` lets it
go for the same reason, and `Ctrl+O` again takes it back. Most terminals also let you select
with `Shift` held down while an app has the mouse, if you'd rather not let go
at all.

## Listen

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

A weak FM broadcast comes out closer to mono than it was sent. Stereo picks
up about 20 dB more hiss than mono does, so sdrtop measures that hiss and
narrows the stereo until it is out of the way. From about 30 dB over the
noise you get the full width; under that you get the music and lose some of
the distance between the violins, which on a station that weak I could never
hear for the hiss anyway. Strong echoes narrow it too, even on a strong
station.

The waterfall here colours from the band's own noise up to its strongest
station, and its scale says so: with one band to look at, a fixed
-120 to 0 dB scale spent most of the palette on levels nothing reached,
and a station a few dB over the noise was the same blue as the noise.
So the waterfall's own `↑` `↓` have nothing to set here, and say so.

The mouse works here as on the Tuning desk: click the spectrum, the waterfall
or the dial to listen there (snapped to the step), turn the wheel over any of
them to step, turn it over a digit of the readout to move just that digit,
click a mode to switch to it. `Ctrl+O` lets the mouse go.

The bands under Radio (FM broadcast, Marine, Ham bands, Walkie-talkies)
open the same screen on a band, except PMR446 and the airband, which have
screens of their own (below). There the arrows and the wheel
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

A steady whistle in the passband (someone tuning up, a carrier, a Morse
signal beside the voice) is taken out by a notch once it has held still
for about a second and a quarter. A voice's pitch never holds still that
long, so the voice stays. While it is notching, the ham screen says so
under the volume (`notch 1537 Hz`), because what you hear is then not
everything on the air.

Clicks from a power line, a switching supply or the neighbour's car are
cut out of the radio's whole stream before the channel filter gets to
smear them into the voice: a sample 20 dB over the stream's average
goes, with a few microseconds either side. Plain noise never gets that
high and neither does a voice, so the blanker is simply on. Anything
louder for longer than 100 µs is a signal, not a click, and is left
alone. When it cuts, the ham screen says how much (`blanker 0.4 %`).
FM doesn't get one; its limiter flattens clicks already. If your noise is
not clicks but a plasma TV, I am sorry, this is not that kind of filter.

The hiss is a different matter. AM, sync AM, LSB and USB run a noise
reduction ahead of the detector (`n` switches it, here and on the
shortwave and airband screens): it learns the band's noise from the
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

CW is Morse. The frequency is the carrier's own, and you hear it as a
700 Hz tone, keyed as the carrier is keyed, through a filter 500 Hz wide
(`b` goes from 200 Hz to 1 kHz). The step starts at 10 Hz, because in a
filter that narrow, 100 Hz is the difference between a signal and the one
next to it. Reading the Morse is still your job; sdrtop only makes the
beeps.

### PMR446: all sixteen channels at once

PMR446 (Radio, then Walkie-talkies) is not the Listen screen on a band. It
watches all sixteen channels together and the sound follows whoever talks,
which is the only sane way to listen to a band where a conversation hops
channels because someone's kid pressed the wrong button. Its keys work
with nothing in focus:

| Key | What it does |
|-----|-------------|
| `Shift+F` | Follow: the sound goes to whoever opens a channel, and waits 5 s for the reply before it moves on |
| `l` | Lock: the sound stays on this channel, whoever talks elsewhere |
| `←` `→` | The next channel down or up, locked there |
| `x` | Skip the picked channel (the listened one if none is picked), or follow it again |
| `g` | Lock here, with the squelch opened only by the code this channel carries |
| `z` | ACTIVITY's span: 5, 15 or 60 minutes |
| `o` | When the band is out of the radio's window, tune the radio back over it |
| `+` `-` | Volume |
| `0` | Mute, or not |

Follow is `Shift+F` because a plain `f` still types a frequency, here as
everywhere. A skipped channel stays on the board, dim, and is never
followed; a locked listener never moves on its own. `v` focuses ACTIVITY,
where `↑` `↓` pick a channel and `Enter` listens there, locked. The "code"
is the CTCSS tone a handheld sends under the voice, numbered the way the
handhelds number it, with the tone in Hz beside it, since the manuals
cannot agree whether 88.5 Hz is code 8 or code 9 either. sdrtop uses the
common 38-tone table.

The mouse: click a row of ACTIVITY or a call in CALLS to listen there,
locked; right-click a row to skip it; click the FOLLOW or LOCK chip; click
the code to lock on it, as `g` does.

### Shortwave: the broadcasters

The shortwave screen (Radio, then Shortwave) runs on the arrows alone. I
first gave the bands Page Up and Page Down, then remembered that the laptop
I listen on has neither, so the arrows got the job:

| Key | What it does |
|-----|-------------|
| `←` `→` | The next station down or up the band, heard or on the schedule, at the same width and mode |
| `↑` `↓` | The next band up or down, of those your ITU region has, in frequency order |
| `Shift+W` | The width: 9, 6 or 4 kHz |
| `Shift+S` | AM, or sync AM, which locks to the carrier and says how far off it is |
| `+` `-` | Volume |
| `0` | Mute, or not |
| `n` | Noise reduction on or off; on to begin with, `[NR]` in the title while it works |

Since the arrows walk the bands here, `↑` `↓` don't set the gain until you
pick a stage with `,` or `.`; then they set that stage, as everywhere else,
and the footer says which way they go at the moment. `Shift+W` and `Shift+S`
are shifted because a plain `w` still pauses the waterfall and a plain `s`
still asks for a sample rate. A new band starts on its strongest carrier,
or on a broadcast aimed at where you are when nothing is heard yet, and the
band you were on is kept in the config for next time
(`[shortwave]`, see [config](config.md#the-whole-file)).

The mouse does the same without the keyboard: click a band's tile in BANDS
to go there, a row in STATIONS to listen on it, AM or SYNC in NOW, or one of
NOW's widths.

Sync AM also listens to both sidebands separately. They carry the same
programme in mirror image, so wherever one of them has more in it than the
other, that extra is a neighbour spilling over, and that side is left out
at that pitch. A station 5 kHz up, as loud as the one you want, goes from 6
dB under the programme to more than 30 under it; with nobody next door you
hear exactly what plain sync AM gave you, and in plain hiss very slightly
better. NOW says `lower side` or `upper side` when it is leaning on one. It
is the knob I used to turn by hand on a real receiver, except this one turns
for every pitch at once and does not get bored.

### NOAA Weather Radio: seven channels at once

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

### Airband: the tower and its neighbours

The airband screen (Radio, then Aviation) watches an airport's frequencies
all at once: tower, ground, clearance, approach, the ATIS, and 121.500 for
when it goes wrong. The frequencies come from
[OurAirports](https://ourairports.com/), the airport is the nearest to
your position (`[station]`) that has a controller on the radio, unless you
pick another, and the sound follows whoever talks, then waits 5 s for the
reply, because a call without its answer is half a sentence. The ATIS is a
recorded loop on its own frequency; it is kept but never followed, or the
screen would read you the weather every time the tower went quiet.

DESK offers the airports within 250 km in a sensible order rather than a
strictly geographic one: those with a tower, approach or area control
first, then those with only a flight information service, then the grass
strips with a common frequency, each group nearest first. Closed fields
are not offered at all; OurAirports keeps them, and I can confirm that
nobody answers on them. DESK's title says how many airports lie in the
circle. Without this, my own list was eight grass strips long and Budapest
Approach never made it.

| Key | What it does |
|-----|-------------|
| `←` `→` | The airport's next frequency down or up the desk, locked there |
| `↑` `↓` | The next or previous airport in DESK's order |
| `Shift+R` | Play the last over back; again for the one before it |
| `Esc` | During a playback, back to live; otherwise the menu, as ever |
| `Shift+F` | Follow: the sound goes to whoever talks |
| `l` | Lock: the sound stays on this frequency |
| `Shift+X` | Never follow the frequency you listen to, or follow it again |
| `z` | TALK's span: 2, 10 or 30 minutes |
| `Enter` | Watch the airport again, with the radio moved back over its frequencies |
| `f` | Type a frequency of your own (`122.975`): added to the airport's, listened to, locked |
| `Shift+Del` | Take your own frequency off again |
| `+` `-` | Volume |
| `0` | Mute, or not |
| `n` | Noise reduction on or off; on to begin with, `[NR]` in the title while it works |

Every over of the session is kept, so the "say again" you missed is one
`Shift+R` away. They are kept in memory only, at most 512 MB of them (some
seventy hours of a busy tower, which is more air traffic than anyone
should listen to in one sitting), the oldest going first, and none of it
is ever written to disk: quit, and they are gone. While one plays, live
goes on underneath; NOW says what you missed meanwhile, and `Esc` takes
you back. `Shift+R` and `Shift+X` are shifted because a plain `r` still
resets everything, and I would rather not find out what that does to a
landing.

OurAirports is kept by volunteers, and it is sometimes behind the real
world: it still had Budapest Approach on 129.700 when the Hungarian AIP had
long moved it to 122.975. So `f` here does not tune the radio away from
the airport, as it does elsewhere; the frequency you type joins the
airport's as your own. It gets a lane in TALK, a tile in DESK and its
overs are kept like any other; NOW says `own frequency` in its title and
`CUSTOM` where the role would be, so you never mistake your guess for
OurAirports' list. The radio is placed to hold it first and as many of the
airport's frequencies around it as fit. There is one own frequency at a
time: a second `f` replaces it, `Shift+Del` takes it off, and choosing
another airport drops it. It is not saved; the fix belongs in OurAirports,
where everyone gets it. A frequency off the airband (118 to 137 MHz) is
refused, with the reason in the log. The 8.33 kHz names work as you would
type them: `118.035` is the channel on 118.0333 MHz.

The radio can only hear so wide. When an airport's frequencies spread
further than its window, sdrtop places the window over the most important
ones and names the rest on a row of their own (`not watched, outside the
radio's window`), never drawing them as quiet. If the radio is moved off
the desk, `Enter` brings it back.

The mouse: click a frequency's tile in DESK or its lane in TALK to listen
there, locked; right-click a lane to skip it; click an over in TALK or a
row in OVERS to hear it again; click an airport in DESK to watch it; click
FOLLOW or LOCK in NOW. The airport you picked is kept in the config for
next time (`[airband]`, see [config](config.md#the-whole-file)).

A word before you start: in many countries it is legal to own the radio
and not legal to listen to air traffic, let alone keep or pass on what you
heard. Find out where you are. sdrtop keeps nothing past the session, and
you shouldn't either.

### Ham bands: the voices on sideband

The ham voice screen (Radio, then Ham bands) is for sideband voice, 160 m
to 10 m and the SSB corners of 2 m and 70 cm. Same laptop, same missing
Page Up, so again the arrows do it all:

| Key | What it does |
|-----|-------------|
| `←` `→` | The next voice down or up, in VOICES' order; with none that way, 1 kHz |
| `Shift+←` `→` | 10 Hz down or up, for the voice that sounds like a duck |
| `↑` `↓` | The next band up or down, skipping the ones your radio can't tune |
| `u` | LSB or USB, kept for the band |
| `Shift+W` | The width: 2.4, 2.7 or 3.0 kHz |
| `z` | The loupe under the waterfall: 5, 12 or 25 kHz either side of you |
| `{` `}` | The waterfall's contrast: how many dB above the noise as drawn the top colour sits, 10 to 50; 30 to begin with |
| `Shift+R` | Play the last 15 seconds back; again while it plays, 30 |
| `Shift+B` | Scan the band from voice to voice, the sound going along |
| `Esc` | Back to live from a playback or a scan; otherwise the menu |
| `Space` | Back to live from a playback; otherwise the radio, as ever |
| `+` `-` | Volume |
| `0` | Mute, or not |
| `n` | Noise reduction on or off; on to begin with, `[NR]` in the title while it works |

As on shortwave, `↑` `↓` belong to the gain again once you pick a stage
with `,` or `.`. The shifted keys are shifted because a plain `w` still
pauses the waterfall and a plain `r` still resets the radio; `Shift+B`
just followed them for company. `[` and `]` are still the VGA gain, which
is why the contrast got the curly ones.

The mouse: a wheel turn over the waterfall or the digits is 10 Hz, with
`Shift` 1 kHz. Click inside a voice on the waterfall and you land on its
carrier; click anywhere else and you land there, to the nearest 100 Hz.
Click a moment on OVERS in NOW to play from it to now, a row in VOICES to
listen there, a band's tile to go there, or LSB, USB or a width in NOW. A
click on a digit picks it, and the wheel over it moves it.

The band you were on and where you listened on each band are kept in the
config (`[ham]`, see [config](config.md#the-whole-file)), so 40 m opens on
the net you left it on, in LSB, and 20 m on whoever you were chasing there.

---

## Tips

- If you forget a key, `Esc` and then `Tab` to **Keys** shows the whole general
  list without leaving the app. It is generated from the same table the app
  dispatches on, so it cannot drift out of date the way the old `?` overlay did.
- Gain settings, frequency, markers, sweep band, trace style and waterfall palette
  are all saved when you quit with `q`. You can also edit them directly in the
  [config file](config.md).
- No key does anything irreversible. The worst outcome of pressing an unfamiliar
  one is that you learn something.
