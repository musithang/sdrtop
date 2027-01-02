# Advanced Features

← [Back](README.md)

The less-obvious behaviour: what happens when you have two radios, when something
else already has the one you want, when the terminal is 40 columns wide, and what
sdrtop deliberately does not do.

This page is workflows and behaviour. For the reference material it used to
duplicate, go straight to the source:

| Looking for | Go to |
|-------------|-------|
| Every key, including focus modes | [Keyboard Shortcuts](keys.md) |
| What a panel draws | [What you see on screen](screens.md) |
| What a measurement means | [The Lab presets](lab.md) |
| Config fields, presets, panel names, positions | [Configuration](config.md) |
| Markers, gain recipes, workflows | [Tips and Tricks](tips-and-tricks.md) |

---

## Command-line options

```sh
sdrtop --frequency 92800000      # start tuned here (Hz)
sdrtop --gain "LNA=24,VGA=30"    # name the stages your radio reports
sdrtop --gain 54                 # or a total, placed front stage first
sdrtop --device rtlsdr           # pin a backend: hackrf | rtlsdr | airspy | airspyhf | soapy
sdrtop --theme nord              # see themes.md
sdrtop --config ~/my-config.toml # use a different config file
sdrtop --listen wfm:92.8M        # straight to the speakers: am, nfm or wfm
```

`--lna` and `--vga` are still there and still work, setting the first and second
stage by position. They are the pre-0.5.0 way of saying it and are kept so old
scripts keep running; `--gain` says the same thing by name and reaches stages
those two cannot.

Flags override the config file, and they're applied before the device is opened,
so `--frequency` and `--gain` take effect on the very first frame rather than
after a retune. If `--gain` names a stage your radio doesn't have, the log says
so at startup and lists the ones it does have.

`--listen` starts the radio receiving and puts the station on the speakers,
no keys pressed. The frequency is plain Hz or has a k, M or G on it, and if the
channel sits outside what the radio is taking in, sdrtop retunes so it fits and
the log says where it went. Ask for something the radio can't reach and it
won't start at all: it tells you why and exits, which beats a screen full of
nothing. Sound needs a build with the `audio` feature; the release tarball has
it, a plain `cargo build` doesn't, and the log will tell you which one you've got.

`--config` is the one worth remembering. It swaps the whole settings file, which
makes it the clean way to keep a throwaway experiment (a layout you're testing, a
band you're scripting) away from your real `~/.config/sdrtop/config.toml`. Since
`q` saves, driving sdrtop from a script without `--config` will rewrite your
settings.

---

## The session log

sdrtop takes over the terminal completely, which means there's nowhere on screen
for an error that arrives while the alternate screen is up. So for the whole
session it redirects its own error output to `~/.config/sdrtop/sdrtop.log`, and
restores the real stderr on the way out. Anything that would otherwise have
scribbled over your spectrum ends up there.

What's in it and when to read it:
[Troubleshooting](troubleshooting.md#start-here-the-log-file).

The in-app log is a different thing: that's sdrtop talking to *you* about retunes,
gain changes, snapshots and warnings, shown in the `log` panel and in the Command
Rail's `L` overlay.

---

## More than one radio

### The device picker

Plug in more than one radio and sdrtop shows a picker before the TUI starts,
listing every HackRF and RTL-SDR it can see by type and serial:

```
Select device:
  ▸ HackRF One (Serial: 000000000000953c64dc2a1d89c3)
    RTL-SDR R820T (Serial: 00000001)

[J]up [K]down [Enter]confirm [Q]uit
```

`j` / `k` or `↑` / `↓` to move, `Enter` to confirm.

`--device hackrf`, `--device rtlsdr` or `--device soapy` skips the picker when
your radios are
different types. Pinning a *specific* serial isn't possible yet, so with two of
the same kind you still get the list.

### One radio per instance

sdrtop drives one radio at a time. For several at once, run several instances,
which works fine because each one only needs a terminal:

```sh
# two panes, two radios
tmux new-session -d 'sdrtop --device hackrf --config ~/.config/sdrtop/hackrf.toml'
tmux split-window   'sdrtop --device rtlsdr --config ~/.config/sdrtop/rtl.toml'
```

Giving each instance its own `--config` is what stops them overwriting each
other's settings on quit.

Across machines, SSH works the same way:

```sh
ssh pi1@pi1.local 'sdrtop --frequency 433920000' &
ssh pi2@pi2.local 'sdrtop --frequency 156800000' &
```

---

## Observer mode: when another app owns the radio

### What it is

If you start sdrtop while another app (GNU Radio, SDR++, `hackrf_transfer`, a
`rtl_*` tool) already holds the device, sdrtop can't take control. Rather than
failing, it enters **observer mode** and reports what the operating system will
tell it.

In observer mode sdrtop still shows:

- the device: its name, maker and serial number
- the USB link: speed, the power it asked for, bus and device number, and on
  Linux how long it has been plugged in
- which process is holding the radio, with its command line, CPU share,
  memory and how long it has been running
- its own CPU and memory use

Whatever the system won't say shows as a dash. Another user's process keeps
its details to itself, and macOS doesn't say when a device was plugged in.

It cannot tune, change gain, or stream samples, so there is no spectrum,
waterfall or measurement. The display marks itself accordingly, and quitting does
**not** save the config, since nothing about the session describes your real
settings.

It opens straight onto the observer screen, not the menu. `Esc` still opens the
menu, and `Esc` again brings you back. The other views are there too, but they
need a stream, so opening one leaves the observer screen until you restart.

### Getting the radio back

Quit the other app, then quit sdrtop with `q` and start it again: it opens the
radio normally. Observer mode doesn't take the radio over by itself when it
frees up, so a sdrtop left running stays an observer.

### Finding out what has it

The observer panel names the process. If you want to confirm from outside:

```sh
# what is on the USB bus at all
lsusb

# which process has a USB device open
sudo lsof /dev/bus/usb/*/* 2>/dev/null
```

On a Mac, the system keeps the answer in its device registry, which is where
sdrtop reads it too:

```sh
ioreg -p IOUSB -l -w0 | grep -E '"USB Product Name"|UsbExclusiveOwner'
```

And if you know what it is:

```sh
pkill -f gnuradio
pkill -f sdrpp
```

---

## Compact views on small screens

**Lab › Compact** in the menu holds the field views, on `1` to `4`. They exist
because sdrtop shouldn't need a full terminal to be useful: in a slim tmux split, an SSH
session on a phone, or a cyberdeck's screen, the full panels stop being readable.

Each view adapts to the width it's given across three layouts, so it stays
readable from an 80×24 SSH session down to a 40-column framebuffer. What's in each
view is in [What you see on screen](screens.md#compact-views).

The compact sweep view starts a scan on its own, so it's self-contained for field
use: open `Sweep 2`, Small sweep, and it begins. It sits under **Sweep** rather
than with the other compact views, next to the full-size sweep it is a small
version of.

---

## Frequency tuning steps

In spectrum focus (`e`), `[` and `]` change how far `←` / `→` move the radio:

**1 kHz · 5 kHz · 10 kHz · 25 kHz · 100 kHz · 500 kHz · 1 MHz · 5 MHz · 10 MHz**

The current step shows at the top of the spectrum panel. At 1 MHz you can walk
across a band quickly; at 1 kHz you can settle onto an exact channel. The step is
also what "near a marker" means for the `b` channel-bandwidth key, which looks
within four steps of the cursor.

---

## The baseband filter (HackRF)

The HackRF's analog front end includes a tunable baseband filter, and its
bandwidth is chosen automatically from your sample rate: roughly 2 MHz wide at
2 Msps, 10 MHz at 10 Msps, 20 MHz at the 20 Msps USB 2.0 ceiling. The **BB filter**
field in the RF Chain panel shows what's actually in use.

The trade is the usual one: a narrower filter means less noise reaching the ADC
but less spectrum captured, a wider one the reverse. There's no direct control, so
if you want a narrower filter, lower the sample rate with `s`.

**RTL-SDR has no programmable baseband filter**, and the panel says N/A rather
than inventing a number. The same goes for the Friis noise-figure total, which
needs per-stage gains an RTL dongle doesn't expose.

---

## Color depth

sdrtop detects your terminal's color support and adapts:

- **True color** (24-bit RGB): the waterfall gradients as designed.
- **256-color**: gradients downsampled to the palette cube. Very close.
- **16-color**: basic terminal colors. Everything stays readable, the waterfall
  gets blocky.

No configuration needed. If your colors look wrong over SSH, it's usually `TERM`,
and `TERM=xterm-256color` fixes most of it.

---

## Pictures in pixels

sdrtop draws with characters, because every terminal has those. Some terminals
can also draw pictures, one of two ways: **sixel**, which DEC came up with in the
eighties and nobody managed to kill, or **Kitty graphics**, which the kitty
terminal came up with and others took over. If yours is one of them, the
waterfall can use it: a column is a pixel instead of a whole character, and a row
is a quarter of one, so two carriers that were one fat stripe become two thin
ones, and the same height holds twice the history.

It is **off by default**. Switch it on in the menu under **Options › Display ›
Pictures**, and it stays on. The row goes round `off` and whichever of `sixel`
and `kitty` your terminal can draw. It is the same measurement drawn finer: same
rows, same levels, same colors, except that the scale is cut to 64 steps. The two
ways draw the same pixels.

sdrtop asks your terminal at the start which it can. If it can do neither, or
there is no answer, the row says so and you keep the characters. A config that
asks for the one your terminal lacks keeps the characters too, until you choose
again.

- **Sixel** I tried on **foot**, and it was tried on **WezTerm** too. By
  [Are We Sixel Yet](https://www.arewesixelyet.com/) it should work in xterm,
  Konsole, iTerm2 and Windows Terminal too.
- **Kitty graphics** was tried on **Ghostty** and **WezTerm**. kitty itself
  speaks it too, and has not been tried.

If you try one that hasn't been, tell me how it went.

- **Not inside tmux yet**, either way. For sixel, tmux says yes for the terminal
  around it without asking it, and drops the picture when text is written next
  to it.
- It redraws at most 30 times a second, less if your terminal is slow to take
  it, and 4 times a second over ssh, which I haven't tried.
- The waterfall under **BAND**, on Shortwave and Walkie-talkies, does the same
  with four times the history. **SOUND** isn't just drawn finer, it is measured
  finer: 160 bands instead of 32 and a column every 12.5 ms instead of 50, so a
  melody is a line and not a chessboard. On **Ham voice** the band and the loupe
  under it have twice the history each, and the seven waterfalls of **NOAA
  Weather Radio** draw the same stretch of time twice as finely.
- The **spectrum** and the **sweep** are pictures too, in all three draw styles,
  with the passband and the squelch line in them. They need one thing more: the
  color behind your terminal's text, or they would sit in a box of their own.
  sdrtop asks for it at the start. A terminal that won't tell keeps the
  characters there, and if you change its theme, restart sdrtop.
- So are the **Lab plots**: the I/Q constellation and histogram, the FT8
  frequency track, reach, noise floor and SNR against distance, a piconet's
  two traces, the dial of a Bluetooth clock, the image-rejection scope, the FM
  multiplex and the callback strip chart. They need that color too. The
  constellation's circle is now a circle in any font.
- The two **heatmaps** as well: Coexistence in the 2.4 GHz survey, and the Wi-Fi
  path against the kept picture. Both reach twice as far back in the same
  height.
- And the **maps**: the world on FT8, the aircraft map and the sky on ADS-B,
  the transmitters around you on NOAA Weather Radio, and the path to a Wi-Fi
  router. The coasts are as fine as my data has them, which is not very: Natural
  Earth at 1:110 million, so don't navigate by it. The aircraft point where they
  are really going instead of at the nearest of eight arrows. The names are still
  characters, on small patches of background, because that part a terminal does
  better than I do.

---

## What sdrtop deliberately doesn't do

- **No transmit, yet.** sdrtop only receives today. Transmitting is planned
  for later.
- **No calibrated power.** The dBm figures on the RF bench are modeled and
  relative, and the panel says so. A calibrated reading needs calibrated hardware.

---

## Known limitations

- **One radio per instance.** See above; run several instances.
- **No per-serial device pinning** for the native backends. `--device` picks a
  type, not a unit. Through SoapySDR you can be as specific as the driver lets
  you: `--device soapy=driver=airspy,serial=644064DC3639AF31`.
- **Sample rate ceilings are USB-bound.** USB 2.0 limits the HackRF to about
  20 Msps in practice, and an older hub or a long cable will lower that. If drops
  appear, the [timing bench](lab/timing.md#timing-bench--usb--timing-receiver-3) will tell you
  whether it's the bus or your CPU.
- **No in-app config editing.** The TOML is hand-edited. On the roadmap.

---

← [Back](README.md)
