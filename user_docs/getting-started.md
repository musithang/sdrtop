# Getting Started

← [Back](README.md)

---

## The short way

If you already have Rust, this is the whole thing:

```sh
cargo install sdrtop --locked
cargo install monasd --locked    # the same engine with no screen, if you want it
```

sdrtop is on [crates.io](https://crates.io/crates/sdrtop), with the engine it
is built on beside it (the `monas` crates, published only so that this line can
work). Building needs Rust 1.88+ and a C compiler/linker. Native SDR libraries
are optional at runtime. What [monasd](monas/monasd.md) is for has a page of its own.

On Linux that builds in sound, and wants the ALSA headers for it. If the build
stops with a complaint about `alsa`, [this is what it is after](install.md#sound).

## The shorter way, if you don't want to think about it

```sh
curl -fsSL https://raw.githubusercontent.com/musithang/sdrtop/main/packaging/install.sh | sh

# Install the runtime for a HackRF
curl -fsSL https://raw.githubusercontent.com/musithang/sdrtop/main/packaging/install.sh | sh -s -- --hackrf

# ...and with SoapySDR, if you have an Airspy Mini, an RSP, a Pluto or a Lime
curl -fsSL https://raw.githubusercontent.com/musithang/sdrtop/main/packaging/install.sh | sh -s -- --soapy
```

That's it. Which runtime your radio wants, every flag the installer takes, the
AUR, the headers sound needs, and the tarball for people who trust nobody:
[Installing sdrtop](install.md).

---

## First run

If you have more than one radio connected, a **device selector** appears first,
listing every HackRF and RTL-SDR by type and serial. Use `↑` / `↓` (or `j` / `k`)
to pick one, then `Enter`. Skip it entirely with `--device hackrf` or
`--device rtlsdr`.

Then the **menu** opens, which is sdrtop's front door: a row of tiles (Radio,
Lab, Options, Keys, Quit) with a tree under each, opened a column at a time.

1. **`Enter`** goes into the Lab tree, where the cursor already stands on
   **Spectrum › Tuning desk**, the cockpit; `Enter` again opens it. From then on the menu opens with a
   **Resume** tile in front, so the first `Enter` of the day puts you back where
   you were.
2. **`Space`** to start receiving. The spectrum and waterfall come to life.
3. **`↑` / `↓`** to adjust gain if the signal looks too weak or too strong. That's
   the LNA on a HackRF, the tuner gain on an RTL-SDR, and the whole gain chain on
   anything reached through SoapySDR. A flat trace usually means gain is far off
   in one direction or the other.
4. **`Esc`** brings the menu back at any time. `K` jumps to the **Keys** tile,
   the full key reference without leaving the app.
5. **`q`** to quit. Your settings are saved automatically.

Once that works, the interesting part is the rest of the tree. Under Lab,
**Receiver** holds the four [measurement benches](lab.md), **Compact** shrinks
everything down for a small screen, and **Sweep** scans a whole band. The menu
itself is described in [What You See on Screen](screens.md#the-menu).

Numbers start again at `1` in every group, which is why the menu is a tree
rather than one long row of keys. This guide writes them as group then number,
so `Receiver 2` means "press `2` while you are in the Receiver group".

---

## Common startup options

```sh
# Start tuned to a specific frequency (in Hz)
sdrtop --frequency 92800000

# Start with specific gain settings, naming the stages your radio has
sdrtop --gain "LNA=24,VGA=30"

# Or give a total and let sdrtop place it, front stage first
sdrtop --gain 54

# Pin a backend when you have both a HackRF and an RTL-SDR plugged in
sdrtop --device rtlsdr

# Use a different color theme
sdrtop --theme nord

# Load a different config file
sdrtop --config ~/my-config.toml
```

`--config` is worth knowing about early: `q` saves your settings, so if you're
scripting sdrtop or experimenting with a layout, pointing it at a throwaway file
keeps your real config out of it.

---

## Where to go next

- **[Keyboard shortcuts](keys.md)**: every key, including the focus modes
- **[What you see on screen](screens.md)**: every panel, explained
- **[The Lab presets](lab.md)**: what the measurements mean
- **[Tips and Tricks](tips-and-tricks.md)**: setting gain, finding signals,
  surviving a long capture
