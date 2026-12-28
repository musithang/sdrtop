<p align="center">
  <img src="user_docs/pics/sdrtop_logo.png" alt="sdrtop logo" width="75">
</p>

<h1 align="center">sdrtop</h1>

<p align="center">
  <b>A bench instrument for software defined radios, living in your terminal.</b><br>
  <sub>Spectrum, waterfall, and the measurements a plot cannot give you.</sub>
</p>

<table>
<tr>
<td width="50%" align="center" valign="top">
<br><img src="user_docs/pics/sdrtop_logo.png" alt="" height="56"><br><br>
<b>sdrtop</b><br><b>the terminal</b><br><br>
Look at your radio.<br>Spectrum, waterfall, lab benches, and a kitchen radio I did not plan.<br><br>
<a href="#install">Install</a> · <a href="user_docs/README.md">Guide</a> · <a href="user_docs/keys.md">Keys</a><br><br>
</td>
<td width="50%" align="center" valign="top">
<br><picture><source media="(prefers-color-scheme: dark)" srcset="user_docs/pics/monas/monas-mark-on-dark-512.png"><img src="user_docs/pics/monas/monas-mark-on-light-512.png" alt="" height="56"></picture><br><br>
<b>Monas</b><br><b>the engine</b><br><br>
Build on your radio.<br>The same measurements over HTTP, no screen and no opinions about colours.<br><br>
<a href="monas/README.md">Meet Monas</a> · <a href="monas/README.md#try-it">Try it</a> · <a href="user_docs/api.md">API</a><br><br>
</td>
</tr>
</table>

<p align="center"><sub>One repository, two ways in. Every number in the left one comes from the right one.</sub></p>

<p align="center">
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/rust-1.88%2B-orange?logo=rust&logoColor=white" alt="Rust 1.88+"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue" alt="GPL-3.0-or-later"></a>
  <a href="user_docs/platforms.md"><img src="https://img.shields.io/badge/Linux-FCC624?logo=linux&logoColor=black" alt="Linux"></a>
  <a href="user_docs/platforms.md#macos-unofficially"><img src="https://img.shields.io/badge/macOS-unofficial-000000?logo=apple&logoColor=white" alt="macOS, unofficial"></a>
  <a href="monas/README.md"><img src="https://img.shields.io/badge/powered%20by-monas-0B0C0B?labelColor=232623&logo=data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjkgOSA0MiA0MiI+PGcgZmlsbD0ibm9uZSIgc3Ryb2tlPSIjRTZFMkQ2IiBzdHJva2Utd2lkdGg9IjQuNiIgc3Ryb2tlLWxpbmVjYXA9InNxdWFyZSI+PHBhdGggZD0iTTE4IDEzQTEyIDEyIDAgMCAwIDQyIDEzIi8+PGNpcmNsZSBjeD0iMzAiIGN5PSIzNiIgcj0iMTEiLz48cGF0aCBkPSJNNDMuNzkgMjUuMjNBMTcuNSAxNy41IDAgMCAxIDQzLjc5IDQ2Ljc3TTE2LjIxIDQ2Ljc3QTE3LjUgMTcuNSAwIDAgMSAxNi4yMSAyNS4yMyIvPjwvZz48Y2lyY2xlIGN4PSIzMCIgY3k9IjM2IiByPSIyLjgiIGZpbGw9IiNGRkI1NDciLz48L3N2Zz4K" alt="Powered by Monas"></a>
</p>

<p align="center">
  <a title="This tool is Tool of The Week on Terminal Trove, The $HOME of all things in the terminal" href="https://terminaltrove.com/"><img src="https://cdn.terminaltrove.com/media/badges/tool_of_the_week/png/terminal_trove_tool_of_the_week_green_on_dark_grey_bg.png" alt="Terminal Trove Tool of The Week" width="150" /></a>
</p>

<p align="center">
  <sub>This project is supported by</sub><br>
  <a href="https://airspy.com/"><b>Airspy</b></a> &nbsp;·&nbsp; <a href="https://www.sdrplay.com/"><b>SDRplay</b></a> &nbsp;·&nbsp; <a href="https://opensourcesdrlab.com/"><b>OpenSourceSDRLab</b></a>
</p>

<p align="center">
  <b>Tested on real hardware</b><br>
  <a href="user_docs/hackrf.md"><img src="https://img.shields.io/badge/HackRF%20One-brightgreen" alt="HackRF One"></a>
  <a href="user_docs/rtl-sdr.md"><img src="https://img.shields.io/badge/RTL--SDR-brightgreen" alt="RTL-SDR"></a>
  <a href="user_docs/airspy-r2.md"><img src="https://img.shields.io/badge/Airspy%20R2-brightgreen" alt="Airspy R2"></a>
  <a href="user_docs/airspy-hf.md"><img src="https://img.shields.io/badge/Airspy%20HF%2B%20Discovery-brightgreen" alt="Airspy HF+ Discovery"></a>
  <a href="user_docs/sdrplay.md"><img src="https://img.shields.io/badge/SDRplay%20RSP1B-brightgreen" alt="SDRplay RSP1B"></a>
  <a href="user_docs/plutosky-r2.md"><img src="https://img.shields.io/badge/PlutoSky%20R2-brightgreen" alt="PlutoSky R2"></a>
  <a href="user_docs/hackrf.md#portapack-h4m"><img src="https://img.shields.io/badge/PortaPack%20H4M-brightgreen" alt="PortaPack H4M"></a>
  <a href="user_docs/tinysa.md"><img src="https://img.shields.io/badge/tinySA%20Ultra-brightgreen" alt="tinySA Ultra"></a>
</p>

<p align="center">
  <b>Via SoapySDR</b> <img src="https://img.shields.io/badge/BETA-orange" alt="Beta"><br>
  <a href="user_docs/soapysdr.md"><img src="https://img.shields.io/badge/SoapySDR-0.8%20%7C%200.9-informational" alt="SoapySDR 0.8 | 0.9"></a>
  <a href="user_docs/soapysdr.md"><img src="https://img.shields.io/badge/Airspy%20Mini-lightgrey" alt="Airspy Mini"></a>
  <a href="user_docs/soapysdr.md"><img src="https://img.shields.io/badge/SDRplay%20RSP-lightgrey" alt="SDRplay RSP"></a>
  <a href="user_docs/soapysdr.md"><img src="https://img.shields.io/badge/PlutoSDR-lightgrey" alt="PlutoSDR"></a>
  <a href="user_docs/soapysdr.md"><img src="https://img.shields.io/badge/LimeSDR-lightgrey" alt="LimeSDR"></a>
  <a href="user_docs/soapysdr.md"><img src="https://img.shields.io/badge/bladeRF-lightgrey" alt="bladeRF"></a>
  <a href="user_docs/soapysdr.md"><img src="https://img.shields.io/badge/USRP-lightgrey" alt="USRP"></a>
  <br>
  <sub>Grey means <b>written from the API, not from owning one</b>. It should work. Nobody has told me either way yet, which is exactly as reassuring as it sounds. <a href="user_docs/soapysdr.md">The honest version</a>.</sub>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#supported-hardware">Hardware</a> ·
  <a href="user_docs/README.md">Full guide</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

**Hey there! This is my take on a terminal monitor for SDR hardware.** Raw, real-time diagnostics from your radio, with a spectrum, a waterfall and a set of bench instruments, in a tmux pane, an SSH session, or the postage-stamp screen of a cyberdeck. I set out to print a few numbers. There is now a Friis noise figure model in here. I'm not entirely sure how that happened.

Honestly, I made it for *you* ❤️. Beat on it, open issues, send ideas and pull requests. This is an open table, not my private garage.

https://github.com/user-attachments/assets/af278500-24ff-4d98-8129-b421fd513a49

<sub>It's a terminal app, so brace yourself for the visual spectacle of monospace text in color. The only special effects are honest dBFS numbers.</sub>

**Piconet follow** · classic Bluetooth<br>
<sub>One piconet, found by the access code at the start of every packet and read packet by packet. [How it works](user_docs/net-classic.md)</sub>

https://github.com/user-attachments/assets/a9c554c0-bb78-4ac9-9970-b569650d4d08

**RDS demodulation** · FM broadcast<br>
<sub>Station name, programme type and RadioText, read off the 57 kHz subcarrier. [How it works](user_docs/monas/demodulator.md#rds-in-two-halves)</sub>

https://github.com/user-attachments/assets/0586cbb9-a0e7-48e0-81b5-664c7c9cfd5a

---

## What it does

- **Spectrum and waterfall**, plus the Command Rail cockpit: frequency, S-meter, SNR, noise figure and saturation on live traces.
- **Four lab benches** for what a plot can't answer: quadrature, front-end staging, timing, and what *is* that signal. [Details](user_docs/lab.md)
- **Listen**: FM, walkie-talkies, shortwave, the ham bands, the airband and NOAA Weather Radio, each on a screen of its own, through your speakers. This is the kitchen radio. [Details](user_docs/listen.md)
- **A demodulator that reads radios**: FM deviation, pilot, stereo, CTCSS, AM depth, RDS. [Details](user_docs/monas/demodulator.md)
- **NET: the 2.4 GHz band, measured.** Bluetooth (BLE, LE Coded, classic) and Wi-Fi, decoded and held against the specification. Never transmits, never joins. [Details](user_docs/net.md)
- **IQ correction, band sweeps, SigMF recording, observer mode** for a radio another app holds, and every lab panel marked **[STALE]** the moment its data stops being live.
- **Research you can repeat**: measurements made with monasd and a radio on a desk, each with its recipe and its method, for research and education only. The first: [the flaw in the quartz](research/quartz/), Bluetooth LE devices placed by their crystal's error. [All of them](research/)
- **monasd, the same engine with no screen**: the radio in the attic, an HTTP API and a WebSocket to drive it and read every measurement the screen has, each with when it was taken and why it's missing when it is. It records SigMF, exports CSV, and when the radio goes away it waits for it to come back and writes down how long it was gone. [Details](user_docs/monas/monasd.md) · [The API](user_docs/api.md)

There are three names in here, sorry: **[Monas](monas/README.md)** is the engine (the radio, the receivers, the measurements), **sdrtop** is the terminal on top of it, and **monasd** is Monas with no screen. To look at a radio you need the second, to write a program for one the third, and the first comes along with either.

> Because the only thing worse than no data is confidently wrong data.

Everything else, every key and every config field, is in the **[full user guide](user_docs/README.md)**.

---

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/musithang/sdrtop/main/packaging/install.sh | sh
```

The installer takes the prebuilt binary, or compiles from source when that can't run on your machine, and puts [monasd](user_docs/monas/monasd.md) beside sdrtop while it's at it. Add your radio's runtime with `sh -s -- --hackrf`, `--rtlsdr`, `--airspy`, `--airspyhf` or `--soapy`; `--sdrplay` checks SDRplay's API and service. Piping a script into `sh` means running code you haven't read, so read it first: [`packaging/install.sh`](packaging/install.sh). I'd want to.

**On Arch**, from the [AUR](https://aur.archlinux.org/packages?K=sdrtop):

```sh
yay -S sdrtop-bin    # or sdrtop, or sdrtop-git
```

**With cargo**, anywhere with Rust 1.88+ and a C compiler:

```sh
cargo install sdrtop --locked
cargo install monasd --locked    # optional: the engine with no screen
```

sdrtop plays sound through your speakers out of the box. On Linux that needs the ALSA headers to build: `libasound2-dev` on Debian and Ubuntu, `alsa-lib-devel` on Fedora, `alsa-lib` on Arch. Don't want sound, or can't install them? `cargo install sdrtop --locked --no-default-features` builds a silent sdrtop that needs no library at all. No SDR library is needed to build either way; each radio's library is loaded at runtime, and a missing one disables only its own backend. Every flag, every distribution and the tarball by hand: **[Installing sdrtop](user_docs/install.md)**.

**First run:** sdrtop opens on its menu. `Enter` takes a layout, `Space` starts receiving, `Esc` brings the menu back, `q` quits and saves. Every key: [Keyboard shortcuts](user_docs/keys.md).

---

## Supported hardware

| Device | Status |
|---|---|
| [HackRF One](user_docs/hackrf.md), [PortaPack H4M](user_docs/hackrf.md#portapack-h4m) | ✅ Tested |
| [RTL-SDR](user_docs/rtl-sdr.md) | ✅ Tested |
| [Airspy R2](user_docs/airspy-r2.md) | ✅ Tested, [measured](user_docs/airspy-r2-measured.md) |
| [Airspy HF+ Discovery](user_docs/airspy-hf.md) | ✅ Tested, [measured](user_docs/airspy-hf-measured.md) |
| [SDRplay RSP1B](user_docs/sdrplay.md) | ✅ Tested, [measured](user_docs/sdrplay-measured.md) |
| [PlutoSky R2](user_docs/plutosky-r2.md) | ✅ Tested, [measured](user_docs/plutosky-r2-measured.md) |
| [tinySA / Ultra / Ultra+](user_docs/tinysa.md) | ✅ Spectrum (ZS405 tested) |
| [Anything with a SoapySDR driver](user_docs/soapysdr.md) | 🧪 Beta, written from the API |

Native support lands only after testing on a real radio. The RSP1B came from [SDRplay](https://www.sdrplay.com/), the R2 and the HF+ Discovery from [Airspy](https://airspy.com/), and the PlutoSky R2 from [OpenSourceSDRLab](https://opensourcesdrlab.com/). Thank you all. How the radios differ: **[Supported hardware](user_docs/hardware.md)**.

---

<details>
<summary>📡 <i>(pst… you scrolled this far, might as well)</i></summary>

<br>

```
                .
               /=\
          (    |#|    )
         ((    |#|    ))
        (((    |#|    )))
         ((    |#|    ))
          (    |#|    )
               |#|
              /|#|\
             / |#| \
            /  |#|  \
           /___|#|___\
          /    |#|    \
         '''''''''''''''
```

Yep, it's a radio tower. I'm a simple man, I see free time, I make ASCII art.

**73 de sdrtop**: ham-speak for "catch you later." 📻

</details>

---

**[Credits](CREDITS.md)** · **[Contributing](CONTRIBUTING.md)** · **[License](LICENSE)**: GPL-3.0-or-later
