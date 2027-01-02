# Configuration

← [Back](README.md)

---

## Where the config lives

sdrtop saves your settings automatically when you quit with `q`. The file is at:

```
~/.config/sdrtop/config.toml
```

It's plain text, and editing it by hand is safe. Changes take effect next launch.
Writes are atomic (temp file, then rename), so an interrupted save can't leave you
with half a config.

> **One thing to know before you edit.** If the file doesn't parse, sdrtop doesn't
> guess which line you meant. It falls back to **all defaults** for the whole file
> and carries on, so a single stray character can look like "sdrtop forgot
> everything". It does say so, but the message goes to `~/.config/sdrtop/sdrtop.log`
> rather than the screen, because by then the TUI owns the terminal. If your
> settings vanish after a hand edit, that log is the first place to look.

The config is **device-agnostic**: the same file works for a HackRF or an
RTL-SDR. Any value outside the active device's range is clamped into it at
startup rather than rejected, so a config saved on a HackRF at 2.4 GHz and
10 Msps still boots an RTL-SDR at a legal frequency and rate instead of failing.
With more than one radio connected, pick one with `--device`; `sdrtop --help`
lists the backends it takes.

---

## The whole file

Everything sdrtop understands, in one place. Every field is optional; anything you
leave out gets its default, and any field sdrtop doesn't recognise is ignored
rather than treated as an error.

```toml
[radio]
frequency_hz = 92800000    # tuned center frequency, in Hz
sample_rate  = 2000000.0   # samples/sec. HackRF 2–20 M · RTL-SDR 0.9–3.2 M
gain         = "LNA=24,VGA=30"  # per stage, or a bare total like gain = 54
recall_hz    = [0, 0, 0]   # Command Rail recall slots. 0 means empty

[radio.boost]               # front end boost, each radio by its own name
"HackRF One" = false        # HackRF RF amp · RTL-SDR tuner AGC · Airspy R2 and HF+ AGC

[display]
active_preset      = "command_rail"  # which layout to open on
graphics           = "off"           # off · sixel · kitty: pictures in pixels
waterfall_max_rows = 512             # rows of history the waterfall keeps
waterfall_palette  = "classic"       # classic · amber · ice · phosphor
spectrum_style     = "braille"       # braille · fill · scatter

[theme]
base = "nord"                        # see themes.md for the six palettes

[net]
bt_channels = 8            # classic Bluetooth channels given a receiver at once

[station]
latitude  = 47.497         # where you listen from, degrees north (-90 to 90)
longitude = 19.040         # degrees east (-180 to 180)
callsign  = "HA5ZZT"       # yours, if you have one

[ft8]
range = "3000"             # the map's reach: log, 1500, 3000 or 9000
rays = false               # the map's switches, as its focus mode (m) left them
names = "this cycle"       # all, this cycle or none
window = "15 min"          # this cycle, 15 min, 1 h or session
this_band = true
long_path = true           # the long way round to the chosen station

[shortwave]
band = "sw_31"             # the band the shortwave screen was last on

[airband]
airport = "LOWW"           # the airport the airband screen was last on

[ham]
band = "ssb_40"            # the band the ham voice screen was last on

[ham.bands.ssb_40]         # where it listened on 40 m
hz       = 7145000
sideband = "LSB"
width    = 2700.0

[record]
max_seconds = 60.0         # an IQ recording stops at whichever limit comes first
max_gb      = 4.0          # see recording.md

[sweep]
start_hz = 400000000       # scanner band start
stop_hz  = 500000000       # scanner band end
dwell_ms = 200             # measure time per step (50–2000)

[tinysa]
basic_input = "low"        # Basic only: low or high
points = 450                # 64, 128, 290, 450, 900 or 1800
rbw = "auto"                # resolution bandwidth in kHz
attenuation = "auto"        # Basic LOW and Ultra: auto or 0–31 dB
high_attenuation = false    # Basic HIGH coarse attenuation
lna = false                 # Ultra only
spur = "auto"               # Basic uses on/off; Ultra also accepts auto
ext_gain_db = 0             # -100–100 dB
```

Each waterfall cell shows two rows of history, so `waterfall_max_rows` is twice
the visible height plus however far you want `J` / `K` to scroll back. Values
below 256 are raised to 256 at startup: less than that cannot fill a full-height
waterfall, and the plot would stop short of its own bottom border.


Markers and your own presets get their own blocks, described below.

**`[radio]`** is the tuning state, and it's what `q` writes back. `recall_hz` holds
the Command Rail's three recall slots, which you set with `M` in rail focus, so
tuning memory lives with the radio rather than with the display.

**`[station]`** is you, not the radio, so it stays when you swap radios. The
position is what the FT8 map is drawn around, and the call is what marks a
message as addressed to you. Both are optional, and sdrtop guesses neither: no
position means no map, no call means nothing is marked yours. A latitude of 95
or half a position (one coordinate without the other) is refused at start,
said in the log, and treated as not there. The block is written only once
something in it is set.

**`[ft8]`** is how you left the FT8 map: its range (`z`) and the switches of
its focus mode (`m`; see [keys](keys/radio.md#ft8-map-focus-mode)), `grid`, `rings`
and `sun` among them, all on unless set to `false`, and `long_path`, off
unless set to `true`. Only what differs from the
default is written, so a map you never touched leaves no block. A word sdrtop
does not know (`window = "fortnight"`) is said in the log at start and left at
its default; the rest of the block still counts.

**`[shortwave]`** is the band the shortwave screen was last on, by its id
(`sw_49`, `sw_41`, `sw_31` and so on), written once you have picked one with
the arrows or a click. A band your region doesn't have still opens, since
the id is all sdrtop keeps; an id that isn't a shortwave band at all is
ignored and the screen opens on 41 m.

**`[ham]`** is the band the ham voice screen was last on, by its id
(`ssb_160`, `ssb_80`, `ssb_40` and so on up to `ssb_2` and `ssb_70`), and under
`[ham.bands.<id>]` where it listened on each band it has been on: the
frequency in Hz, `LSB` or `USB`, and the width in Hz. They are written as
you go; an id that isn't an amateur band is ignored, and without a band the
screen opens on 20 m, or on the first band your radio can tune.

**`[airband]`** is the airport the airband screen was last on, by its
ident as OurAirports lists it (`LHBP`, `LOWW`), written once you have
picked one with the arrows or a click. Without it the screen watches the
airport nearest your position; an ident OurAirports doesn't have is
ignored, and the nearest stands.

**`[radio.boost]`** remembers the front end boost (`a`) per radio, under the
name the header shows, so a HackRF you left with its amp on does not hand
that amp to the next radio you plug in as an AGC it never asked for. A radio
with no line starts with its boost off, and only radios that have one get a
line. Older configs had a single `amp_enabled` for everybody; sdrtop no
longer reads it, because nobody remembers which radio it was saved on, least
of all the file.

### The gain line

`gain` takes either shape:

```toml
gain = "LNA=24,VGA=30"   # name each stage
gain = 54                 # or give a total and let sdrtop place it
```

Names are the ones your device reports, matched without regard to case, and
separated by commas or semicolons. Whitespace around them doesn't matter. A stage
you don't name keeps whatever it already had, so `gain = "VGA=30"` is a legal
thing to write and means "leave the front end alone".

A **bare number** is the whole chain, and sdrtop spreads it the same way the `↑`
key does: front stage first, up to its ceiling, then the next. That is on purpose.
It means the file and the knob can't disagree about what "54 dB" looks like.

Every value is snapped onto its stage's own grid. Ask a HackRF LNA for 30 and you
get 32, because that stage moves in 8 dB steps and 30 isn't one of them.

If you name a stage the radio doesn't have, sdrtop says so in the log and tells
you which stages it does have. It does not quietly apply the number to the
nearest-sounding one.

Quitting always writes the named form, listing every stage the device has:

```toml
gain = "LNA=40,VGA=20"
```

**Upgrading from 0.4.x.** The old `lna_gain` and `vga_gain` fields still load,
and still override the first and second stage respectively, so an existing config
opens exactly where you left it. They are no longer written: the first time you
quit, they are replaced by one `gain` line. Nothing to do, and nothing lost.

They were replaced because they were a HackRF's shape imposed on everything else.
A radio with three gain elements had no way to say so, and one with a stage named
something other than LNA or VGA had to pretend.

**`[display]`** is what the screen looks like. `waterfall_palette` and
`spectrum_style` are the two you're most likely to want to set by hand, because
they're otherwise only reachable through `p` in waterfall focus and `d` in
spectrum focus, and both persist once you've picked one. `graphics` is the
menu's **Options › Display › Pictures**; what it needs from your terminal is in
[Advanced usage](advanced.md#pictures-in-pixels).

**`[theme]`** takes a base palette plus optional per-field overrides. See
[Themes](themes.md).

**`[sweep]`** configures the band scanner, described below.

**`[tinysa]`** sets the controls applied after the backend resets the analyzer to
a safe input baseline. The Options pane updates these values at runtime. They
are saved from the analyzer's current state on quit. Other backends preserve the
block unchanged.

`basic_input` selects the Basic model's physical connector for the full session.
It accepts `low` from 100 kHz to 350 MHz or `high` from 240 MHz to 959 MHz.
This is a startup-only setting. Restart sdrtop after editing it. An explicit
`?input=low` or `?input=high` in `--device` takes priority at startup. A
bare `--device tinysa` or `--device tinysa=PATH` uses `basic_input`.

Basic LOW and Ultra use `attenuation`. Its choices are `auto` or 0–31 dB. Basic
HIGH uses `high_attenuation`. `false` sends `attenuate 0`. `true` sends
`attenuate 1`, which enables the firmware's frequency-dependent coarse
attenuation of roughly 25–40 dB. Each connector's setting is saved separately.
Press Enter on LOW or Ultra attenuation to type a value from 0 to 31. Use the
arrow keys to select `auto`. External gain accepts direct integer entry from
-100 to 100 dB.

Ultra firmware always selects its input automatically. `basic_input` remains
unchanged after an Ultra session. An explicit Basic input in `--device` is
ignored on Ultra and produces a note in the startup log.

Basic analyzers use `spur = "on"` when the file contains `"auto"` and use
`rbw = "auto"` for Ultra-only RBW values `0.2`, `1` and `850`. These original
values stay in the file unless you explicitly change the corresponding option
during the Basic session. The Ultra-only LNA value also stays in the file when
a Basic analyzer is used.

Invalid values are reported with the `[tinysa]` key and its allowed choices when
a tinySA opens.

---

## Runtime input: frequency and sample rate

While sdrtop is running, `f` prompts for a frequency and `s` for a sample rate,
both **in MHz**, both as a plain number. No units, no suffixes: `92.8`, `433.92`,
`1090`, `2400`.

A value outside your device's range is clamped into it rather than rejected, so
typing `9000` on an RTL-SDR gets you its ceiling instead of an error. Something
that isn't a number at all does get an error, in the log, naming the valid range.
A radio that takes only a fixed list of rates (the Airspy R2 and HF+) shows the
list when you press `s`: step through it with `←` `→`, or type one, then `Enter`.

---

## Spectrum markers

Named frequencies that appear as labelled vertical lines on the spectrum. Place
them with `m` in spectrum focus, or write them here:

```toml
[[display.spectrum_markers]]
freq_hz = 92800000
label   = "FM Radio"

[[display.spectrum_markers]]
freq_hz = 156800000
label   = "Marine ch16"
channel_bw_hz = 25000     # optional: the channel width to draw around it
```

Add as many as you like. `channel_bw_hz` is what `b` cycles in spectrum focus
(6.25, 12.5, 25, 50, 100, 200, 500 kHz, then none); leave it out and the marker is
just a line.

---

## Sweep scanner

The `lab_sweep` preset (`Sweep 1`) and `micro_sweep` (`Sweep 2`) scan a band wider
than one sample-rate window by retuning across it. The band and dwell time are set
in `[sweep]` above.

The step between positions is derived from the sample rate automatically (about
90 % of it, for a small overlap). You don't have to edit the config to change the
band: in the sweep panel's focus mode (`g`), `S` and `E` prompt for the start and
end frequency in MHz, `+` and `-` nudge the dwell live, `←` and `→` move the
cursor, `M` toggles peak against mean, and `Enter` jumps the radio to the cursor
frequency. Your last band and dwell are saved on quit.

A sweep cycle takes a couple of seconds, so it's for *finding* signals rather than
real-time monitoring. Once you spot one, `Enter` tunes to it.

---
## Custom layout presets

A *preset* is a named arrangement of panels: which ones are on screen and where.
sdrtop ships with twenty-eight, and you can write your own, either as a
`[presets.my_view]` block here or as a file of its own.

That has its own page: **[Layout presets](presets.md)**.

---

## What survives a save

`q` rewrites the config from the running state, which means it overwrites
`[radio]`, `active_preset`, the markers, the sweep band and dwell, the waterfall
palette and the spectrum style with whatever they are at that moment. Your
`[presets.*]` blocks and your `[theme]` block are preserved verbatim, apart from
`theme.base`, which follows `--theme` when you pass it.

> Per-field theme overrides used to be dropped on every save. They are kept now.
> If you have been working around it with a separate `--config` file, you no
> longer need to.

If you want a hand-edited value to stick in general, quit with `Ctrl+C` rather
than `q`. And if you're driving sdrtop from a script or testing a layout,
`--config /tmp/whatever.toml` keeps the experiment away from your real settings
entirely.

## Who writes what

Two programs read this file now, sdrtop and [monasd](monas/monasd.md), and they share
it by each writing only the blocks that are theirs. Everything else in the file
is left exactly as it was, including a block neither of them knows, so a key you
added by hand, or one a newer version wrote, survives either of them.

| Blocks | Whose | Written by |
|---|---|---|
| `[radio]`, `[sweep]`, `[net]`, `[record]`, `[pager]`, `[station]`, `[ft8]`, `[tinysa]`, `[airspy]`, `[airspyhf]`, `[sdrplay]`, `[plutosky]` | the engine's: the radio and what it measures with | sdrtop on `q`, monasd when it stops |
| `[display]`, `[theme]`, `[shortwave]`, `[airband]`, `[ham]`, `[presets.*]` | the terminal's: how it shows things | sdrtop on `q` |
| `[monasd]` | yours | nobody; you edit it |

So a monasd that ran all week in the attic can't reset your layout, and an
sdrtop session on the laptop can't touch monasd's token. The radio's settings
really are shared, which is the point: tune somewhere in sdrtop, quit, and
monasd starts there next time, and the other way round.

The `[monasd]` block holds `listen` (the address it serves on, `host:port`),
`token` (what a client off this machine has to present; required for anything
but loopback), `mode` (what it computes, by a view's name) and `job`
(`occupancy` logs the 2.4 GHz band a minute at a time). A flag on
monasd's command line wins over the file. The [monasd page](monas/monasd.md) has the
rest.

---

For workflows and less-obvious behaviour, see
[Advanced Features](advanced.md). For every key, including the focus modes that
drive these settings live, see [Keyboard Shortcuts](keys.md).
