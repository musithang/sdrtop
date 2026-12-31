# Layout presets

← [Back](README.md)

A *preset* is a named arrangement of panels: which ones are on screen, where they
sit, and how much room each gets. sdrtop ships with twenty-eight, grouped in the
[menu](screens.md#the-menu), and you can write your own.

There are two places to put one, and they behave identically:

- a `[presets.my_view]` block in `config.toml`, for something small you want next
  to the rest of your settings;
- a file of its own in `~/.config/sdrtop/presets/`, for a layout you want to keep,
  share, or not lose in a growing config.

Either way it is merged with the built-ins at startup, and your `config.toml`
blocks are round-tripped verbatim on save, so hand-written presets survive
quitting untouched.

**Every preset is overridable, including the built-ins.** Define one with the same
name as a built-in (`command_rail`, `spectrum`, `waterfall`,
`spectrum_waterfall`, `main`, `lab_iq`, `lab_rf`, `lab_timing`, `lab_signal`,
`lab_sweep`, `micro_main`, `micro_signal`, `micro_gain`, `micro_health`,
`micro_sweep`, `net`, `net_survey`, `net_census`, `net_ble`, `net_bt`,
`net_piconet`, `net_bench`, `net_connection`, `net_coded`, `wifi_survey`,
`wifi_frames`, `wifi_airtime`, `wifi_paths`, `radio_pocsag`, `radio_adsb`, `radio_castaway`, `radio_castaway_panorama`, `radio_castaway_satellite`, `radio_ft8`, `listen`, `listen_fm`,
`listen_air`, `listen_marine`, `listen_noaa`, `listen_sw`, `listen_pmr446`, `listen_lpd433`, `listen_cb`,
`listen_ham`, `listen_2m`, `listen_70cm`, `lab_ft8_signal`, `lab_ft8_band`, `lab_ft8_receiver`, `observer`) and your version replaces it, so the number key that
opens it now opens your layout. Those names are the whole list; a name that isn't
on it is a new preset, which appears in the menu automatically rather than taking
over a key.

A preset is a list of panels, each with a `name`, a `position`, and optionally a
size:

```toml
[presets.my_view]
panels = [
  { name = "header",   position = "top",    height = 5     },
  { name = "spectrum", position = "body"                    },
  { name = "log",      position = "right",  width_pct = 30  },
  { name = "footer",   position = "bottom"                  },
]
```

## Where it appears in the menu

Five optional fields put a preset somewhere in the [menu](screens.md#the-menu),
give it a number key and tell the menu's card what to say about it. Leave them
all out and the layout still works; it just lands under **Lab › Other** with no
shortcut.

```toml
[presets.my_view]
section = "lab"
slot    = 5
title   = "Nightwatch"
blurb   = "Waterfall and log, for leaving running"
about   = "The waterfall over the whole screen and the log beside it, for a night of watching one band."
panels  = [ ... ]   # exactly as above
```

| Field | What it does |
|-------|--------------|
| `section` | Which group it belongs to, by id: `command_rail` (**Spectrum**), `sweep` (**Sweep**), `lab` (**Receiver**), `micro` (**Compact**), `net` (**Overview**), `le` (**Low Energy**), `classic` (**Classic**), `coded` (**Long range**), `wifi_channel` (**Channel**), `pocsag` (**POCSAG**, under Radio), `ft8` (**FT8**, under Radio), `ft8_lab` (**FT8**, under Lab › Measure a mode), `listen` (**Any frequency**, under Radio › Listen), `listen_fm`, `listen_air`, `listen_marine` (**FM broadcast**, **Aviation**, **Marine**, under Radio › Listen), `listen_weather` (**Weather radio**), `listen_ham` (**Ham bands**), `listen_walkie` (**Walkie-talkies**), or a name of your own, which becomes a group under **Lab › Other**. The ids are older than the names and stay as they are, so a preset written for an earlier sdrtop still lands in the right place. `hidden` keeps it out of the menu entirely |
| `slot` | The number key, `1` to `9`, **within that group**. Leave it out and the layout is still listed, just without a shortcut |
| `title` | What the menu calls it. Defaults to the preset name |
| `blurb` | The half-line under the title. Optional, and worth writing: it is what tells you which of two similar layouts you want |
| `about` | A sentence or two for the menu's card: what you will see on this layout. Optional; without it the card leaves that paragraph out |
| `mouse` | `true` to have sdrtop take the mouse while this layout is on screen, so a click on the spectrum or the waterfall tunes there and the wheel steps. Off unless you ask, because a screen that takes the mouse is one where your terminal can't select text without `Ctrl+O` ([the mouse](keys.md#the-mouse)) |
| `band` | On a layout with the `listen` panel, the band it opens on: `fm_broadcast`, `aviation`, `marine`, `pmr446`, `lpd433`, `cb`, `ham_2m`, or `ham_70cm` (these two by the band plan of your Region). The layout starts on the band's own channel in its mode, unless you were already listening somewhere on the band, and the arrows, the wheel and a click go by its channels. Leave it out to listen anywhere |

A few things follow from how these are read:

- **Numbers are per group**, so `slot = 5` in `lab` does not collide with
  `slot = 5` in `micro`. That is the whole point of the groups: nine keys per
  group, instead of one exhausted row.
- **Two presets wanting the same slot is not fatal.** The one whose *preset name*
  sorts first keeps the key, the other stays in the list without one, and the
  reason is written to the log so you can see it happened. Losing a shortcut is a
  better answer than losing the layout.
- **A section name sdrtop does not know becomes a group of its own**, under
  **Lab › Other**, titled with the name you gave it.
- **`hidden` is how the built-in `observer` preset stays out of the way.** It is
  loaded by sdrtop itself, so there is nothing to pick.

## A preset per file

Write the layout as its own file. Drop `nightwatch.toml` in
`~/.config/sdrtop/presets/` and `nightwatch` is a preset from then on, alongside
the built-in ones:

```toml
# ~/.config/sdrtop/presets/nightwatch.toml
panels = [
  { name = "header_slim",  position = "top",  height = 4 },
  { name = "command_rail", position = "left", width_pct = 28 },
  { name = "waterfall",    position = "body" },
  { name = "footer",       position = "bottom" },
]
```

That is the whole installation step. There is no list to register the name in and
nothing to rebuild; open the menu and it is there. The file is just the
`panels = [...]` part, without the `[presets.name]` header, because the file name
is the preset name.

The twenty-eight built-in presets are written in exactly this format, so the quickest
way to build on one is to copy it rather than transcribe it from the docs. They
live in the source tree under `crates/sdrtop/src/config/presets/`.

Three things worth knowing:

- **A layout with no panels is refused**, and so is a file that will not parse.
  sdrtop skips it, writes the reason to `~/.config/sdrtop/sdrtop.log`, and loads
  the rest: one stray comma should not cost you your other layouts or stop the
  radio from starting.
- **Only `*.toml` is read**, so notes and backups in that directory are ignored.
- **`config.toml` wins over a file.** If a name is defined both as a
  `[presets.*]` block and as a file, the block is the one that loads, on the
  grounds that it is the file you edit by hand and the one sdrtop rewrites.

## Positions

| Position | Where it goes | Size field |
|----------|---------------|------------|
| `top`    | Full-width strip at the top    | `height` in rows |
| `bottom` | Full-width strip at the bottom | `height` in rows |
| `left`   | Left column of the body        | `width_pct`, percent of body |
| `right`  | Right column of the body       | `width_pct`, percent of body |
| `body`   | Centre column, fills what's left | none |

Position names are lowercase. A capitalised `"Top"` fails to parse, and what a
parse failure costs you depends on where the preset lives: in `config.toml` it
takes the [whole file down to defaults](config.md#where-the-config-lives), while a
file in `presets/` costs you only that one layout. Either way the reason is in
`~/.config/sdrtop/sdrtop.log`.

**You can stack panels in the same position.** Several `top` panels stack downward
in the order you list them, several `bottom` panels likewise, and a `body` column
can hold more than one. That's how the lab presets fit a banner under the header
and a marker bar, a log and a footer along the bottom.

Panels with no `height` ask for their own preferred height, which is usually what
you want for `footer` and the thin bars.

Two arrangements have behaviour attached:

- A centre column that is exactly `spectrum` followed by `waterfall` **bonds** the
  two into one instrument sharing a single frequency ruler, instead of two panels
  facing each other across a pair of borders.
- Listing `fm_demod` anywhere runs the demodulator. The job follows the panel, not
  the preset name, so your own layout gets a working demod bench, and leaving it
  out costs nothing on every other layout.

And one thing is attached to the **name**: a preset whose name begins with `lab_`
renders in **instrument mode**, with the frame colours cooled toward steel blue,
and it's the only kind of preset that draws the reference level and reference
trace overlays. If you want those, name accordingly.

## Panel names

These are the valid values for `name`. What each one actually draws is in
[What you see on screen](screens.md).

**Structure:** `header` · `header_slim` · `footer` · `log`

**Spectrum and waterfall:** `spectrum` · `waterfall`

**Cockpit and lab chrome:** `command_rail` · `lab_banner` · `lab_marker`

**Signal:** `signal_strip` · `signal_metrics` · `signal_characterization` ·
`fm_demod`

**RF front end:** `rf_chain` · `level_diagram` · `adc_loading`

**IQ:** `iq_diagnostics` · `iq_constellation` · `iq_histogram` · `image_scope`

**Timing and health:** `timing_diagnostics` · `timing_stripchart` ·
`timing_vitals` · `system_resources`

**Sweep:** `sweep_panel` · `sweep_strip`

**Compact views:** `micro_panel` · `micro_signal_panel` · `micro_gain_panel` ·
`micro_health_panel` · `micro_sweep_panel`

**NET:** `net_capability` · `net_occupancy` · `net_coexist` ·
`net_decode_health` · `net_census` · `net_ble_packets` · `net_ble_detail` ·
`net_ble_connection` · `net_coded_packets` · `net_coded_detail` ·
`net_bt_hops` · `net_bt_piconets` · `net_bt_packets` · `net_bt_bench`. What each shows is on
[the NET page](net.md); three of these were renamed or replaced, which that
page's [last section](net.md#if-you-wrote-your-own-net-preset) lists.

**Wi-Fi:** `net_wifi_survey`, the thirteen channels side by side: how busy
each one's busiest megahertz was and the airtime its own frames stated, by
format, over the survey's visits ([Channel survey](net-wifi.md)).
`net_wifi_least_busy`, the survey's card: the least busy channel when the
visits can tell it apart, and in words when they cannot yet.
`net_wifi_river`, a capture of the channel's air as lanes of frames, each
in its format's colour, as wide as its airtime and as tall as its SNR, at
1 ms, 40 µs or 4 µs a cell.
`net_wifi_frames`, the capture's frames in time order from its trigger:
their format and what their signalling said, the gap before each, its
airtime, offset and SNR, and another channel's frames by how far away
they are.
`net_wifi_card`, the Frames view's card: this channel's frames a second
over whole seconds, by format, and the selected frame field by field with
its clock and its channel, or the account of every preamble found.
`net_wifi_airtime`, what is spending the channel's time, a column a
second: how busy its busiest megahertz was beside the airtime its frames
stated, by format, 0 to 100 %, with the reading in its title where the
card has no room.
`net_wifi_ledger`, what spent that time: a row a format and rate, its
share of the time heard, frames a second and airtime a frame.
`net_wifi_share`, the Airtime view's card: the share of the time the
frames took over the last 20 s with its 1 sigma, the energy's beside it,
and the rhythm, the gaps between frames against SIFS and DIFS.
`net_wifi_path`, the way from one router to the antenna: how strong each
of 42 tones arrived over the last second, with its 1 sigma.
`net_wifi_path_map`, how far each tone is from a picture kept earlier, a
second a line, the newest on top.
`net_wifi_path_card`, the Paths view's card: how much the path is changing
now against what noise alone would give, the last minute of it, and how far
it is from the picture; on a narrow screen `net_wifi_path_line` stands in
for it, two lines and the strip.

**Radio:** `listen`, the Listen screen's radio: the listening frequency in
big digits (five rows on a wide screen, three otherwise), each digit one you
can move, the mode, the bandwidth and the step, the station as its RDS names
it with what it plays, the level in dB over the channel's own noise, and on
the right, in columns of their own, the sound (squelch, volume, where it
goes) and the radio's own gain, a slider per stage. `listen_dial`, the
spectrum's own scale standing over it, the needle where you listen, with
the stations whose names RDS gave centred over their traces where you
heard them, and on a band its channels by their names. `listen_sound`, what you hear drawn as a spectrogram, the
sound's latency, gaps and the sound card's clock, where it goes, and when
the speakers or another sink refuse it, why; it gives
its column up under 120 columns. `watch_now`, the PMR446 screen's top:
the channel someone is talking on in big digits, the code the handhelds
would show beside the tone in Hz, how long this over has run, the level
over the channel's own noise, that channel's last two minutes drawn as
bars, whether the sound follows the talker or stays locked, and on the
right the squelch, the volume, where the sound goes and the radio's gain.
`watch_activity`, every channel of the band against time, a row each over
the last 5, 15 or 60 minutes: a cell lit wherever someone talked, as warm
as they were strong, solid where you heard them and shaded where the sound
was elsewhere, with the last code heard, how long ago, and the session's
conversations on it; a skipped channel stays on the board, dim.
`watch_calls`, the conversations of the session, the latest first: when
each began, the channel, the code where it was measured, its overs, how
long, its peak, and whether it is on now, was missed or is skipped, with
the busiest channel and the silent ones at the foot; it gives its column up
under 120 columns. `watch_band`, the band's own spectrum, channel by
channel, with a live waterfall under it, a row every tenth of a second,
and the channels numbered along the foot; it gives way first on a short
screen.
`sw_bands`, the shortwave screen's bands: a tile for each broadcasting
band your ITU region has (the tropical ones marked `tropics`), how many
broadcasts the schedule has on it now, and what you heard there when you
last watched it; without a position set, every band with its regions.
`sw_now`, the station you listen to: the frequency in big digits, the
carrier heard over the band's floor and its last minute, and on rows of
their own what the schedule says is on it, where it is sent from, how far
and whether the path is dark. `sw_clock`, UTC in big digits, your local
time, day or night where you are, the minutes to the top of the hour, and
the schedule's season; it stands beside `sw_now` and gives way under 140
columns. `sw_stations`, the band's frequencies heard or on the schedule,
a row each, `◆` where a broadcast is aimed at you. `sw_band`, the band's
spectrum with its waterfall and the kilohertz every 50; it gives way under
120 columns.
`ham_bands`, the ham voice screen's bands: a tile for each amateur band
with an SSB phone segment, 160 m to 70 cm, its sideband, and the voices you
heard there and how long ago; a band your radio can't tune says so, dim.
`noaa_now`, the NOAA Weather Radio channel you listen to: the frequency in
big digits, the transmitter it likely is and which way to aim, its level, the
counties it serves and the range its level kept to. `noaa_channels`, the seven
channels side by side: a card each, and on a tall screen the last hour and
the spectrum over the waterfall. `noaa_map`, the likely transmitters round
you on a map, each in the colour of its level; it stands beside
`noaa_channels` and gives way under 180 columns. `noaa_alerts`, the alerts
heard on any of the seven, a row each, a click playing the message after it;
it goes with the map, and without it the last alert is a line under the
waterfall.
`ham_now`, the frequency you listen to in big digits, as hams quote it (the
suppressed carrier), how far it stands over the band's floor, its last
minute, and under it OVERS, two minutes of who talked when. `ham_waterfall`,
the whole voice segment with the band plan's marks over it, and a loupe a
few kilohertz either side of you. `ham_voices`, every signal in the segment
by frequency, the ones that aren't voices said so; it gives its column up
under 120 columns. `ham_beacons`, the eighteen NCDXF beacons and the dashes
heard from each; it only stands on a screen of 170 by 38 or more.
`air_now`, the airband frequency you hear, in big digits: whose it is,
the airport and how far, who has been talking and for how long, FOLLOW or
LOCK, and during a playback which over it is, how far in, and what live
said meanwhile. `air_desk`, the airports within 250 km, controlled ones first, the watched one lit, and
a lamp for each of its frequencies: `●` talking lately, `○` quiet, `≋` a
broadcast loop, `·` out of hearing. `air_talk`, every watched frequency on
one timeline of the last two minutes, so a call and its reply sit one above
the other; what the radio cannot hear is named on a row of its own, never
drawn as quiet. `air_overs`, every over of the session, newest first, with
`♪` on the ones you heard; it gives its column up under 125 columns.
`air_band`, 118 to 137 MHz with the radio's window bracketed and the desk's
frequencies marked on it.
`pager_face`, a POCSAG pager as one looks: the page on its
dot-matrix display, its address and what it took repairing, the buttons
with their keys, and the link along the bottom. `pager_inbox`, every page
received this session, newest first, with its text. `pager_card`, the page
on the display as it was received: rate and clock error, shift, offset,
level and decision SNR, preamble and sync, codewords and repairs, polarity,
address, what decided its kind, how it ended, and one codeword's bits with
the repaired ones lit. `adsb_sky`, the sky as you would look up at it:
the horizon unrolled, bearing across and elevation up, every aircraft
drawn where to look for it from your station (`[station]`), the sun among
them; 17 rows on a wide screen, 13 below. `adsb_passes`, a lane per
aircraft from five minutes back to ten ahead, its elevation as a bar,
heard bright and the forecast dim and labelled as one. `adsb_map`, north
up, your station in the middle, range rings and airports; it gives its
column up under 185 columns. `adsb_card`, the chosen aircraft, every
field with its age; it gives its column up under 150. `castaway_sky`, all
the sky Iridium's satellites crossed, each pass a thread, bright where it was
heard; before there is a place, the calls' pitch by time. `castaway_panorama`, the
same sky unrolled along the horizon. `castaway_pass`, `castaway_beams`,
`castaway_satellite`, `castaway_says`, `castaway_passes`: one satellite
followed, its pass against what was foretold of it, the beams it calls down,
where it is, what its calls say, and when it comes again. `castaway_place`,
where the radio is and how far off that may be. `castaway_crystal`, its
frequency error, now and by the hour. `castaway_window`, which way the
antenna sees, and `castaway_ways`, how much is heard each of eight ways.
`castaway_overhead`, the satellites that are up and the next to rise.
`castaway_when`, why there is no time. Between 110 and 185 columns
`castaway_window_under` and `castaway_ways_under`, the same two, stand under
the place instead and the rest give way. `ft8_map`, the world around you as FT8 hears it:
centred on your position (`[station]`), every station in the true direction
of its path and drawn only where it said it was, the land coloured by the
sun for day, grey line and night, on a logarithmic or a linear range. `ft8_cycles`,
one line: the last minute's cycles with their counts (or cut, or skipped),
the one being heard, and the clock and receive path as the stations heard
judge them. `ft8_band`, the band as a river, a row a cycle, every decode a
bar on its tone with its call, and the energy that did not decode.
`ft8_decodes`, the decodes cycle by cycle with SNR, DT, tone, message,
distance and bearing. `ft8_station`, the chosen station's newest decode and
everything it measured and took.

**FT8 Lab:** `ft8_ladder`, the chosen station's newest transmission symbol by
symbol: each of the 79 symbols' energy on every tone (and one guard tone either
side) on the theme's own colour ramp, the tone the codeword sent drawn through
it, the symbols the code repaired and the Costas symbols that were not where
they belong marked under it, and how clearly each symbol was decided.
`ft8_track`, tone 0 through the transmission against the line the decode
fitted, each point with its own spread, and a dot where the signal was too
weak to say. `ft8_power`, the transmission's power half symbol by half symbol
over its mean, and whether the path was steady or fading. `ft8_decode`, the
transmission's numbers (SNR, DT, tone 0 with its spread, drift, path, sync,
what decoding took) and every transmission of the same station still held.
`ft8_reach`, the last hour's decodes by time and distance (a dot each, on
World's log scale, placed only by a locator the station sent), with decodes
a cycle by parity, the noise under the band within one setting, and the
farthest station of each quarter hour. `ft8_slots`, the band in 50 Hz slots,
how often each was busy in the last ten minutes' even and odd cycles, and
the quietest of each, as heard here. `ft8_bearings`, the hour's placed
stations in sixteen directions from you, each with its count and median best
SNR, and the open direction named from twenty stations up. `ft8_skip`, SNR
against distance, each station at its best decode. `ft8_hour`, stations each
quarter hour, decodes a cycle and the share calling CQ. `ft8_clock`, the
hour's DTs as a histogram with the median, the verdict as the cycle row
computes it (this computer's clock and the receive path together), and how
many fell past a second. `ft8_sensitivity`, the hour's decodes by SNR with
the level this decoder reads half of what is sent marked, and the weakest
decode's distance from it. `ft8_decoder`, the funnel from candidates to new
decodes over the cycles held, what belief propagation and OSD each finished,
what was refused, each pass's yield, and how hard the held decodes were to
read (with the share that needed OSD, where false decodes come from).
`ft8_load`, decode seconds a cycle against the fifteen a cycle gives, the
cycles skipped or cut, and what the feed lost. `ft8_radio`, the peak against
the radio's ceiling, the strongest signal in the capture outside the FT8
band, the frequency reference (which no FT8 measurement can check) and the
timing bench's figures.

**Observer:** `observer`

A name sdrtop doesn't recognise is skipped rather than fatal, so a typo costs you
that panel and not the layout.

---

Presets decide *which* panels you see. [What you see on screen](screens.md)
explains what each one is telling you, and [The Lab presets](lab.md) covers the
measurement benches in depth. For the rest of the config file, see
[Configuration](config.md).

← [Back](README.md)
