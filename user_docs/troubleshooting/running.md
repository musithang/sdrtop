# Troubleshooting: While It Runs

← [Troubleshooting](../troubleshooting.md)

---

## The display isn't doing anything

### Spectrum and waterfall are frozen

1. **Press `Space`.** If RX isn't streaming, nothing moves. Every measurement
   panel also marks itself `[STALE]` in this state, which is the tell.
2. **Check gain.** A completely flat trace means gain is far too low (all noise
   floor) or far too high (everything slammed at the top). `↑` / `↓` to adjust.
   On a HackRF, LNA 24 / VGA 30 is a reasonable place to start over from.
3. **Check the health panels.** USB & timing (`Receiver 3`) shows drops, saturation and CPU.
   Non-zero drops mean USB or CPU can't keep up; high saturation means turn the
   gain down.

### The header says it started twice and sent no samples

The radio took the order to start, said it was streaming, and then sent nothing.
sdrtop waits three seconds, starts it once more, waits again and then stops
pretending. My HackRF did this to me once in some sixty starts and I never caught
it in the act again, so I can't tell you why. Press `Space` to try again. If it
keeps silent, unplug it, plug it back in and start sdrtop again.

### A key does nothing

1. **Focus keys only work when their panel is on screen.** `x` needs Signal quality,
   `d` needs Gain & noise, and so on. If the panel isn't in the current preset, the key
   is inert.
2. **`[` and `]` are the HackRF's VGA keys and nothing else.** An RTL-SDR has no
   VGA stage; use `a` for the tuner AGC instead. A device reached through
   SoapySDR may well have a second stage, but you reach it a different way: pick
   the stage with `,` / `.`, then use `↑` / `↓`.
3. **`a` does nothing on some SoapySDR devices.** sdrtop asks the driver whether
   there is an automatic gain mode and only offers the key if there is. Where
   there is not, the key says so in the log and the panels leave the row out
   rather than showing you an `OFF` you cannot change.
4. **You might be in a text-entry mode.** After `f`, `s` or `m`, keystrokes are
   letters rather than commands until you press `Enter` or `Esc`.

---

## Drops, USB errors and stuttering

### Samples are dropping

1. **Lower the sample rate.** `s`, then a smaller number. If you're at 20, try 5.
   This is the single most effective fix and usually the correct one.
2. **Check which end is at fault.** USB & timing (`Receiver 3`) answers this directly. If
   the **Interval Strip Chart** shows late arrivals clustered around something,
   your host is stalling. If they are punctual but the ring buffer still fills,
   the bus is the limit. On a SoapySDR device there is no lateness to see, so
   read the **occupancy** figure instead: near 100 % means the read loop has run
   out of slack, which is the same warning.
3. **Change the cable, port or hub.** Long cables and cheap hubs cause this
   constantly. Straight into the machine, short cable.
4. **Check CPU.** If sdrtop's own CPU is high on a modern multi-core machine,
   something else is competing. A lower sample rate also cuts the FFT cost.

### USB errors (zero-length transfers)

Nearly always physical: cable, port or hub, in that order of likelihood. The count
is coloured by *recent* rate rather than session total, so a single old glitch
doesn't stay red forever. A slowly climbing count during a capture is worth acting
on; one event on plug-in isn't.

### Stuttering at high sample rates

sdrtop redraws at about 30 fps. On a slow host at 20 Msps that's real work, mostly
FFT.

- Drop the sample rate. It cuts the FFT size and the CPU load together.
- Use a smaller preset. The compact views draw far less than a full lab bench.
  `Esc`, then **Lab › Compact**.
- Close the other things. Browsers are the usual culprit.

---

## Settings and the config file

### My settings vanished after I edited the config

If the file doesn't parse, sdrtop falls back to **all defaults** for the whole
file rather than guessing which line you meant, so one stray character looks like
total amnesia. The warning naming the problem is in `~/.config/sdrtop/sdrtop.log`.

The most common cause is a capitalised position name. `position = "top"` is
correct; `"Top"` fails to parse and takes the whole file with it.

### Settings aren't saved at all

When a save fails, sdrtop says so as it quits, naming the file:
`sdrtop: not all settings were saved: could not write ~/.config/sdrtop/config.tmp:
Permission denied`. The session still ends normally; only the settings are lost.

1. **Quit with `q`, not `Ctrl+C`.** Only a clean quit saves.
2. **Check the directory is writable:**
   ```sh
   ls -ld ~/.config/sdrtop/
   ```
   Owned by root? An earlier `sudo sdrtop` made it. Give it back:
   ```sh
   sudo chown -R "$USER" ~/.config/sdrtop
   ```
   The same goes for `sdrtop.log`: when it can't be opened, the in-app log says
   so, and library messages may show on screen until it can.
3. **Check you have disk space.** A full home partition makes the save fail.
   ```sh
   df -h ~/
   ```
4. **Observer mode never saves.** If another app held the radio, there was nothing
   real to save, so sdrtop deliberately leaves the file alone.

### Markers aren't persisting

Same rules: quit with `q`, and check the file:

```sh
grep -A2 spectrum_markers ~/.config/sdrtop/config.toml
```

You can also write them by hand; see
[Configuration](../config.md#spectrum-markers).

---

← [Troubleshooting](../troubleshooting.md)
