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
are optional at runtime. What [monasd](monasd.md) is for has a page of its own.

### Sound

sdrtop has sound by default: the Listen screen plays through your speakers.
On Linux, building that needs the ALSA headers, and the build stops with a
complaint about `alsa` if they are missing:

```sh
sudo apt install libasound2-dev pkg-config     # Debian, Ubuntu, Raspberry Pi OS
sudo dnf install alsa-lib-devel pkgconf        # Fedora
sudo pacman -S alsa-lib pkgconf                # Arch
```

PipeWire and PulseAudio both serve ALSA programs, so this is the right one
whatever your desktop runs. A Mac needs nothing.

If you don't want sound, or can't install the headers (a headless box, a
locked-down machine), build it silent:

```sh
cargo install sdrtop --locked --no-default-features
```

A silent sdrtop does everything else the same, and the Listen screen says the
build has no sound instead of playing it. monasd never plays sound, so it
needs no flag and no headers.

One quirk, so it doesn't surprise you: a plain `cargo install` builds with
Cargo's own release settings, because the project's live in the repository
and don't travel with the crate. The binary comes out just as fast, but
unstripped and about twice the size of the one in the release tarball. The
installer below asks for the stripped kind; by hand, the same is
`CARGO_PROFILE_RELEASE_STRIP=true cargo install sdrtop --locked`.

## The shorter way, if you don't want to think about it

```sh
curl -fsSL https://raw.githubusercontent.com/musithang/sdrtop/main/packaging/install.sh | sh

# Install the runtime for a HackRF
curl -fsSL https://raw.githubusercontent.com/musithang/sdrtop/main/packaging/install.sh | sh -s -- --hackrf

# ...and with SoapySDR, if you have an Airspy Mini, an RSP, a Pluto or a Lime
curl -fsSL https://raw.githubusercontent.com/musithang/sdrtop/main/packaging/install.sh | sh -s -- --soapy
```

The release binary has sound. When the installer has to compile instead, it
builds with sound if the ALSA headers are there, and silent with a warning
saying which package to install if they aren't.

The installer puts sdrtop into `/usr/local/bin`, and [monasd](monasd.md)
beside it: it is small next to the terminal, and the server is the program
people forget they wanted until they are standing next to one. Use `--prefix
~/.local` for a user-local install. It runs both binaries to check they work on
your machine. An incompatible architecture or libc triggers a source build
through `cargo install`, which compiles the shared engine once for both.
`--uninstall` takes both away again.

Runtime installation is opt-in. `--hackrf` adds libhackrf. `--rtlsdr` adds
librtlsdr. `--airspy` adds libairspy, for an Airspy R2. `--airspyhf` adds libairspyhf, for
an Airspy HF+ Discovery. `--soapy` adds SoapySDR
and its driver modules. `--sdrplay` installs nothing: SDRplay's API and its
service come from SDRplay's own installer, and this checks both are there and
running ([RSP1B](sdrplay.md#installing-the-api)). The PlutoSky R2 needs no
flag at all: sdrtop talks to the radio's own server. These flags can be
combined. A plain install of a runtime-loading release adds none of these libraries.
Missing or incompatible libraries disable only their respective backends.

Older releases can require native SDR development packages.
After a recognized native-link build failure, the installer adds those packages
and retries the same release once. It never switches to `main`.
Use `sh install.sh --git` to select `main` explicitly. See
[older-release build failures](troubleshooting.md#the-build-fails-looking-for-libhackrf).

Runtime package installation is best-effort. Check warnings for packages that
could not be installed. The runtime package lists fall back to development
packages on some distributions. Those packages include the runtime library.

The installer uses distribution packages for native SDR udev rules. It reports
device-access advice when `--hackrf`, `--rtlsdr`, `--airspy` or `--airspyhf` is selected. See
[troubleshooting](troubleshooting.md#permission-denied) for access problems.

Read it before you pipe it into a shell if you like:
[`packaging/install.sh`](https://github.com/musithang/sdrtop/blob/main/packaging/install.sh).

### Every flag it takes

```sh
sh install.sh --prefix ~/.local     # install under a directory, no root anywhere
sh install.sh --version v0.4.1      # a specific release instead of the latest
sh install.sh --from-source         # skip the prebuilt binary, always compile
sh install.sh --git                 # compile the main branch, live dangerously
sh install.sh --no-verify           # skip the checksum check (say why first)
sh install.sh --hackrf              # Install the HackRF runtime
sh install.sh --rtlsdr              # Install the RTL-SDR runtime
sh install.sh --airspy              # Install the Airspy R2 runtime
sh install.sh --airspyhf            # Install the Airspy HF+ Discovery runtime
sh install.sh --soapy               # add SoapySDR and its driver modules
sh install.sh --sdrplay             # check SDRplay's API and its service
sh install.sh --deps-only --rtlsdr   # Install only the selected runtime
sh install.sh --uninstall           # remove what a previous run installed
sh install.sh --help                # this list, from the script itself
```

Piped straight into a shell they go after `sh -s --`, the way `--soapy` does
higher up. `--help` is the authority here: the script prints its own flags, and
that list cannot drift out of date the way this page can.

`--deps-only` installs only the runtimes selected by `--hackrf`, `--rtlsdr`,
`--airspy`, `--airspyhf` and `--soapy` (and runs the `--sdrplay` check). It never installs sdrtop or build tools. Without a runtime flag
it exits with a usage error.

`--no-verify` earns a warning of its own. It turns off the checksum check on a
download, which is the one thing standing between you and a tarball that isn't
the one I published. It exists for people who have a reason and know they have
one. If you are reaching for it because the check failed,
[troubleshooting](troubleshooting.md#checksum-mismatch-or-could-not-download-sha256sums)
is the better door.

## On Arch, from the AUR

sdrtop is on the [AUR](https://aur.archlinux.org/packages?K=sdrtop), packaged
by [Ateles](https://aur.archlinux.org/account/Ateles). Thank you, I owe you a
beer.

```sh
yay -S sdrtop-bin    # the release tarball, nothing to compile
yay -S sdrtop        # the release tag, compiled on your machine
yay -S sdrtop-git    # the main branch, compiled, live dangerously
```

They conflict with each other, so it's one of the three. `paru` or a plain
`makepkg -si` works the same. `sdrtop-bin` is the tarball from the
[releases page](https://github.com/musithang/sdrtop/releases), with its checksum pinned in the PKGBUILD.
The other two compile with cargo, so expect the usual few minutes. All three
install the binary to `/usr/bin`, the man page, and these docs under
`/usr/share/doc`. Whether they carry [monasd](monasd.md) too is the packager's call, not
mine; until they do, `cargo install monasd --locked` puts it next to them.

The optional dependencies are `hackrf`, `rtl-sdr` and `soapysdr`. The Airspy
R2 needs `airspy`, which the packages don't list yet, and the HF+ Discovery
needs libairspyhf, which only the AUR has:

```sh
sudo pacman -S airspy        # Airspy R2, native
yay -S airspyhf-git          # Airspy HF+ Discovery, native
sudo pacman -S soapyrtlsdr soapyhackrf soapyairspy soapyplutosdr   # SoapySDR driver modules
```

An RSP needs `soapysdrplay3-git` from the AUR, plus SDRplay's own API.

The packages are Ateles's, so their bugs go on their AUR pages. A release
reaches them when the PKGBUILD is updated, not when I tag it. If you need a
release before that, the installer above or cargo below have it already.

Use one or the other, not both. The installer puts sdrtop in `/usr/local/bin`,
which comes before the package's `/usr/bin` on the PATH, so that copy runs
even after the package has moved on. `sh install.sh --uninstall` removes it.

Everything below is the same job done by hand.

## What you need

- **Host:** A Linux machine. A Mac works too, unofficially: see
  [macOS, unofficially](platforms.md#macos-unofficially).
- **Radio:** One of the [supported radios](hardware.md): a HackRF One, an
  RTL-SDR, an Airspy R2 or HF+ Discovery, an SDRplay RSP1B, a PlutoSky R2, a
  tinySA, or anything with a SoapySDR driver.
- **Source builds:** Rust 1.88+ and a C compiler/linker. Install Rust with
  [rustup](https://rustup.rs). Runtime-loading releases need no SDR development
  headers or pkg-config. Older releases can require both native development libraries.
- **Runtime:** Install only the library for the backend you use.

Build tools by distribution:

```sh
# Arch Linux / Manjaro
sudo pacman -S base-devel

# Debian / Ubuntu / Linux Mint / Pop!_OS
sudo apt install build-essential

# Fedora
sudo dnf install gcc

# openSUSE Tumbleweed / Leap
sudo zypper install gcc

# Void Linux
sudo xbps-install base-devel

# Gentoo
sudo emerge sys-devel/gcc

# NixOS: add to configuration.nix, or use a dev shell
nix-shell -p gcc
```

Install runtime packages separately for your radio:

| Distribution | HackRF | RTL-SDR | Airspy R2 | Airspy HF+ |
|---|---|---|---|---|
| Debian / Kali / Raspberry Pi OS | `libhackrf0` | `librtlsdr0` | `libairspy0` | `libairspyhf1` |
| Ubuntu / Mint / Pop!_OS | `libhackrf0` | `librtlsdr2` | `libairspy0` | `libairspyhf1` |
| Arch / Manjaro | `hackrf` | `rtl-sdr` | `airspy` | `airspyhf-git` (AUR) |
| Fedora | `hackrf` | `rtl-sdr` | `airspyone_host` | `airspyhf` |
| Void | `hackrf` | `rtl-sdr` | `libairspy` | `libairspyhf` |
| openSUSE | `libhackrf0` | `librtlsdr0` | `airspy` | `airspyhf` |
| Alpine | `hackrf-libs`, `hackrf-udev` | `librtlsdr`, `librtlsdr-udev` | `airspyone-host-libs` | `airspyhf-libs` |
| Gentoo | `net-wireless/hackrf` | `net-wireless/rtl-sdr` | `net-wireless/airspy` | `net-wireless/airspyhf` (GURU) |
| Nixpkgs | `hackrf` | `rtl-sdr` | `airspy` | `airspyhf` |

HackRF requires libhackrf 2023.01.1+ with all required symbols. RTL-SDR supports
`librtlsdr.so.0`, `librtlsdr.so.2` and `librtlsdr.so`. HackRF supports
`libhackrf.so.0` and `libhackrf.so`. The Airspy R2 supports `libairspy.so.0` and
`libairspy.so`. The HF+ Discovery supports `libairspyhf.so.0`,
`libairspyhf.so.1` and `libairspyhf.so`. See [host platforms](platforms.md)
for the runtime contract. Custom library locations must be on the dynamic
loader's search path, for example through `LD_LIBRARY_PATH`.

Rust, if you don't have it:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Distribution Rust packages are often too old. If the build stops with a complaint
about `lock file version 4`, that's what happened, and rustup is the fix.

---

## Install and run

Build and install sdrtop:

```sh
# From crates.io, straight onto your PATH (with sound; see "Sound" above)
cargo install sdrtop --locked

# Or from a clone, if you want to poke at the source
git clone https://github.com/musithang/sdrtop
cd sdrtop
cargo build --release
./target/release/sdrtop
```

`--locked` is worth the four extra characters: it builds with the exact
dependency versions the release was tested with, rather than whatever resolved
this morning.

That's it. sdrtop finds your radio automatically. If it doesn't, that's what the
[troubleshooting](troubleshooting.md) page is for, and we've all been there at
2 a.m.

---

## The prebuilt tarball, by hand

The [releases page](https://github.com/musithang/sdrtop/releases) carries one tarball per release, and the
installer fetches it for you. If you would rather do it yourself, or you are
putting sdrtop somewhere a script has no business going:

```sh
tar -xzf sdrtop-<version>-x86_64-unknown-linux-gnu.tar.gz
cd sdrtop-<version>-x86_64-unknown-linux-gnu
sha256sum -c <(grep sdrtop- ../SHA256SUMS)   # check it before you trust it
sudo install -Dm755 sdrtop /usr/local/bin/sdrtop
sudo install -Dm755 monasd /usr/local/bin/monasd   # if you want it too
```

The tarball needs x86_64 Linux with glibc 2.36+. Debian 12+ and Ubuntu 24.04+
meet that floor. Both Debian's `librtlsdr.so.0` and Ubuntu's `librtlsdr.so.2`
are supported at runtime. Neither library is needed to start sdrtop.
Raspberry Pi, musl-based systems and older glibc systems need a source build.

From 0.4.2 onward every release also carries a signed build provenance
attestation. The checksum only tells you the download arrived intact. This tells
you the file came out of this repository's release workflow and nowhere else:

```sh
gh attestation verify sdrtop-<version>-x86_64-unknown-linux-gnu.tar.gz --repo musithang/sdrtop
```

Worth thirty seconds. You are about to give this binary your USB bus.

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
