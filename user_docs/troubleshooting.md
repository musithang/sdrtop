# Troubleshooting

← [Back](README.md)

---

## Start here: the log file

sdrtop owns the whole terminal while it runs, so there's nowhere on screen for an
error that arrives mid-session. Everything of that kind goes to:

```
~/.config/sdrtop/sdrtop.log
```

Config parse warnings, driver messages, and whatever the backend libraries feel
like saying (librtlsdr in particular is talkative: "Allocating zero-copy buffers",
"Found … tuner", "[R82XX] PLL not locked!"). If sdrtop did something strange and
told you nothing, read that file first. Ask me how I know. It's also the
single most useful thing to attach to a bug report.

The in-app log is a different thing: that's sdrtop talking to you about retunes,
gain changes and warnings, shown in the `log` panel and in the Command Rail's `L`
overlay.

---

## The radio isn't found

### "No SDR device found"

sdrtop prints this and exits before the TUI starts. Whatever the radio libraries
said while it looked is in [the log](#start-here-the-log-file), and the last line
of the message names the file.

1. **Check the cable and the port.** A surprising share of "dead" radios are dead
   cables. Try a different, short one, straight into the machine rather than
   through a hub.
2. **Check the kernel sees it at all:**
   ```sh
   lsusb
   ```
   You want a line naming your device: `Great Scott Gadgets HackRF One`, or for a
   dongle something like `Realtek Semiconductor Corp. RTL2838 DVB-T`. If nothing
   appears, the problem is below sdrtop, and no amount of software configuration
   will help.
3. **Check the runtime library.** Select `--device hackrf` or `--device rtlsdr`
   for a diagnostic naming the unavailable library. See below.
4. **Check device permissions.** See [Permission denied](#permission-denied).
5. **If something else already has it**, sdrtop enters observer mode rather than
   failing. See [Advanced Features](advanced.md#observer-mode-when-another-app-owns-the-radio).

### A native backend's library is unavailable

```sh
sdrtop --device hackrf
sdrtop --device rtlsdr
```

Explicit selection reports the library and candidate filename that failed.
A missing-symbol error names the symbol too.
Errors include runtime package names.
HackRF errors also state the libhackrf 2023.01.1+ requirement.
Automatic discovery skips unavailable backends quietly.
An empty automatic device list reports cached native failures in its error hint.
Explicit native selection reports failures for that backend only.
Explicit tinySA or SoapySDR selection produces no native-library diagnostics.

1. **Install the selected runtime.** Use `sh install.sh --deps-only --hackrf`,
   `--rtlsdr`, `--airspy` or `--airspyhf`. Distribution package names are in
   [Getting started](getting-started.md#what-you-need).
2. **Check the filename and search path.** HackRF tries `libhackrf.so.0` and
   `libhackrf.so`. RTL-SDR tries `librtlsdr.so.0`, `librtlsdr.so.2` and
   `librtlsdr.so`. The Airspy R2 tries `libairspy.so.0` and `libairspy.so`. The HF+ Discovery
   tries `libairspyhf.so.0`, `libairspyhf.so.1` and `libairspyhf.so`.
   Custom installations need a loader search path such as
   `LD_LIBRARY_PATH`. Installing headers alone does not make a runtime loadable.
3. **Upgrade an incompatible library.** HackRF needs libhackrf 2023.01.1+
   with `hackrf_board_rev_read`, `hackrf_usb_api_version_read` and the other
   required symbols. Firmware metadata read errors remain optional.
4. **Restart sdrtop.** Load results are cached for the process.
   Loaded handles remain open until process exit.

### A SoapySDR device doesn't appear

Everything else on this page assumes a radio sdrtop drives itself (a HackRF, an
RTL-SDR, an Airspy R2 or an HF+ Discovery). If you are here for an Airspy Mini, an RSP, a
Pluto or anything else reached through
[SoapySDR](soapysdr.md), the ladder is different and
it is short.

1. **Ask SoapySDR first.**
   ```sh
   SoapySDRUtil --find
   ```
   If your radio is not in that list, sdrtop has no chance and the problem is not
   in sdrtop. You are missing the driver module: `soapysdr-module-airspy`,
   `soapysdr-module-sdrplay`, and so on, or `soapysdr-module-all` if you would
   rather not think about it. On a Mac they are Homebrew formulae of their
   own: `brew install soapyrtlsdr`, `brew install soapyhackrf`.
2. **Check sdrtop loaded the library at all.** In
   `~/.config/sdrtop/sdrtop.log`, a line starting `SoapySDR:` means it tried and
   declined, and it says why. The likely one is an ABI mismatch: sdrtop reads
   SoapySDR **0.8** and **0.9** (whose C functions are 0.8's, checked against
   both releases' headers), and it refuses anything else rather than calling
   into a library whose functions have a different shape. That refusal is
   not caution, it is the difference between "no devices" and a crash.
3. **On a Mac, `symbol not found in flat namespace`.** If the log or the
   screen after quitting shows that for `_rtlsdr_...` or `_hackrf_...` while
   `SoapySDRUtil --find` sees the radio fine, your build is older than the fix:
   it opened librtlsdr and libhackrf in a way Homebrew's SoapyRTLSDR and
   SoapyHackRF modules could not see, so those modules never loaded. Update,
   and check [which build you are running](#which-build-am-i-actually-running).
4. **Your sound card is not a bug.** If `SoapySDRUtil --find` lists
   `driver = audio`, that is `soapysdr-module-audio` doing its job. sdrtop skips
   it by default. If you actually want it, `--device soapy=driver=audio`.
5. **Your HackRF, RTL-SDR, Airspy R2 or HF+ Discovery appears once, not
   twice.** Deliberate: the native backend wins. `--device soapy` forces the
   other path (an HF+ is refused there, its driver delivers `CF32`). An Airspy
   Mini stays on the SoapySDR path; see [Airspy R2](airspy-r2.md).
6. **Is the radio on another machine?** That is SoapyRemote, and it has its own
   short checklist in
   [Supported hardware](soapysdr.md#a-radio-on-another-machine-soapyremote).
7. **Still nothing?** Please [open an issue](https://github.com/musithang/sdrtop/issues) with the full
   `SoapySDRUtil --find` output and anything in the log starting `SoapySDR:`.
   That backend was written from the API rather than from owning the hardware, so
   your report is not a nuisance, it is the test.

### Permission denied

Almost always missing udev rules. The easy fix is to install your distribution's
package for the device, which ships the rules:

```sh
sudo pacman -S hackrf rtl-sdr        # Arch
sudo apt install hackrf rtl-sdr      # Debian / Ubuntu
sudo dnf install hackrf rtl-sdr      # Fedora
```

If you need to write a rule by hand, take the vendor and product IDs from your own
`lsusb` output rather than from a web page, since they vary by revision and clone.
For a line reading `Bus 001 Device 005: ID 0bda:2838 …`, the rule is:

```sh
# /etc/udev/rules.d/99-sdr.rules
SUBSYSTEM=="usb", ATTRS{idVendor}=="0bda", ATTRS{idProduct}=="2838", MODE="0666", GROUP="plugdev"
```

Then reload and replug:

```sh
sudo udevadm control --reload-rules
sudo udevadm trigger
```

Check you're in the group the rule names:

```sh
groups $USER | grep -q plugdev || sudo usermod -aG plugdev $USER
```

A group change needs a full logout to take effect, not just a new shell.

---

## RTL-SDR specifics

### The kernel stole your dongle

This is the most common RTL-SDR problem on Linux, and it looks exactly like a
broken device. An RTL2832-based dongle is, as far as Linux is concerned, a DVB-T
television tuner, so the kernel loads its TV driver and claims the hardware before
any SDR software gets a chance.

Symptom: the dongle shows up in `lsusb`, and `rtl_test` says "usb_claim_interface
error -6" or "Failed to open rtlsdr device".

Not this one: in observer mode the log can carry librtlsdr's "Kernel driver is
active, or device is claimed by second instance of librtlsdr" with this same
advice, on a Mac too. That is SoapySDR asking for a dongle another app is
holding while sdrtop looks for radios, and the other app is the answer, not the
kernel.

Fix: tell the kernel not to load that driver.

```sh
# /etc/modprobe.d/blacklist-rtl.conf
blacklist dvb_usb_rtl28xxu
blacklist rtl2832
blacklist rtl2830
blacklist rtl8xxxu
```

Then unload it for this session and replug the dongle:

```sh
sudo modprobe -r dvb_usb_rtl28xxu
```

If `modprobe -r` complains the module is in use, unplug the dongle first.

### Confirm the dongle works at all

Before blaming sdrtop, check the dongle against the reference tool:

```sh
rtl_test -t
```

That prints the tuner type (R820T, R828D, E4000) and the supported gain values. If
`rtl_test` can't open it either, the problem isn't sdrtop.

### Clones behave differently

The RTL clone market is a zoo, and no single person owns all of it. Different
tuners have different gain tables, different frequency ranges and different
quirks. If yours behaves oddly in a way `rtl_test` doesn't explain,
[open an issue](https://github.com/musithang/sdrtop/issues) with the tuner type and what you saw.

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
5. **Known bug: `v` and `t` are unreliable in USB & timing.** Two panels each claim
   these focus keys, and which one wins is decided randomly at startup. On some
   launches pressing `v` or `t` in the timing bench does nothing at all, even though the
   footer offers them. Restarting sdrtop reshuffles it. This is a bug and will be
   fixed; it isn't something you're doing wrong.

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

## Measurements that look wrong

### The demod says blocks were dropped

Believe it. The demodulator is fed through a small queue that discards blocks when
the machine can't keep up, and RDS and CTCSS both need an unbroken run of samples
to decode anything. Without that warning, a busy computer and a station with no
RDS look identical.

The fix is the same as for drops generally: lower the sample rate, or close
whatever else is using the CPU. The warning only appears while blocks are actually
being lost, so if it's gone, the problem is gone.

### RDS shows nothing

- **RDS needs a decent signal.** It rides about 20 dB below the programme audio,
  so a station that sounds perfect can still decode nothing.
- **Check the mode.** If the badge says `NFM` on a broadcast station, the
  classifier has been fooled by a wide span. Press `T` in demod focus to force
  WFM.
- **Check the channel.** If the panel warns "on DC spike", the demodulated channel
  is sitting on the radio's own LO leakage. Press `D` in IQ balance for the DC block,
  or walk the channel off centre with `←` / `→`.
- **Give it a moment.** `◌ DECODING` means bits are arriving and the name is a
  second or two away. `○ NO RDS` is the real "this station carries none".
- **Check `Groups`.** Two numbers means the total decoded here and the current
  unbroken run. A big total with a run of 1 means reception keeps breaking, which
  points at signal or CPU rather than at the station.

### Occupied bandwidth changed when I changed the sample rate

It does, and that's a known limitation rather than a glitch. A wider span means
coarser FFT bins and a different view of the carrier's skirts, so the same station
can measure 101.6 kHz at 2 Msps and 65.9 kHz at 5 Msps. Two readings are only
comparable at the same rate.

It also drags the modulation badge along, which is why a broadcast station on a
very wide span can classify as `NFM`. Force the demodulator with `T` rather than
trusting the badge. Full explanation in
[The Lab presets](lab/signal.md#about-occupied-bandwidth).

### The noise floor jumped when I changed the sample rate

Look at the **density** figure in dBFS/Hz beside it instead. The per-bin noise
floor rises with the bin width, so it genuinely changes with sample rate and
describes the analyser as much as the radio. The density divides that out and
reports the same receiver as the same receiver.

### DC offset or DC spike is high

Every radio has some DC offset from component tolerances. What makes it a problem
is how loud it is against your signal, which IQ Diagnostics shows: well under the
signal it is a small spike at the centre, within 10 dB of it it is the loudest
thing you are receiving. Either way, press `D` in IQ balance focus and it's subtracted
from the stream. Some sample rates also show less of it
than others, so `s` and a bit of experimenting is worth a try.

### IRR is low

Below 20 dB means quadrature imbalance is significant and mirror images will be
visible. Two things to try:

- **Press `C` in IQ balance focus** with a strong clean carrier on screen. That
  captures a quadrature correction and applies it, which is exactly what this is
  for. Watch the image drop on the Image-Rejection Scope.
- **Try another sample rate.** Some are better than others on the same hardware.

Beyond that, IRR is largely a property of the hardware. If you're just watching a
strong signal it doesn't matter much; for clean spectrum work, aim for 30 dB or
better.

---

## Settings and the config file

### My settings vanished after I edited the config

If the file doesn't parse, sdrtop falls back to **all defaults** for the whole
file rather than guessing which line you meant, so one stray character looks like
total amnesia. The warning naming the problem is in `~/.config/sdrtop/sdrtop.log`.

The most common cause is a capitalised position name. `position = "top"` is
correct; `"Top"` fails to parse and takes the whole file with it.

### My theme color overrides disappeared

Known bug. Only `theme.base` is written back on save, so per-field overrides like
`border_accent` are removed from the file the first time you quit with `q`. They
work correctly while sdrtop is running and load correctly every launch; they just
aren't preserved. Keep them in a config you don't quit-and-save over
(`--config`), or re-add them after a save. See
[Configuration](config.md#what-survives-a-save).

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
[Configuration](config.md#spectrum-markers).

---

## Installing

### "the prebuilt binary does not run on this system"

Not a failure. That's the installer doing its job.

The prebuilt tarball needs x86_64 Linux with glibc 2.36+. Raspberry Pi,
musl-based systems and older glibc systems need a source build. Ubuntu's
`librtlsdr.so.2` is supported through runtime loading. Neither libhackrf nor
librtlsdr is needed for startup.

The installer runs the binary to check compatibility. A failed check prints
`ldd` diagnostics and triggers a source build with `cargo install`.

### "checksum mismatch" or "could not download SHA256SUMS"

The installer refuses to unpack a download it can't verify, and that's on
purpose: an earlier version quietly skipped this check when the network hiccuped,
which is not a check at all.

Usually it's a transient network problem, so try again. If it keeps happening,
download the tarball and `SHA256SUMS` from the
[releases page](https://github.com/musithang/sdrtop/releases) by hand and compare them yourself. If they
genuinely disagree, please [open an issue](https://github.com/musithang/sdrtop/issues), because that should
never happen.

`--no-verify` exists and skips the check. Have a reason.

### "sha256sum is needed to verify the download"

Your system has no `sha256sum`. It's in `coreutils` on most distributions, and
in `busybox` on Alpine. Install it, or use `cargo install sdrtop --locked`,
which doesn't need it.

### `cargo install sdrtop` fails on libhackrf

Current source builds require no native SDR libraries or headers. Check the
version being installed. Older releases linked both libraries at build time.
See [The build fails looking for libhackrf](#the-build-fails-looking-for-libhackrf).

### Which build am I actually running?

```sh
sdrtop --version
```

From 0.4.2 onward that prints the commit too, like `sdrtop 0.4.2 (a1b2c3d)`. A
`-dirty` suffix means it was built from a tree with uncommitted changes. Worth
pasting into any issue you open, because "0.4.2" alone doesn't distinguish a
release from an `install.sh --git` build off `main`.

---

## Building

### The build fails with "lock file version 4"

Your `cargo` is too old. The lockfile needs cargo 1.78 or newer, and distribution
Rust packages are frequently behind. Install rustup:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Note that 1.78 only gets you past the *lockfile*. The code itself needs **1.88 or
newer**, so a toolchain in between clears this error and then fails on the source
with something like `no method named as_chunks found for slice`. If you see that,
the fix is the same command above: `rustup update stable`.

### The build fails looking for libhackrf

Current source builds need Rust 1.88+ and a C compiler/linker. They need no
libhackrf, librtlsdr, SDR development headers or pkg-config.

Older releases may still require both development libraries.
The installer recognizes sdrtop's missing-libhackrf `build.rs` panic and native
linker errors for missing `-lhackrf` or `-lrtlsdr`.
It installs the distribution's development packages and retries the same
release once. Unrelated build failures receive no retry.
On Debian or Ubuntu, the packages are `libhackrf-dev librtlsdr-dev pkg-config`.
Install these by hand if automatic package installation fails.

The installer from `main` may also select an older version through the latest
release URL. It checks downloaded binaries before installation. An old binary
with missing libraries triggers a source build of that same release.
Use `sh install.sh --git` to select `main` explicitly.
Git builds receive no legacy dependency retry.
A failed build or startup check leaves an existing installation unchanged.

For a runtime loading error, follow
[A native backend's library is unavailable](#a-native-backends-library-is-unavailable).

---

## Getting help

If none of this covered it:

1. **Check the [changelog](../CHANGELOG.md)** in case the behaviour changed recently.
2. **Collect the useful things:** `~/.config/sdrtop/sdrtop.log`, your device and
   tuner type, sample rate, host OS and CPU, and what you did to trigger it.
3. **[Open an issue](https://github.com/musithang/sdrtop/issues)** with all of that. A log file and a
   reproduction turn a guess into a fix.

← [Back](README.md)
