# sdrtop User Guide

Welcome. This is the plain-language guide to using sdrtop. If you came for the
engine and not the screen, **[Monas](../monas/README.md)** has its own front
door, and its pages are [further down](#monas-the-engine).

> **Status:** spectrum, waterfall, the four lab benches, the sweep scanner, the
> compact field views, the pager, FT8, IQ recording and the NET section
> (Bluetooth and Wi-Fi, measured), with the HackRF One, the RTL-SDR, the Airspy
> R2, the Airspy HF+ Discovery, the SDRplay RSP1B, the PlutoSky R2 and the
> tinySA verified on hardware. Anything with a **SoapySDR** driver works too,
> written from the API rather than from owning the radio, which is a different kind of "supported"
> and [says so out loud](soapysdr.md). The [changelog](../CHANGELOG.md) has what
> changed lately.

**Contents:**
[Start here](#start-here) ·
[Spectrum and the Lab](#spectrum-and-the-lab) ·
[Listening](#listening) ·
[Signals and decoders](#signals-and-decoders) ·
[NET: the 2.4 GHz band](#net-the-24-ghz-band) ·
[Monas: the engine](#monas-the-engine) ·
[Recording](#recording) ·
[Hardware](#hardware) ·
[Making it yours](#making-it-yours) ·
[Help](#help)

---

## I want to...

| ...do this | Go here |
|---|---|
| Install sdrtop and get a picture on screen | [Getting started](getting-started.md) |
| Find a key I forgot | [Keyboard shortcuts](keys.md) |
| Know what a number on screen means | [What you see on screen](screens.md) |
| Know how sdrtop gets from samples to that number | [From the antenna to the screen](monas/signal-path.md) |
| Just hear something | [Listen](listen.md) |
| Set the gain properly | [Tips and tricks](tips-and-tricks.md) |
| Check whether my radio works with sdrtop | [Supported hardware](hardware.md) |
| Read my radio from a program, with no screen | [Monas](../monas/README.md) |
| Fix something that doesn't work | [Troubleshooting](troubleshooting.md) |

---

## Start here

| Page | What's in it |
|---|---|
| [Getting started](getting-started.md) | The two commands, and the first run |
| [Installing sdrtop](install.md) | Every flag, every distribution, the AUR, sound, and the tarball by hand |
| [Keyboard shortcuts](keys.md) | The keys that work everywhere, and which page has the rest |
| [What you see on screen](screens.md) | Every panel, explained |
| [The layouts](layouts.md) | All forty-six, by group, with their keys and preset names |

## Spectrum and the Lab

| Page | What's in it |
|---|---|
| [The Lab presets](lab.md) | The four benches, the banner they share, and how to use them in practice |
| [IQ balance](lab/iq.md) | `Receiver 1`: the constellation, the image, and correcting both |
| [Gain & noise](lab/gain-noise.md) | `Receiver 2`: the gain lineup, the ADC's bits, and the noise step |
| [USB & timing](lab/timing.md) | `Receiver 3`: whether your computer keeps up with the radio |
| [Signal quality](lab/signal.md) | `Receiver 4`: what that signal is, and what's inside it, RDS included |
| [Band sweep](lab/sweep.md) | `Sweep 1`: a band too wide to see at once |
| [Tips and tricks](tips-and-tricks.md) | Setting gain, pulling weak signals out of the noise, capture checklists |
| [Advanced features](advanced.md) | Multiple radios, observer mode, the session log, what sdrtop deliberately doesn't do |

## Listening

| Page | What's in it |
|---|---|
| [Listen](listen.md) | The kitchen radio: any frequency, FM, marine, CB, 2 m and 70 cm FM |
| [PMR446](listen/pmr446.md) | All sixteen channels watched at once, the sound following whoever talks |
| [Shortwave](listen/shortwave.md) | The broadcasting bands, station by station, heard or on the schedule |
| [NOAA Weather Radio](listen/noaa.md) | Seven channels at once, the map of the transmitters, the alerts |
| [Airband](listen/airband.md) | An airport's frequencies, and every over kept to play again |
| [Ham bands](listen/ham.md) | Voices on sideband, 160 m to 70 cm |
| [What happens to the sound](listen/sound.md) | Sideband, the notch, clicks, hiss and Morse |

## Signals and decoders

| Page | What's in it |
|---|---|
| [The pager](radio-pocsag.md) | POCSAG pages on a pager's own face, and the link each one came on |
| [FT8](radio-ft8.md) | The world's FT8 stations on a map around you, and the clock as the stations judge it |
| [The FT8 Lab](radio-ft8-lab.md) | One transmission tone by tone, the band's reach over the hour, your own station |
| [The sky](radio-adsb.md) | ADS-B: the aircraft overhead drawn where to look for them, and when each comes closest to you |
| [Castaway](radio-castaway.md) | Iridium: a radio that knows nothing works out where it is, and which way your window looks, from the satellites alone |

## NET: the 2.4 GHz band

Bluetooth and Wi-Fi, decoded and then measured like any other transmitter on
the bench. **[The NET section](net.md)** is the front door; start there.

| Page | What's in it |
|---|---|
| [Reading any NET screen](net-reading.md) | What every NET view shares; read it once and the rest get shorter |
| [What a NET number is worth](net-trust.md) | What each measurement is held against, and how far to trust it |
| [The band](net-band.md) | `Overview 1` and `2`: can this radio do the job, and what is in the band |
| [Taking the data away](net-export.md) | `o`: the files NET writes |

**Bluetooth**

| Page | What's in it |
|---|---|
| [Bluetooth Low Energy](net-le.md) | `Low Energy 1` and `2`: who is advertising, and each packet measured |
| [One LE link](net-le-connection.md) | `Low Energy 3`: one connection, followed from the sidelines |
| [Long-range devices](net-le-coded.md) | `Long range 1`: LE Coded |
| [Piconets nearby](net-classic.md) | `Classic 1`: the classic Bluetooth piconets around you |
| [Packets](net-classic-packets.md) | `Classic 2`: one piconet, packet by packet |
| [Both ends](net-classic-bench.md) | `Classic 3`: each device of a piconet on its own row |

**Wi-Fi**

| Page | What's in it |
|---|---|
| [Channel survey](net-wifi.md) | `Channel 1`: how much of each channel's time is taken |
| [Frames](net-wifi-frames.md) | `Channel 2`: one channel's traffic, frame by frame |
| [Airtime](net-wifi-airtime.md) | `Channel 3`: what a channel's time went on, second by second |

## Monas: the engine

Everything sdrtop measures is measured by **[Monas](../monas/README.md)**, the
engine underneath. It has a life without the terminal too, and a front page of
its own.

| Page | What's in it |
|---|---|
| [monasd](monas/monasd.md) | The engine with no screen: starting it, the token, the API, running it as a service |
| [The monasd API](api.md) | Every route, field, command and event, written from the code by a test |
| [From the antenna to the screen](monas/signal-path.md) | How a sample travels, what happens when one gets lost, and a nerd section with the threads |
| [The demodulator](monas/demodulator.md) | The signal chain behind the FM, RDS, CTCSS and AM readings, written from scratch in Rust |

## Recording

| Page | What's in it |
|---|---|
| [Recording the IQ stream](recording.md) | `Ctrl+R`, the SigMF files it writes, and how a recording says what it lost |
| [The sdrtop SigMF extension](sdrtop.sigmf-ext.md) | Every field sdrtop writes beyond SigMF's core, for tools that read them |

## Hardware

**[Supported hardware](hardware.md)** has every radio at a glance. Each one has a
page of its own:

| Radio | What's in it |
|---|---|
| [HackRF One and PortaPack H4M](hackrf.md) | The reference radio, every diagnostic |
| [RTL-SDR](rtl-sdr.md) | One tuner gain plus AGC, and a word on the clones |
| [Airspy R2](airspy-r2.md) | Measured gain tables, Airspy's curves, the tuner's ceiling |
| [Airspy HF+ Discovery](airspy-hf.md) | The radio that manages its own levels |
| [SDRplay RSP1B](sdrplay.md) | The radio behind a service, its measured gain and the mixer trap |
| [PlutoSky R2](plutosky-r2.md) | Its own server, the transmitter silenced, the gain as measured |
| [tinySA](tinysa.md) | Calibrated power traces, not IQ |
| [SoapySDR](soapysdr.md) | Everything else, and the honest version of what that means |
| [Host platforms](platforms.md) | Linux, the Raspberry Pi, macOS unofficially, and the libraries sdrtop loads |

### Measured on the bench

What sdrtop's bench found on the radio on my desk, with the charts: the
numbers behind what the screen shows.

| Radio | What was measured |
|---|---|
| [Airspy R2, measured](airspy-r2-measured.md) | Every register position of three stages, the LNA by frequency, the knob checked, the tuner's ceiling, timing, against SoapySDR |
| [Airspy HF+ Discovery, measured](airspy-hf-measured.md) | The digital AGC's hold, where it sits, clean not clipped, at every rate, the AGC switch, ATT and LNA, timing |
| [SDRplay RSP1B, measured](sdrplay-measured.md) | LNA states against SDRplay's table, the gain on screen, the mixer trap, image, notches, overload, sample depth, the service's delivery, against SoapySDR |
| [PlutoSky R2, measured](plutosky-r2-measured.md) | The idle transmitter, every gain step in three bands, the filter and image, the link, ten-minute timing, against SoapySDR |

## Making it yours

| Page | What's in it |
|---|---|
| [Configuration](config.md) | The config file, markers, the sweep band, and which program writes which block |
| [Layout presets](presets.md) | The built-in layouts, and writing your own |
| [Themes](themes.md) | The six palettes, per-field overrides, and writing your own |

## Help

| Page | What's in it |
|---|---|
| [Troubleshooting](troubleshooting.md) | When it doesn't work: find what you see in a table, go straight to the fix |
| [Changelog](../CHANGELOG.md) | What changed, version by version |

---

Each fact lives in exactly one of these pages, and the others link to it. If you
find the same thing explained two different ways, that's a bug in the docs, and
worth an issue as much as a bug in the code.
