# The Layouts

← [Back](README.md)

---

The forty-nine built-in layouts, by group. The key is the number to press while
you are in that group, which is what the menu shows beside each name.

The menu calls each by its title rather than its preset name, so `command_rail`
reads as **Tuning desk** and `main` as **Classic screen**. The preset name is the
one you use in a [config file](presets.md); the title is only what it is called on
screen. No two views share a title, and none is called what its group is.

**Lab › Spectrum**

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Tuning desk | `command_rail` | The instrument rail + bonded spectrum/waterfall (the default) |
| `2` | Full spectrum | `spectrum` | Spectrum, with header and log |
| `3` | Full waterfall | `waterfall` | Waterfall, with header and log |
| `4` | Spectrum + waterfall | `spectrum_waterfall` | Both, bonded |
| `5` | Classic screen | `main` | Spectrum, waterfall, signal strip and log under a full header |

**Lab › Sweep**

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Band sweep | `lab_sweep` | Sweep scanner · signal metrics · sweep strip |
| `2` | Small sweep | `micro_sweep` | The same scan as a compact field view |

**Lab › Receiver**

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | IQ balance | `lab_iq` | IQ diagnostics · constellation · image scope |
| `2` | Gain & noise | `lab_rf` | RF diagnostics · level diagram · ADC loading |
| `3` | USB & timing | `lab_timing` | Timing diagnostics · interval strip chart · hardware vitals |
| `4` | Signal quality | `lab_signal` | Signal characterization · spectrum/waterfall · FM demod |

**Lab › Bluetooth › 2.4 GHz › Overview**

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Radio check | `net` | Band capability: what this radio can reach and receive |
| `2` | Bluetooth survey | `net_survey` | Occupancy over the coexistence heatmap, bonded · decode health |

**Lab › Bluetooth › 2.4 GHz › Low Energy**

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | LE devices | `net_census` | The census of transmitters, their clocks and the selected one's detail |
| `2` | Advertising | `net_ble` | BLE advertising packets · packet detail |
| `3` | One LE link | `net_connection` | One BLE connection, event by event |

**Lab › Bluetooth › 2.4 GHz › Classic**

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Piconets nearby | `net_bt` | Classic Bluetooth hops (where and when) · the piconet roster |
| `2` | Packets | `net_piconet` | One piconet's packets |
| `3` | Both ends | `net_bench` | Each end of one piconet, side by side |

**Lab › Bluetooth › 2.4 GHz › Long range**

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Long-range devices | `net_coded` | LE Coded advertising packets · packet detail |

**Lab › Wi-Fi › 2.4 GHz › Channel**

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Channel survey | `wifi_survey` | Thirteen columns, each channel's busy share beside its frames' airtime by format · least busy, or why none can be named yet |
| `2` | Frames | `wifi_frames` | A capture at a time: the river of its air · its frames in time order, with their format, signalling, gap, airtime, offset and SNR · frames a second by format, and the selected frame field by field |
| `3` | Airtime | `wifi_airtime` | A column a second, the busy share beside the frames' airtime by format · the ledger, a row a format and rate · the share of the time with its 1 sigma, and the rhythm of the gaps between frames |

**Lab › Wi-Fi › 2.4 GHz › Room**

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Paths | `wifi_paths` | The path from one router, tone by tone · how far each tone is from a picture kept earlier, a second a line · how much the path is changing now against noise alone, and over the last minute |

**Lab › FT8** ([the FT8 Lab](radio-ft8-lab.md))

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Signal | `lab_ft8_signal` | One transmission symbol by symbol: every tone's energy, the tone sent, the repairs and the margin · the frequency track · the power through the transmission · its numbers and the station's other transmissions |
| `2` | Band | `lab_ft8_band` | The hour's decodes by time and distance, with decodes a cycle, the noise under the band and the farthest station · room in the passband by 50 Hz slot · the bearings · SNR against distance · the hour in numbers |
| `3` | Receiver | `lab_ft8_receiver` | The clock as the hour's stations judge it · the decoder's funnel and effort · sensitivity against the half-decode line · the decoder's load · the radio under it |

**Lab › Compact**

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Essentials | `micro_main` | Where am I, what's the signal, is it healthy, what's the gain |
| `2` | Level at a glance | `micro_signal` | A large SNR bar, for aiming an antenna |
| `3` | Gain chain | `micro_gain` | The gain stages and the ADC, for setting gain fast |
| `4` | Link health | `micro_health` | Drops, saturation, buffer and CPU, for long unattended runs |

**Radio › Pagers › POCSAG** ([the pager](radio-pocsag.md))

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Pager | `radio_pocsag` | A POCSAG pager, as one looks: the page on its dot-matrix display, its address and what it took repairing, the buttons with their keys, the link along the bottom · every page received · the shown page as received, its physics and its decoding |

**Radio › Digital modes › FT8** ([FT8](radio-ft8.md))

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | World | `radio_ft8` | FT8 on a map of the world around you, every station where it said it was, the land lit by the sun · the minute's cycles and the clock as the stations heard judge it · the band as a river · the decodes cycle by cycle · the chosen station's card |

**Radio › Aircraft › ADS-B** ([the sky](radio-adsb.md))

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Sky | `radio_adsb` | The horizon unrolled, every aircraft where to look for it, the sun among them and the aerial's horizon as heard · north-up map with the airports · each aircraft's pass, heard and ahead, ordered by when it comes closest · the chosen aircraft's card |

**Radio › Satellites › Iridium** ([Castaway](radio-castaway.md))

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Castaway | `radio_castaway` | All the sky at once, every pass of an Iridium satellite a thread across it, bright where it was heard · where the radio is, worked out from the satellites alone · its crystal's error · which way the window looks, and how much is heard each way · the satellites overhead and the next to rise |
| `2` | Panorama | `radio_castaway_panorama` | The same sky unrolled, the window's way in the middle, and the same questions in a row under it |
| `3` | One satellite | `radio_castaway_satellite` | One satellite followed: its pass against what was foretold of it, its 48 beams, what it says to everybody, and when it comes again |

**Radio › Any frequency › Listen** ([Listen](listen.md))

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Kitchen radio | `listen` | The frequency in big digits, the mode and the station as its RDS names it · the dial over the spectrum and the waterfall · what you hear, drawn |

**Radio › FM broadcast**

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | The FM dial | `listen_fm` | The kitchen radio on 87.5 to 108 MHz: the arrows go station by station, and the dial names the ones RDS named |

**Radio › Aviation** ([its page](listen/airband.md))

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Airband | `listen_air` | An airport's frequencies watched at once: the one you hear · the desk of all of them · who talks, over by over · the session's overs, to play again · the band |

**Radio › Marine**

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | VHF channels | `listen_marine` | The kitchen radio on the maritime channels, opening on 16 |

**Radio › Weather radio** ([its page](listen/noaa.md))

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | NOAA Weather Radio | `listen_noaa` | For the United States: the channel you hear and the transmitter it likely is · all seven channels at once, each with its level, how it moved, its last hour and its waterfall · a map of the transmitters round you, on a terminal of 180 columns or more · the alerts heard on any channel, each with its message to play again, a warning in force on top |

**Radio › Shortwave** ([its page](listen/shortwave.md))

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Broadcasters | `listen_sw` | The broadcasting bands of your region · the station you hear · the clock · the band · the stations the EiBi schedule names, kept apart from what was heard |

**Radio › Ham bands** ([the voice screen](listen/ham.md))

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | Ham voice | `listen_ham` | The SSB phone segments, 160 m to 70 cm · the frequency you hear · the waterfall · the voices found on the band · the beacons that say which way it is open |
| `2` | 2 m FM | `listen_2m` | The kitchen radio on the 2 m simplex channels and repeaters, opening on your Region's calling frequency |
| `3` | 70 cm FM | `listen_70cm` | The same on 70 cm |

**Radio › Walkie-talkies** ([PMR446](listen/pmr446.md))

| Key | Title | Preset | What's in it |
|-----|-------|--------|--------------|
| `1` | PMR446 | `listen_pmr446` | All sixteen channels watched at once: the one you hear · each channel's activity · the band · the calls |
| `2` | LPD433 | `listen_lpd433` | The kitchen radio on 69 channels at 433 MHz |
| `3` | CB 27 MHz | `listen_cb` | The kitchen radio on the forty CEPT channels |

`p` steps to the next layout in whichever group you are in, and wraps at the
end. A fiftieth preset, `observer`, is marked hidden, so it has no group and no
key: sdrtop loads it by itself when [another app owns the
radio](screens.md#observer-mode).

`main` had no key at all until the groups arrived. The general views had four
digits between them and there were five of them, so one had to lose, and it lost
quietly: the docs said "`p` reaches it" and left it there. Groups give each
family its own nine digits, which is more than any of them needs.

A preset's *name* matters in one place: anything starting with `lab_` renders in
**instrument mode**. If you're writing your own layout, that and the other two
arrangements with behaviour attached are covered in
[Configuration](presets.md), along with how to give it a group and a number of
its own.

---

← [Back](README.md)
