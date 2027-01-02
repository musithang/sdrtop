# Changelog

All notable changes to sdrtop are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

**While the major version is 0, a minor bump may break the config file.** That
file is the user-visible compatibility contract: `~/.config/sdrtop/config.toml`
is rewritten on quit, and a version that changes its shape says so here under
*Changed*. Loading stays forgiving in both directions, so a missing or unknown
field falls back to a default rather than refusing to start.

## [Unreleased]

### Added

- The `monas-iridium` crate: it reads the ring calls of Iridium satellites, which satellite, which beam and where it is, and their broadcasts, which carry the time. Broadcasts are tried on made-up signals and on the bits of two real ones.
- Radio › Satellites › Iridium › Castaway: from the satellites' ring calls alone, where the radio is, how far off its crystal is, which way its antenna sees and what is in the way, beside a picture of the sky they crossed. No GPS and no orbit file. Places are tried on made-up signals and on a public recording; off the air it has read calls, not yet found a place. `v` unrolls the sky into a panorama, `k` keeps it and `c` compares it with one kept before, `u` makes the place your station. Calls too weak to read still count for the place and the sky. `Enter` follows one satellite: its pass against what was foretold of it, the beams it calls down, what it says, and when it comes again.
- Castaway: the time as the satellites tell it in their broadcasts, and how far off the computer's clock is by it, on the screen and in `GET /v1/castaway`. Tried on made-up signals only.
- monasd: `GET /v1/castaway` and `--mode radio_castaway`: from Iridium's ring calls alone, where the radio is, its crystal's error, which way its antenna sees and which satellites are overhead. Places are tried on made-up signals and on a public recording; off the air it has read calls, not yet found a place.
- monasd: `GET /v1/castaway/satellites/{number}`: one Iridium satellite: where it is, every call of its pass with all it says to everybody, what was foretold of the pass and how late it came, where its beams lie, and when it comes again.
- Pictures in pixels by the Kitty graphics protocol, for terminals that have it and no sixel. Options › Display › Pictures now goes round `off` and whichever of `sixel` and `kitty` the terminal can draw, and `[display] graphics` takes `kitty`. Tried on Ghostty and WezTerm; not inside tmux yet.

### Changed

- The user guide is in shorter pages, by menu and by symptom, and Monas, the engine, has a front page of its own.
- monasd: a test now holds each release's API to the one before it, so a field or a command no longer changes unannounced.
- monasd: the API reference describes what `GET /v1/recordings` returns, which it had only named.

## [0.8.6] - 2026-12-28

NOAA Weather Radio gets a screen of its own that watches all seven channels and reads the alerts on them, the pictures can be drawn in pixels on terminals that know sixel, and 2 m and 70 cm FM are back. Config files carry over unchanged; one optional setting is added, `graphics` in `[display]`.

### Added

- Lab › Wi-Fi › 2.4 GHz › Room › Paths: the radio path from one router to your antenna, read from its 802.11b beacons: whether it is changing now, the last minute of it, and how far each tone is from a picture kept earlier. `n` follows the next router, `k` keeps a new picture, `o` writes it to a file. A router that beacons in OFDM is not read yet.
- monasd: `GET /v1/net/wifi/paths` and `--mode wifi_paths`, with the router chosen by command.
- Radio › Ham bands: 2 m FM and 70 cm FM are back beside the SSB screen. They open on your IARU Region's frequency, from your position: 145.500 and 433.500 MHz in Region 1, 146.520 and 446.000 MHz in the Americas (#34).
- Radio › Weather radio: NOAA Weather Radio's seven channels measured at once, each with its level, its change in ten minutes, its last hour and a waterfall of 30 seconds, 10 minutes or an hour. It opens on the strongest channel and names the nearest transmitter on NOAA's list as the likely one. On a terminal of 180 columns or more a map shows them round you. Received live by @thejasonhowell (#35).
- Radio › Weather radio: alerts are read on all seven channels at once and listed, each with the message after it kept in memory to play again (`p`, or a click). A warning in force takes the top panel with the time it still holds; `Backspace` puts it aside. Tried on made-up signals and on NOAA's own sample; nobody has caught a live one with it yet (#35).
- monasd: `GET /v1/listen/noaa` and the `play_alert` command.
- The `monas-same` crate, the alert decoder on its own.
- The waterfall in pixels, on terminals that draw sixel: finer columns and twice the history on the same height. Off by default, under Options › Display › Pictures. Tried on foot; not inside tmux yet (#32).
- The same for the waterfall under BAND on Shortwave and Walkie-talkies, for SOUND on the Listen screens, and for the waterfalls on Ham voice and NOAA Weather Radio (#32).
- SOUND in pixels hears five times the bands and four times the columns it did, so a melody is a line and not a row of blocks.
- The spectrum and the sweep in pixels too, with the passband and the squelch line, where the terminal says what its background colour is.
- The Lab's plots in pixels too: the I/Q constellation and histogram, the FT8 frequency track, reach, noise floor and SNR against distance, a piconet's traces, the clock dial, the image-rejection scope, the FM multiplex and the callback strip chart (#32).
- The maps in pixels too: FT8, the ADS-B map and sky, the NOAA Weather Radio transmitters around you, and the path to a Wi-Fi router (#32).
- The two heatmaps in pixels too, twice as far back in the same height: Coexistence, and the Wi-Fi path against the kept picture (#32).

### Fixed

- Lab › Signal quality knows a broadcast station by itself: a strong one could read `NO SIGNAL` for as long as you looked, because its measured width kept crossing the line between narrow and broadcast FM.
- Lab › Signal quality gives its verdict on a weak station too: near 20 dB over the noise it could stay at `CARRIER HEARD` for good.
- Lab › Signal quality no longer blames a weak station for `ADJACENT SPLATTER` when the channels beside it hold only noise.
- A radio that starts and sends no samples is started once more after three seconds, and if that does not help the header says so. It read `RX` for as long as you left it, with `all vitals nominal` on the Lab's timing screen. monasd does the same.
- Closing the terminal, or a `kill`, stops the radio properly, puts a sweep back and closes a recording. Settings are not saved then, as with `Ctrl+C`.
- The Listen screen holds still while you tune: the big frequency keeps its number of digits on a band, so the mode, the meter and the station beside it no longer jump between 145.500 and 145.5125, or 99.9 and 100.0.
- A narrow sweep's scale has the decimals it needs: 89.6 to 90.5 MHz read 90, 90, 90 and now reads 89.60, 90.05, 90.50. The sweep line, the panel's title, the compact view and the log follow the same rule (#31).
- A radio that stops by itself, or does not start, says why in the header. On the screens without a log `Space` looked as if it did nothing.

## [0.8.5] - 2026-12-22

Aircraft: an ADS-B receiver of sdrtop's own at 1090 MHz, and a screen that draws the sky as you see it from where you stand, every aircraft where to look for it. It was tried on live traffic, and checked against dump1090 on a public recording and in simulation. Config files carry over unchanged.

### Added

- Radio › Aircraft › ADS-B: the aircraft overhead on the unrolled horizon, where to look for each from your station, with the sun and the aerial's horizon as heard; a north-up map with the nearby airports; each aircraft's pass, ordered by who comes closest next; and a card for the chosen one, every value with its age. It needs a radio that gives IQ samples, reaches 1090 MHz and offers 2.5 MS/s, and your position under Options › Station.
- The screen's keys: `↑` `↓` choose an aircraft, `←` `→` turn the sky 45°, `z` steps the map from 25 to 400 km; a click on an aircraft chooses it.
- The receiver reads DF17 frames: callsign, altitude, speed, course, climb and airborne position. A frame is kept only when its checksum is right, with no bit repaired, and an aircraft is listed from its second frame. Replies to a radar (with the squawk), DF18 and positions on the ground are not read.
- monasd: `GET /v1/adsb` and `--mode radio_adsb`.
- The `monas-adsb` crate, the decoder on its own. The ADS-B work started from @kajoty's 1090 MHz receiver (#22); its reference frame, its modulated test frame and its DC-leakage case carry on in the new receiver's tests.

## [0.8.4] - 2026-12-15

The airband and the ham bands get a screen of their own, with what was said kept to play again, and every mode of the receiver sounds cleaner: less hiss, no bursts over full scale, weak stations easier to follow. Config files carry over unchanged; two optional blocks are added, `[airband]` and `[ham]`.

### Added

- Radio › Aviation: the frequencies of the nearest airport with a controller from OurAirports watched at once, the sound following whoever talks, every frequency on one timeline, and every over of the session kept in memory to play again (`Shift+R`, `Esc` back to live). The airports within 250 km are offered towers first, closed fields never; the one chosen is kept in `[airband]`.
- The airband screen's `f` adds a frequency of your own to the airport's, for when OurAirports is behind; `Shift+Del` takes it off.
- Radio › Ham bands: one screen for sideband voice from 160 m to 10 m and the SSB segments of 2 m and 70 cm, with the band's voices found and listed, the beacons of the NCDXF network, the last two minutes kept to play back (`Shift+R`), a scan from voice to voice (`Shift+B`), and the band and where you listened on each kept in `[ham]`.
- monasd: `GET /v1/listen/airband`; the `airport`, `custom`, `play_over`, `play_back` and `live` commands.

### Changed

- AM, sync AM, LSB and USB bring the noise under a voice down 12 dB, a strong station and a carrier untouched; `n` switches it on the ham, shortwave and airband screens, fading over 50 ms with no gap in the sound, and `[NR]` shows while it works.
- AM, sync AM, LSB, USB and CW cut clicks out of the radio's whole stream before the channel filter; the ham screen shows the share cut.
- LSB and USB hold the noise between words at -26 dBFS from the channel's measured floor, hear 5 ms ahead so a word after silence does not burst in, and notch out a carrier held still in the passband for over a second; the ham screen names the notched carrier.
- LSB and USB stop the other sideband at least 60 dB down from 150 Hz past the carrier; the channel filter alone let it through at about 7 dB down beside the carrier, heard as mud under the voice.
- Sync AM sets its gain from the whole signal and not the carrier alone, so a selective fade that takes the carrier 30 dB down no longer brings the programme up 30 dB and clips it.
- AM and sync AM hold their gain for half a second when the signal dips, so a fade that takes the carrier out for a moment no longer brings the programme up meanwhile; an over that ends lets it go at once.
- Sync AM weighs its two sidebands against each other at every pitch and leaves out the side a neighbour spills onto: a station 5 kHz up, as loud as the one listened to, goes from 6 dB under the programme to over 30 under it; the shortwave screen's NOW says which side it leans on.
- AM and sync AM cut their sound under 30 Hz, so the carrier dipping in a fade is no longer heard as a thump that took twice the programme's headroom.
- LSB, USB and CW are 3 dB louder, so a voice is as loud on a sideband as on AM and FM.
- WFM narrows a weak station's stereo toward mono by the hiss it measures around the subcarrier: 16 dB less hiss at 10 dB over the noise, 9 dB less at 20, full stereo from about 30.
- NFM lowers the voice 6 dB an octave as land-mobile and amateur transmitters lift it, so a voice is heard flat instead of 20 dB brighter at 3 kHz than at 300 Hz, with 7 to 8 dB less hiss; the tone squelch's tone stays 64 dB under it.
- The Ham bands screen replaces 2 m FM and 70 cm FM.
- Radio › Aviation opens the airband screen in place of the Listen screen on the airband; the Listen screen still tunes anywhere on it with `f`.

### Fixed

- Sound louder than full scale is turned down, not cut off: an empty NFM channel with the squelch off had 44 % of its samples clipped and is now 10 dB quieter.
- The squelch opens with the first dot of Morse on CW, where it could miss the first 0.6 s, and the hiss after tuning in settles in a quarter of a second.
- WFM's de-emphasis follows its curve to the top of the sound, where it left 15 kHz 1.3 dB too bright.
- A focused panel's footer lights both brackets of the `[ ]` key, where it lit `[` and left `]` with the description (#30).
- AM and sync AM no longer crack when a station is tuned or comes up out of the noise: its first tenth of a second came out at hundreds of times full scale, at the gain the empty channel had left.
- Sync AM no longer thumps when its loop takes hold of the carrier, at half of full scale a second after every station was tuned.
- The squelch shuts on AM and FM 0.15 s after the carrier goes, where it let 0.3 s of the empty channel's noise through after every over, and over half a second with a tone squelch; a fading signal is still heard through.

## [0.8.3] - 2026-12-05

sdrtop listens now: a Listen screen with AM, FM, sideband and CW, sound to the speakers, UDP, TCP or a WAV file, a screen per band, PMR446 watched whole, and the shortwave broadcasters named from EiBi's schedule. Config files carry over unchanged; one optional block is added, `[shortwave]`.

### Added

- Radio › Listen: a receiver. AM, NFM, WFM in stereo, LSB, USB and CW, with squelch, volume, a step per mode and the RDS station names on the dial. `--listen wfm:92.8M` starts listening at launch.
- The bands under Radio open the Listen screen on their channels: FM broadcast, Aviation, Marine, Ham bands (2 m, 70 cm), Walkie-talkies (LPD433, CB).
- Sound to the speakers, over UDP as gqrx sends it, to a TCP client, and into a WAV file with a journal of what was listened to.
- Radio › Walkie-talkies › PMR446: all sixteen channels at once, who is talking and their code, the last 15 minutes, the conversations, a live waterfall. The sound follows whoever talks, or stays locked.
- Radio › Shortwave: the AM broadcasting bands of your ITU region, the stations named from the EiBi schedule, sync AM, UTC and your local time. The arrows or the mouse change station and band; the band is kept in `[shortwave]`.
- The mouse on the Tuning desk and the Listen screens: a click tunes, the wheel steps. `Ctrl+O` lets it go.
- monasd: `GET /v1/listen`, `GET /v1/listen/watch`, `GET /v1/listen/shortwave`, `POST /v1/listen/recording`, `POST /v1/listen/recording/stop`; the `listen`, `listen_off`, `squelch`, `volume`, `audio_sink`, `watch`, `follow` and `skip` commands.

### Changed

- sdrtop builds with sound by default. On Linux that needs the ALSA headers (`libasound2-dev`, `alsa-lib-devel` or `alsa-lib`); `--no-default-features` builds it silent.
- `POLICY.md`: rule eight no longer rules out audio or mouse input.

### Fixed

- The spectrum's noise floor leaves out the outer tenth of the span, where the anti-alias filter rolls off; on the HF+ it read up to 50 dB low.
- The waterfall keeps its rows where they were on the air when the radio retunes or the sample rate changes.
- The Lab's auto-gain key froze the app where a stage's gain in dB was not measured at the tuned frequency.

## [0.8.2] - 2026-11-28

monasd can log the 2.4 GHz band unattended, and has two new lab modes, `lab_doppler` and `lab_floor`, each with its own API route. Config files carry over unchanged; two optional blocks are added.

### Added

- `job = "occupancy"` in `[monasd]`: logs the 2.4 GHz band, one JSON line per MHz per minute, one file per UTC day (about 25 MB a day). Cells nobody looked at are `null`; blind stretches are `gap` lines with their reason. A full disk stops the log, not monasd.
- `lab_doppler` mode: a narrowband spectrogram of one to four carriers, with the differential between two of them. `GET /v1/doppler`, the `doppler` command, the `[doppler]` config block.
- `lab_floor` mode: a long exposure in fine bins (0.25 to 10 Hz), with the floor, its depth, the lines standing above it and the grids they fall on. `GET /v1/floor`, the `floor` and `floor_reset` commands, the `[floor]` config block.

## [0.8.1] - 2026-11-24

**monasd serves the measurements.**

In 0.8.0 monasd could drive a radio and say how it was doing; now it serves nearly everything the screen shows, each reading with when it was taken and why it's missing when it is, records SigMF, writes the CSV exports, and when the radio goes away it waits for it to come back and writes down how long it was gone. Every route, field, command and event is described in [`user_docs/api.md`](https://github.com/musithang/sdrtop/blob/main/user_docs/api.md), which a test writes from the code. Your config file carries over unchanged; monasd's `[monasd]` block gains a few optional keys. One thing in the API is renamed, and *Changed* says which, so no script finds out by itself.

### Added

- **The readings over the API.** `/v1/snapshot` holds the radio and its gain chain, the signal's figures, the I/Q front end, the pipeline's vitals, the recorder, the demodulator, the pager's and FT8's counts and the 2.4 GHz receivers. Lists and large readings have routes of their own: `/v1/spectrum`, `/v1/pager`, `/v1/ft8`, `/v1/net/band`, `/v1/net/census`, `/v1/net/ble`, `/v1/net/coded`, `/v1/net/bt`, `/v1/net/fer`, `/v1/net/wifi/survey`, `/v1/net/wifi/frames`, `/v1/net/wifi/airtime`, the lists taking `?since=N`. Every reading is a value or the reason it has none, never a bare zero, and every group says when it was read and whether it is stale. `/v1/provenance` gives the export header's fields.
- **SigMF recording over the API**: `POST /v1/recording` and `/v1/recording/stop`, `GET /v1/recordings` and each recording's metadata. No file name or path is ever taken from the network, and the samples stay on the machine.
- **Exports over the API**: `POST /v1/export` writes the current mode's CSV files, as the terminal's `o` does.
- **The radio comes back.** When the stream stops by itself, monasd looks for the same radio again (after 1, 2, 4, 8 and 16 seconds, then every 30), restores its settings, streams again, and sends the time it was gone as one `outage` event.
- **What is shown, as a setting.** The `addresses` and `pager` commands, and `addresses`, `pager_masked` and `pager_mine` in the config's `[monasd]` block, decide how much of what is heard monasd shows, from the first request.
- **`lab_signal`**, a mode that runs the demodulator headless.
- **The API reference**, `user_docs/api.md`, written from the source by a test and held to what is actually serialised.
- **A systemd unit**, `packaging/monasd.service`, in every tarball.
- **`--help` that helps**, for both programs: `-h` a screen, `--help` every flag in full with sdrtop's first keys and files and monasd's modes, routes, token, config block, examples and exit codes; the man pages carry the same sections. Every list in them is checked against the code.

### Changed

- **The engine's own sample loss is `monas` in the API**, not `sdrtop`, in `/v1/health`'s `lost_samples` and in the `gap` event. sdrtop is the terminal, which may not even be running. A script written against 0.8.0 reads the new key.
- Every file monasd or sdrtop writes names the program that wrote it: the CSV header's first line, a recording's `core:recorder`, and its annotations' `core:generator`.
- The README wears a "powered by Monas" badge, and no longer says early development.
- `POLICY.md` is the ten rules alone; the story they came out of is gone. The rules now say they bind every place a number leaves the engine, the API included, and that it is the terminal that takes no mouse input.

### Fixed

- The Hardware Vitals bench printed its dash as `--` on a stopped radio.
- The Lab's signal figures printed `NaN` where they now show a dash.
- An export header written outside NET and FT8 named a NET mode it was not in.
- On an SDRplay radio, the timing bench could show the size of the delivery before for a moment.
- An Airspy R2 or HF+ that fell off the USB bus kept its stream's whole context alive, on purpose, because the library's thread may still call back with it; that kept the intake thread and every worker of the run waiting for ever, six threads per outage in monasd. The library's thread is now handed a small go-between that holds the context weakly: the go-between stays, the context and the threads go.
- A recording's `core:description` said "recorded by sdrtop" whoever wrote it; it names the program now, as `core:recorder` does.
- A recording whose disk filled up left an empty `.sigmf-meta.tmp` beside it.

## [0.8.0] - 2026-11-20

**The PlutoSky R2 opens natively, and sdrtop's engine gets an identity of its own.**

The PlutoSky R2 from OpenSourceSDRLab now opens through sdrtop's own client for the radio's server: nothing to install, its gain in measured decibels, its transmitter kept silent. Your config file carries over unchanged.

### Meet Monas

<p align="center">
  <img src="https://github.com/user-attachments/assets/d0336f3b-b0a2-47ce-9197-85ce082bcb49" alt="Monas" width="320">
</p>

Monas is the engine sdrtop has always run on: the part that talks to the radio, runs the receivers and measures what they hear, with every number carrying where it came from, when it was taken, and what was lost while it was measured. Until now it lived inside the terminal. From this release it stands on its own, under its own name, and two programs are built on it: **sdrtop**, the terminal you know, and **monasd**, the same engine with no screen, driven over an HTTP API and a WebSocket. Nothing changes for you at the terminal; what changed is underneath, and it is what lets a radio run on a box with no screen at all.

monasd is early. It drives the radio and reports how it is doing, but does not yet serve the measurements themselves; that is the next piece of work.

### Added

- **PlutoSky R2, native.** Found on its USB network or over Ethernet, and opened with its transmitter silenced and read back, unless another program is using it. The gain is one control shown in measured dB (1,860 settings measured at 25 frequencies), the AD9361's AGC is on `A` in slow or fast attack, and 2.083, 3 and 4 Msps run over USB without losing a sample. The radio can be shared: another program's retune, rate, gain or transmission is read back every second and taken as the truth. It has its own page and a measured page with the bench's charts.
- **monasd**, the engine with no screen. `monasd --mode net_survey` computes what that view computes; five routes under `/v1` (health, radios, config, command, and an events WebSocket); loopback by default, a token required anywhere else, set in the config's new `[monasd]` block. The installer puts it beside sdrtop, every tarball carries it with its own man page, and `cargo install monasd --locked` builds it. See `user_docs/monasd.md`.
- **Measured pages** for the Airspy R2, the Airspy HF+ Discovery and the SDRplay RSP1B, beside the PlutoSky's.
- **From the antenna to the screen**, a page on how a sample travels through sdrtop, with a section for nerds.

### Changed

- **The source is a Cargo workspace.** The engine is published as `monas` and the `monas-*` crates, which are on crates.io only so that `cargo install sdrtop` and `cargo install monasd` can build; on their own they promise nothing. `cargo install sdrtop --locked` works as before, though a plain `cargo install` now builds with Cargo's own release settings: just as fast, but unstripped. The installer and the tarballs give the stripped binary.
- SoapyPlutoSDR's listings of a PlutoSky R2 are hidden, since it opens natively.

### Fixed

- Picking a PlutoSDR from SoapySDR's list opens the radio that line names. SoapyPlutoSDR lists one radio once over USB and once over the network, with no serial, and only the address tells the two apart.
- A SoapySDR gain control that keeps whole decibels is no longer taken for an on/off switch. The AD9361 behind SoapyPlutoSDR was.
- A gain below 0 dB reads as itself on the header and the micro view, not as 0.
- On a radio sdrtop reads from (SoapySDR, the PlutoSky R2), one late reply no longer shows on the timing bench as a sample clock hundreds of ppm off.
- The startup log names the setting the radio refused: a refused amplifier was logged as "VGA gain", a refused tuner AGC as "amp".

## [0.7.4] - 2026-11-14

**FT8 reads more than WSJT-X's deepest setting, and has a Lab of its own.**

On 22 minutes of a busy 20 m afternoon, the same samples given to both,
sdrtop read 1385 messages and WSJT-X 3.0.2 at its deepest setting 1365,
leaving out the ones WSJT-X guesses at, which sdrtop never does. It took
1.9 s a cycle where WSJT-X took 5, and under 10 MB where WSJT-X's decoder
takes 100. One recording and one band, so a measurement, not a verdict;
the decodes sdrtop alone made all name stations WSJT-X heard elsewhere in
the recording.

### Added

- **The FT8 Lab.** Three views in the Lab tile, `L` from World and back:
  **Signal** (one decode's tones symbol by symbol, its track in frequency
  and its power), **Band** (how far the band reaches and in which
  direction, SNR against distance, the hour) and **Receiver** (the clock
  as heard, the hour's sensitivity, what became of every candidate, the
  decoder's load, and what the radio was doing).
- **A transmission spliced from two messages decodes.** An operator who
  clicks a caller a second or two into a CQ sends the CQ's first symbols
  and the answer's rest; another station starting over a weak one does
  much the same. A candidate whose sync is plainly there is read again
  with its first, then its last, twelve symbols taken as unknown. The
  card says `start unread` or `end unread`.
- The FT8 CSV gains `margin_min_db`, `held`, `floor_db_hz` and `unread`,
  after the columns it had.

### Changed

- **The FT8 decoder is 2.4 times faster**, with exactly the decodes it
  gave before: 98 s down to 41 s for four minutes of 20 m on a 2015
  laptop.
- **It decodes more**, and the error correction's deepest search is held
  to what the received symbols say: on simulated signals one false
  message in 7 700 decodes instead of one in 900, and 2.6 % more true
  ones.

### Fixed

- **A station in Antarctica that was never there.** Live on 20 m the map
  drew `2U6YCW/R KX6AMS/R JB16` at 13 373 km: a Dutch station's CQ, read
  a fraction of a tone off its place where a neighbour 8 dB stronger
  pulled the search. A message found beside a much stronger one in the
  same pass now waits until the stronger one is taken out.
- **Recording while FT8 ran cut cycles**, 455 in 22 minutes on an HF+:
  the machine stalls for some tens of milliseconds as the disk catches
  up, and FT8's feed held only a few blocks. It holds 64 now; no break
  while recording.
- The FT8 hour's figures skip cycles that were not decoded, its marks
  stay in time order when a late cycle lands, and a cycle never read is
  marked `×` in the Band view's reach.

## [0.7.3] - 2026-11-08

**The RSP1B, driven natively.**

sdrtop now drives the RSP1B through SDRplay's own API, and everything
it shows was measured on the radio first, mostly on a cable
from a HackRF. The full story is on
[its page](https://github.com/musithang/sdrtop/blob/main/user_docs/sdrplay.md).

### Added

- **SDRplay RSP1B support.** Every rate from 62.5 kS/s to 10 Msps, every
  bench. The LNA is in dB, measured per band, because the radio does not
  quite match SDRplay's table. Sensitivity and Linearity curves on the
  knob, SDRplay's AGC, its DC/IQ correction and the AM/FM and DAB notches
  as switches in Options.
- **A known trap, kept out of.** In some LNA states more IF gain gives
  less signal. sdrtop never sets those combinations, in any band.
- **Timing through SDRplay's service.** The service hands samples over in
  bursts of up to 70 ms; the timing bench shows how long it held them
  instead of calling a healthy link broken.
- **Observer mode for an RSP1B** another program holds, and a word when
  SDRplay's service stops under a stream.
- **Every lost sample has a time.** The log says when, at most a line a
  second, the driver's part and sdrtop's apart.
- `install.sh --sdrplay` checks that SDRplay's API and service are there.

### Changed

- **Every library sdrtop is built on is at its latest**, the terminal UI
  included (ratatui 0.30). Nothing should look different, except that
  spectrum lines now land on the nearest dot, a hair more precisely.
- The config gains an `[sdrplay]` block for the RSP1B's switches. Older
  configs load as before.

### Fixed

- The menu opened on Wi-Fi when the last view was FT8. It opens on FT8.
- A sample rate reads with the places it needs: 2.048 Msps no longer
  shows as 2.0, and 62.5 kS/s as 0.062.
- When a radio library cannot be loaded, the message says why again
  (which file, which symbol), not just "dlopen failed".

## [0.7.2] - 2026-11-03

**FT8 heard stations no decoder can hear.**

A few evenings on 40 m put stations in the list at -29.8 dB, which is
below what information theory lets 77 bits through in 12.64 seconds,
for any decoder. The decodes were real; the figure was not. On a real
path the signal fades and its phase wanders, and the SNR was taken as
one coherent sum over the whole transmission, which a fading signal
partly cancels. Simulated paths fading at 2 Hz read 5 to 9 dB low.

### Fixed

- **FT8's SNR is the power that arrived.** It is measured half a symbol
  at a time against the tones that were sent, with the noise taken from
  the tones that were not and not from their neighbours. On simulated
  paths, steady or fading by up to 2 Hz, it is within half a dB of the
  truth; off the air it now runs about 1 dB below WSJT-X's for the same
  signals, not 3.
- **A weak FT8 signal beneath a fading strong one decodes.** The
  subtraction follows a fading signal's gain closely and a steady one's
  smoothly: under a strong signal fading at 2 Hz, 35 of 48 weak ones
  read instead of 4, and a steady crowded band is unchanged.
- The FT8 and pager views no longer keep a spectrum running that nothing
  on them shows (about a tenth of a core at 912 kS/s on a modest laptop).

### Added

- **Steady or fading.** The FT8 station card says which the path was,
  with the coherence that decides it, and the export carries it.

### Changed

- The FT8 export has a `coherence` column after `drift_hz`. A reader that
  goes by the header is unaffected; one that counts columns is not.
- Dependencies updated within their declared ranges.

## [0.7.1] - 2026-11-01

**Short waves, and the whole world on a map.**

The Airspy HF+ Discovery is the fourth radio sdrtop drives itself, and
the first one for the short waves. So the Radio tile got its second view,
and it is FT8: sdrtop's own decoder, no library, every station drawn on a
map of the world around you where it said it was, with the sun's light
on the land and the clock judged by the stations themselves. It was first
heard on 40 m one October evening, and then held against WSJT-X on the
same samples, which found two things to fix and one to be pleased about.

### Added

- **Native Airspy HF+ Discovery.** libairspyhf loaded at run time like
  the other native libraries, offered without `--device`. Its two bands
  and the gap between them, its seven rates (`S` lists them, the arrows
  step through), and ATT and LNA shown for what they are: digital gain
  after the converter, with the radio's own AGCs always at work and the
  bench judging the level against the AGC's hold at about -12 dBFS
  rather than clipping. The Options pane switches the library's own DSP
  off and on. Observer mode works for an HF+ another program holds.
  ([The HF+ Discovery](user_docs/airspy-hf.md))
- **FT8** (Radio › Digital modes › FT8 › World). sdrtop's own decoder,
  written from the protocol's definition: message unpacking, LDPC with
  ordered statistics, subtraction and three passes. Each decode measures
  its SNR, DT, tone with its spread and drift. On screen: the map, the
  minute's cycles with the clock as the stations judge it, the band as a
  river, the decodes cycle by cycle, and the chosen station's card.
  Opening it retunes nothing; `←` `→` step between the FT8 bands the radio
  reaches. ([FT8](user_docs/radio-ft8.md))
- **The map.** Azimuthal around your position, logarithmic or 1 500 to
  9 000 km, day, night and the grey line for the cycle being heard,
  stations coloured by how fresh they are and red if they called you,
  the best DX in the title. `m` focuses it: the arrows move from station
  to station across the map, `Enter` zooms on one, and switches turn the
  rays, grid, rings, sun and names on or off, set how far back it
  reaches, keep this band only, or draw the long way round.
- **Your station** under Options: latitude, longitude and call, kept in
  `[station]` across radios. The map is drawn around it and a message to
  your call is marked yours.
- **`o` on FT8** writes every decode to CSV: what it said, what it
  measured, where the sender said it is, and the clock verdict.
- **Arch, from the AUR.** `sdrtop`, `sdrtop-bin` and `sdrtop-git`, packaged
  by Ateles, are in the install docs, with the Airspy and SoapySDR packages
  their optional dependencies leave out.
  ([Getting started](user_docs/install.md#on-arch-from-the-aur))

### Changed

- **New config blocks**, all optional and written only once set:
  `[station]`, `[ft8]` and `[airspyhf]`. The front end boost is now kept
  per radio, by the radio's name, in `[radio.boost]`, so one radio's amp
  is never handed to the next; the single `amp_enabled` it replaces is
  no longer read, and every radio starts with its boost off once.
- Every view in the menu has a name for what it shows (Tuning desk, IQ
  balance, Gain & noise, Piconets nearby and so on). Preset ids are
  unchanged, so a saved layout still opens.
- The header's dial shows a gap between a radio's bands as a gap, named
  where it fits (`31–60M` on the HF+).
- Where the samples are turned off the LO, the I/Q balance says so
  instead of measuring a quadrature it cannot see.

### Fixed

- A sweep over a range the radio does not reach no longer sweeps its
  nearest edge 145 times and draws it as the range; it sweeps what the
  radio tunes and refuses a range with nothing left.
- Wideband noise is no longer read as a stereo pilot, and a band full of
  stations is no longer one "clean WFM signal".
- A stream restarted for a rate change no longer reads as a clock 9 000
  ppm slow.
- A rate under 1 Msps keeps its kilosamples (0.768, not 0.8).
- An attenuator's bar moves on the Command Rail, the RF chain and the
  compact views, and a negative gain reads negative.
- FT8, from the comparison with WSJT-X: a weak signal is read at the
  place every symbol agrees on, not only where the sync patterns put it
  (half of all signals now decode at about -21.2 dB instead of -20.4),
  and a steady carrier no longer decodes as an empty message.

## [0.7.0] - 2026-10-24

**A menu with doors, and a pager behind the first one.**

The menu had run out of room: a column of sections and a column of views,
and the number keys long since spoken for. It is tiles now, Radio, Lab,
Options, Keys and Quit, each with a tree behind it. And the Radio tile is
no longer a promise: its first view is a pager, drawn as one, with
sdrtop's own POCSAG decoder behind the display, and beside it, as
everywhere in sdrtop, how each page actually got there.

### Added

- **The pager** (Radio › Pagers › POCSAG › Pager). POCSAG at 512, 1200
  and 2400 baud, decoded by sdrtop itself from ITU-R M.584, no paging
  library. A pager face with a dot-matrix display, a NEW lamp and buttons
  with their keys; an inbox of every page; and a card with the physics of
  the page shown: the rate and its clock error, the shift against the
  standard, the level and decision SNR, preamble and sync, the bits
  repaired, the polarity, what decided numeric or text. Text is shown,
  and `m` masks it everywhere at once. `u` makes it your pager, only one
  address. `b` switches day and night, `l` steps the display's colour.
  Tested off the air with a PortaPack sending and an Airspy R2 receiving:
  numeric, text, tone only, functions A to D, both polarities.
  ([The pager](user_docs/radio-pocsag.md))
- **The menu, rebuilt.** Tiles across the top, Resume first when there is
  a view to go back to, and a tree under Radio and Lab that opens column
  by column, with a card that says what the view shows, where it listens
  against the radio's reach and what will open. A view the radio cannot
  do is listed in grey with the reason, instead of disappearing.
- **The Lab benches, redrawn.** The Gain-Staging Level Diagram is a
  staircase on the chain with the converter's window beside it; ADC
  Loading a ladder of bits. The IQ Constellation is square, so a circle
  is a circle, with an envelope profile beside it. IQ Diagnostics reads
  the DC against the signal rather than against full scale. Timing
  Diagnostics judges a late block against how much slack the radio's
  driver actually has.

### Changed

- **One new config block**, `[pager]` (the display's day or night and its
  colour), and nine optional theme keys for the pager's case and display
  (`pager_*`, `lcd_*`). An older config and an older theme load as before.
- The Image-Rejection Scope gives no figure for a signal running across
  the LO, whose mirror is its own other half (a station at the centre
  read as 3.6 dB of image rejection), and says when its figure is only a
  lower bound.

## [0.6.9] - 2026-10-23

**A Mac, an Airspy R2, and where a channel's time goes.**

sdrtop runs on macOS now, properly: built and tested on every change on
GitHub's Apple Silicon machines, released as a tarball for Apple Silicon
and Intel, installed by the same one-liner, and proved on a real Mac with
a real RTL-SDR by the person who asked for it (#25). The Airspy R2 is the
third radio sdrtop drives itself, with its gain measured on the bench
rather than read off a box. And Wi-Fi gets an Airtime view, a channel's
time second by second and what it went on.

### Added

- **macOS.** The radio libraries are found where Homebrew and MacPorts
  put them, SoapySDR and its driver modules load (0.8 or 0.9), observer
  mode names the app holding the radio from macOS's own device registry,
  a tinySA is found on its `/dev/cu.usbmodem*` port, and the app's own
  CPU and memory read there too. Release tarballs for Apple Silicon and
  Intel, checked to link only system libraries and signed ad hoc;
  `install.sh` takes the right one and installs the libraries through
  Homebrew. Built and tested on every change; radios tested by the people
  who run it. ([macOS, unofficially](user_docs/platforms.md#macos-unofficially))
- **Native Airspy R2.** libairspy is loaded at run time like the other
  native libraries; the R2 is offered natively by default, ahead of
  SoapyAirspy's listing of the same radio. Its three gain stages are
  tables measured on the bench, shown in dB only in the band they were
  measured in. The gain knob walks libairspy's own Linearity and
  Sensitivity curves (`LIN 11/21` in the header), `[A]` switches the
  tuner AGC and every gain reading then says AGC. The Options pane has
  the bias tee (off at every start, never saved) and 12-bit packing.
  Observer mode works for an R2 another program holds. An Airspy Mini
  stays with SoapySDR unless `--device airspy` asks for it.
  ([Airspy R2](user_docs/airspy-r2.md))
- **Wi-Fi's Airtime view** (`Channel 3` under Wi-Fi). A column a second
  of one channel's time, the energy's bar beside the frames' stacked by
  format; a ledger of each format and rate's share of the time; a card
  with the share over 20 s, its spread, and the rhythm of the gaps
  between frames. ([Airtime](user_docs/net-wifi-airtime.md))
- The timing bench says whose loss it was: what the driver reported (a
  libairspy queue, a HackRF short transfer, a SoapySDR overflow) apart
  from what sdrtop's intake had no room for. Its bus line counts the
  bytes that crossed the link, so a packed R2 carries 3 for every 4
  delivered; a SoapySDR device whose wire is unknown says Delivered.
- The R2's real ceiling is its tuner, which clips at about −3 dBFS
  before the converter's own rails, where the clip counter cannot see it.
  Headroom, the staging verdicts, auto-gain and the ADC bench are judged
  against it.
- The Gain-Staging Level Diagram draws its measured half on a radio with
  no noise figures (the signal walked back through each stage's gain,
  the floor, the ceiling) instead of an empty panel.

### Changed

- **Two new config fields**, both optional: `[radio] gain_mode` (the
  gain curve, by name) and `[airspy] packing`. An older config loads as
  before.
- Every gain key, the reset and auto-gain set a stage by its exact
  value. A measured table is walked entry by entry instead of sticking
  on a rounded step.
- Auto-gain and auto-track walk the gain curve when one is selected,
  and refuse outside the band a stage was measured in or while the AGC
  is on, rather than maxing the LNA.
- The gain lineup's levels are dBFS at the converter, not uncalibrated
  dBm.
- A config or log that cannot be written names the file, and quitting
  with settings that could not be saved warns and exits normally.
- What the radio libraries print while sdrtop looks for radios goes to
  the log, not the terminal.

### Fixed

- The RF bench's marker bar showed a sample peak minus a spectral ratio
  as NOISE, which read 52 dB off the real floor. It now shows the noise
  floor the FFT measured, with the bandwidth it was measured in.
- An RTL-SDR on tuner AGC showed its last manual gain; it says AGC.
- Observer mode opens on its own screen instead of behind the menu, its
  panel names itself once, and the Connected time was a thousand times
  too long on Linux.
- An observed RTL-SDR on a Mac was introduced as a HackRF.
- A terminal shorter than a view's top and bottom panels no longer
  crashes.
- The NET band line never names a channel beside another tuning's
  frequency; the Connection view surveys the three advertising channels
  like the other LE views.
- The gain lineup rounds a stage's gain as the rest of the screen does
  (16.74 dB was +16 beside a +17).

## [0.6.8] - 2026-10-16

**What is on a Wi-Fi channel, frame by frame.**

The survey says how busy a channel is. The new Frames view sits on one
channel and shows what is actually on it: each frame, what kind it is,
how long it took and the gaps between them. A busy channel is far too
fast to read as it streams past, so the view takes captures the way an
oscilloscope does and holds each one still. And every NET view stops
computing a spectrum nobody looks at, which on a small machine gives the
receivers back a whole core.

### Added

- **Wi-Fi's Frames view** (`Channel 2` under Wi-Fi in the menu). Each
  capture is a short window of air, held on screen until the next one a
  second later. The river draws it as lanes of frames, coloured by format,
  as wide as their airtime and as tall as their SNR, at three scales (`z`):
  1 ms a cell for the load, 40 µs for the exchanges, 4 µs for one frame.
  The list under it reads the capture in time order: format, rate, length,
  the gap before each frame, its airtime, offset and SNR. The card gives
  the channel's frames a second by format and the selected frame field by
  field, its symbol clock and its channel across the 52 tones, or (`d`)
  the account of every preamble found. ([Frames](user_docs/net-wifi-frames.md))
- **A trigger** (`t`): any frame, or one kind (a format, 802.11b, another
  channel's, an unreadable one), placed a tenth of the way into the
  capture. `↑↓` select a frame and hold the capture there; `H` and `End`
  let it run again; `+` `-` set the holdoff.
- An 802.11b frame's SNR, read from how well its SYNC matches the Barker
  code.
- On a narrow screen the card gives way, its reading moves into the
  river's title, and `Enter` opens the selected frame in the list's place.

### Changed

- **No NET view computes a spectrum any more.** Nothing there shows one,
  and at the 20 Msps the Wi-Fi views run it took a whole core. On the
  test laptop the Wi-Fi survey's feed went from breaking hundreds of times
  in twenty seconds to a handful.
- The Frames view replaces the stand-in that held `Channel 2`.

### Fixed

- Another channel's 802.11b frame showed its offset with the whole
  channel shift in it (`-5026 kHz`); it is now against its own centre.
- The trends no longer repeat the last spectrum reading while no spectrum
  is being computed: they leave a gap.

## [0.6.7] - 2026-10-15

**A steadier screen, and a first look at Wi-Fi.**

Watching sdrtop run on somebody else's terminal in a video made it plain:
on anything that comes and goes, a walkie-talkie, a digital burst, Wi-Fi,
the panels flickered and jumped about. The meters now move the way real
meters do and the panels keep their shape. And Wi-Fi has its first view,
a survey of which channel is busy and which is quiet.

### Added

- **Wi-Fi's channel survey** (`Channel 1` under Wi-Fi in the menu). It
  visits channels 1 to 13 in turn, half a second each, and shows how much
  of the time each is busy and how much of that is Wi-Fi frames, by format
  (802.11b, a/g, n, ac, ax, be). A card names the least busy channel once
  the measurements can tell it apart from the rest, and says so plainly
  when they cannot yet. It needs a radio that samples 20 Msps, such as a
  HackRF. ([Survey](user_docs/net-wifi.md))
- `Channel 2` stands in for the coming Frames view: the latest frame read
  on the channel, and an account of every preamble found.

### Changed

- **The S-meter moves like a meter.** Up at once, down slowly, the true
  peak held for a second, and the digits change four times a second so
  they can be read.
- **Lab Signal holds still on bursty signals.** Numbers change four times
  a second. Every panel keeps the same rows with or without a reading, so
  nothing jumps up and down the screen. Between bursts the last reading
  stays and says how long it has been held, the adjacent-channel bars sink
  back gently instead of vanishing, and the modulation badge no longer
  flips with every burst. The MPX trace is smoothed.

### Fixed

- **The gap between bursts is no longer measured as the signal.** The
  adjacent-channel ratio, occupied bandwidth and verdict were read from
  noise in every gap, which turned the bars red and the verdict to
  `NO SIGNAL` and back several times a second.
- Channel power, which the S-meter and Lab Signal both show, is now one
  reading in both places.

## [0.6.6] - 2026-10-10

**What two classic devices say to set up a link, read out.**

Before two Bluetooth devices exchange a note of music, their link managers
agree what each supports, which Core version it was built to, how to pair
and whether to encrypt. Those messages are now read off the air and shown
by name, with their parameters in plain words. The NET guide is rewritten
as one page per view, and the Classic roster stops jumping around.

### Added

- **The link manager's messages on Classic 2.** A DM1 packet whose CRC
  passes and whose payload carries a link manager message is read by its
  name from the Core (`features_res`, `encryption_key_size_req`,
  `version_res`) with its parameters in words where the Core gives them a
  meaning, in a new `LMP` column. `M:` or `S:` says who began the exchange,
  which is not always who sent the packet. A message seen going the way the
  Core forbids is flagged. Keys and random numbers are named, never shown.
  Only messages sent before a link encrypts can be read, so they mostly
  appear while a device connects: switch the headphones off and on to see
  them. ([Classic 2](user_docs/net-classic-packets.md#the-link-managers-messages))
- **`l` keeps them.** A busy link pushes these messages out of the packet
  list in seconds; each piconet keeps its last 256 apart, and `l` on
  Classic 2 shows only them, with a line saying what the link has done
  since the last one.
- **Classic 1 counts them**: a new `LMP` row in HEADERS, `8 messages · last
  encryption_key_size_req, 12 s ago`, or `none read`.
- **The other end's maker and Core version**, named from the Bluetooth
  SIG's own lists (`Core 5.3`, the company by name), or left as a number
  where the list does not have it. The lists are a dated snapshot, credited
  in `CREDITS.md`.
- **Classic 1's roster can be sorted.** `S` orders it by the next column,
  `R` reverses, as on the Census, and the title says what it is sorted by.

### Changed

- **Classic 1's roster is ordered by LAP until you sort it**, instead of
  by when each piconet was last heard, so the row you are reaching for no
  longer moves away as its piconet speaks. The hop lanes and the `← →`
  steps on Classic 2 and 3 follow the same order.
- **The NET guide is one page per view.** `user_docs/net.md` is now a short
  hub, with ten pages beside it (`net-classic.md`, `net-le.md` and so on),
  each rewritten with tables and small diagrams. A bookmark to a section of
  the old page lands on the hub.

### Internal

- The SIG's assigned numbers (companies, services, Core versions) are one
  snapshot shared by the BLE and classic code, refreshed by
  `packaging/update-sig.sh`.
- A code comment that points into the development plans fails the build.

## [0.6.5] - 2026-10-09

**One scale for SNR, and the long range given back.**

Two fixes that change what NET hears and what it says it heard. The SNR of
LE 1M and LE Coded is read the same way, as power over the noise, and no
longer reads a packet low because of where it sits. And the radio's own DC
offset, which sat under every advertising packet and cost LE Coded its
range, is taken off before any receiver sees a sample.

### Fixed

- **LE Coded hears as far as it should, and LE 1M hears more.** A packet
  at the tuned frequency, as every advertising packet is in LOCK, shares
  0 Hz with the radio's own DC offset. No NET receiver took that offset
  off; where it was stronger than the packet, the frequency the receivers
  read fell apart. On the air, a phone advertising on LE Coded from
  another room was heard in none of 77 advertisements. The offset is now
  measured from the stream's quiet stretches and taken off the samples
  before any receiver or measurement sees them: the same recording gives
  76 packets through their CRC, at SNRs down to -1.6 dB, and LE 1M passes
  50 to 90 % more packets through their CRC on the same recordings. It
  costs about 4 % of a core at 20 Msps. Packets measured away from the
  centre read as they did.
- **SNR reads what is there, on one scale for LE 1M and LE Coded.** LE
  Coded's SNR came from the packet's envelope, which counts everything that
  moves it as noise: a phone about 35 dB over the noise read 13 to 21 at
  the tuned centre and 27 to 31 off it. LE 1M's had a ceiling near 19 dB.
  Both are now the packet's power over the noise in a quiet stretch just
  before it, in LE 1M's band, with the radio's DC offset taken out: the
  same phone reads about 35 in both places. A packet heard straight after
  another, with no quiet stretch before it, shows no SNR rather than a low
  one. The frame-error curve's upper bins fill accordingly, and the
  exports' SNR columns carry the new figures. LE 2M keeps its receiver's
  estimate. How it is read is in the
  [NET notes](user_docs/net-le.md#how-snr-is-read).
- **A packet that starts from silence is measured from its own bits.** Its
  df1, df2, f0 and drift were sometimes read a whole bit off, because the
  timing search reached into the noise before the packet: nearly half of
  clean packets read a df2 of -120 kHz in a synthetic test. The search now
  scores only bits inside the packet.
- **Every BLE trigger ends in the decode-health funnel.** A capture under
  way when the receiver was put down (a retune, a break in the stream, the
  section closed) vanished from the counts; it now ends as given up, and
  the funnel adds up.
- **A followed connection's event is "no receiver" only when nothing
  listened.** With the two ends on different PHYs and only one of them
  receivable at the rate, an event the other end was listened for was
  still put down to "no receiver"; it now counts as heard or missed.
- **Off the LE Coded view, no LE Coded channel is shown as running.** After
  leaving the view, the header kept a `● CODED` field and the menu's live
  line said running, with nothing decoding.
- **On the LE Coded view, an export says why the BLE decoder is off.** Its
  BLE file's note gave "not tuned to an advertising channel" while tuned to
  one; it now says that LE Coded runs in LE 1M's place on that view.

### Changed

- The README shows the demo and two features as video clips, hosted
  outside the repository so the crate stays small.

### Internal

- The NET worker, `NetState` and the LE receiver are split by what each
  part does; the worker's main loop went from 1170 lines to 137.
- Dead code is gone or compiled only for the tests that use it, and no
  `#[allow(dead_code)]` is left.
- CI checks that every intra-doc link resolves (`cargo doc` with
  warnings denied); 82 had gone stale.

## [0.6.4] - 2026-10-04

**Long-range BLE, and extended advertising followed.**

LE Coded, BLE's long-range PHY, has a section and a receiver of its own,
and an extended advertisement is followed from the packet that announces it
to the auxiliary packet that carries its address and name, on LE Coded and
on LE 1M alike, with every promise accounted for.

### Added

- `--device soapy=driver=remote,remote=tcp://host:port` asks that
  SoapyRemote host directly, rather than waiting for it to answer a LAN
  broadcast. And `cargo run --example soapy_probe -- "driver=..."` asks a
  SoapySDR device the questions sdrtop asks it, for a report. Contributed by
  @kajoty.
- **LE Coded, a NET section of its own.** The long-range PHY, S=8 and S=2,
  through its own receiver: a whole-preamble detector, symbol means and a
  soft-decision Viterbi, with the symbols the FEC overruled counted beside
  the bits. Its packets get a list and a detail: SNR, the initial carrier,
  and on S=8 the Δf1 and drift the LE Coded tests define (S=2 has none, and
  says so). An `ADV_EXT_IND`'s extended header is read (mode, SID and DID,
  TxPower), and its AuxPtr is followed to the auxiliary packet it promises
  when that channel is in view; every promise ends heard, missed, out of
  view or with its samples not held, and is counted as such. The header
  names the channel (`● CODED 37 adv`), the menu has its live line, and the
  decode health counts its funnel and its AuxPtrs once it has run. Two
  known limits: at 20 Msps on a small machine the receiver costs more than
  real time (the header's `decode` says so, and promises it could not keep
  say "its samples were not held"), and on the air its SNR reads low: 13 to
  31 dB on a phone whose packets sit near 40 dB over the noise. That one is
  being chased.
- **LE 1M extended advertising, followed.** On the LE views an
  `ADV_EXT_IND` is read rather than shown as "(not decoded)", and its
  AuxPtr is followed as LE Coded's is: the auxiliary packet joins the list
  named and addressed, and the detail has an EXTENDED section (the event
  and set, TxPower, the packet that pointed at it, what became of its own
  AuxPtr). The ADV filter counts extended advertising as advertising, and
  the Census counts an extended advertiser from its followed auxiliary
  packet, the one that carries its address and name.

### Changed

- **The NET export writes six files.** `net-coded-*.csv` is the LE Coded
  list in `net-ble`'s columns, with a note saying its `df1` and carrier
  columns are the LE Coded tests', S=8 only. Both files gain three columns
  at the end, `fec_repairs`, `sid` and `aux`, blank where they do not apply
  (a legacy packet has no set, an uncoded one no FEC); a script that reads
  the BLE file by column name is unaffected.

### Fixed

- **The AMP is a switch through SoapyRemote too.** SoapyRemote can drop a
  gain element's step, which left a HackRF's AMP a 0 to 14 stage and `A`
  saying there was no boost to toggle; the element is now asked whether it
  snaps to an end. `[` and `]` move the second stage by the name the driver
  gave it, where they used to report success and move nothing, and the LNA
  no longer switches the AMP on through the whole-chain gain. Contributed by
  @kajoty.
- **A followed connection that moves to LE 2M at 20 Msps says "no
  receiver".** There is no LE 2M receiver at that rate (it wants a multiple
  of 8 Msps), and its events were counted as feed lost, as if samples had
  gone missing; nothing had.
- **A retune no longer leaves the held samples behind.** The stream's
  positions run on through a retune, so a connection's event or a
  measurement just after one was read from samples mixed for the old
  centre, and could say "missed". They are dropped at the retune now, and
  what was waiting on them says so.
- The BLE packet detail's reason for "not measured" is wrapped, not cut off
  at the panel's edge.

Config: unchanged; every config loads as before.

## [0.6.3] - 2026-10-03

**Following a BLE connection, and recording the radio.**

sdrtop now follows a BLE connection from the CONNECT_IND that sets it up,
event by event, without retuning, and records the raw IQ stream as SigMF
with every lost sample in its place. Classic Bluetooth gets a view of one
piconet packet by packet, and a bench of its own.

### Added

- **LE 3, Connection.** A CONNECT_IND heard on an advertising channel is
  followed: its schedule and hops (CSA #1 or #2), every event in view
  accounted for as followed, missed or lost to the feed, its control PDUs
  until encryption starts, and its T_IFS and clock measured against this
  radio. `Enter` on a CONNECT_IND in the Advertising list opens it.
- **`Ctrl+R` records the IQ stream** as a SigMF pair (ci8, cu8, ci16_le)
  from any layout. Every gap, retune and gain change is annotated, and a
  recording that ran short of real time says so. Limits are set in a new
  `[record]` config section; see `user_docs/recording.md`.
- **A HackRF's own drops are counted.** Samples the radio drops in its own
  buffer leave no hole in the stream. The count is now read from the radio,
  shown on the Timing bench and marked in a recording.
- **Classic 2, Packets, and Classic 3, Bench.** One piconet packet by
  packet, with who sent each (master or slave), its header, its own
  modulation and carrier, and its payload's verdict; and its two ends side
  by side.
- **`t` narrows the Advertising list** to CONNECT, SCAN or ADV packets.
- **SAT on the NET band line** when the ADC clips, and the rail's
  `⚠ last clip` memory after it.
- Classic UAPs are resolved from DM payloads as well as DH, checked on the
  air against two devices whose addresses were read off them.
- Contributing guide, code of conduct, security policy, and issue and pull
  request templates.

### Changed

- **The menu has three Bluetooth-era sections**: NET (Capability, Survey),
  LE (Census, Advertising, Connection) and Classic (Piconets, Packets,
  Bench), each numbered from one. Preset names are unchanged, so a config
  or user preset that names them still works.
- The Piconets panel is lighter: the roster and a summary. The detail moved
  to Packets and Bench.
- The BLE list keeps the newest 200 of each kind of packet, not 200
  overall, so a CONNECT_IND outlives the advertising after it.
- The band is measured on the Survey only. Elsewhere the coexistence
  history marks those seconds as not looked at.

### Fixed

- **A HackRF lost up to a third of its samples at 20 Msps**, inside the
  radio, with every stream position downstream still unbroken: the
  per-block work ran on the driver's own thread. It now runs behind a
  queue, and a block the queue refuses is a counted drop at a known place.
  Live: no shortfall in 30 s at 20 Msps.
- **A connection's hopping algorithm** was read from the CONNECT_IND's
  ChSel bit alone. It is CSA #2 only when the advertisement it answered set
  its bit too (Core 5.4 Vol 6 Part B 4.5); a real remote control hopped by
  #1 and was never heard.
- Classic headers were read at the first clock that fitted, and about one
  in five fits two. They are read at the piconet's own clock now, and one
  that still reads two ways is left unread.
- A SoapyRemote device was listed but could not be opened. Contributed by
  @kajoty.

### Performance

On the i3 this is developed on:

| | 0.6.2 | 0.6.3 |
|---|---|---|
| HackRF block fold, against a 6.55 ms block | 5.24 ms | 1.64 ms |
| LE views at 20 Msps, share of real time | 0.91x | 0.72x |

Config: a new `[record]` section (`max_seconds`, `max_gb`). Nothing else
changes, and a config without it loads as before.

## [0.6.2] - 2026-09-27

**NET, measured the way the test suites measure.**

0.6.1 made the NET figures honest about what they were. This release makes
them the figures a Bluetooth tester would give: every modulation, carrier and
drift reading now follows the SIG's own test suites (RF-PHY.TS for LE, RF.TS
for BR), and a reference transmitter and tester built from those suites holds
the receive chain to them in the test suite. It also runs faster, and every
speed-up had to print the same reference figures to the last digit before it
was kept.

### Changed

- **df1 and df2 are read as the test suites define them, from ordinary
  traffic.** A GFSK bit is shaped by its two neighbours alone, so a bit whose
  neighbours both equal it is read as the suites read `00001111`, and one
  whose neighbours both differ as they read `10101010`. Against the
  reference, a transmitter at df2/df1 0.8807 reads 0.877 to 0.890. The old
  run-end readings are gone.
- **LE 1M packets and classic headers are measured a second time** from the
  raw samples, through a measurement filter flat to 1.25 MHz, rebuilt 8x
  finer as the band-limited signal they are, and timed to bits that are
  known (preamble, sync word, trailer) or re-read. LE 2M keeps the
  receiver's own reading, and the detail panel says which it is.
- **LE drift is the suites' maxima** (the ten-bit block furthest from f0,
  and the steepest five-block step) with a sigma from the blocks' scatter.
  The half-against-half drift is gone.
- The export columns are unchanged; the figures in them are read by the new
  definitions.

### Added

- **A classic piconet's carrier**: f0 over the preamble, and the worst
  header's drift and drift rate, against ±75 kHz, ±40 kHz and 400 Hz/µs
  (Core 5.4 Vol 2 Part A 3.1.3). f0 is relative until a reference makes it
  absolute.
- **A busy neighbour refuses a classic reading.** When the next channel is
  more than 20 dB above the far side's, the header is counted as not read,
  and the piconet panel says how many.
- **Classic hits on the Survey's coexistence history**, on as many channels
  as the measured decode load leaves room for. The key says so:
  `BT 12 on 1 ch`, or `BT: not running, load` when there is no room.
- **`T` lets a trusted reference go.** `T` on the device the reference rests
  on drops it at once; `T` on another device replaces it.

### Fixed

- **Classic Bluetooth counted one packet per piconet per block.** Live, that
  was about a fifth of the traffic, and the slot fit and the paging rhythm
  were read from what was left. Packets are now told apart by time, across
  blocks: 48 of 48 in the reference at 4, 8 and 20 Msps.
- The classic slicer's bias tracker learned from noise between packets and
  wandered 35 kHz at 20 Msps, losing packets that arrived off centre.
- **Classic df2/df1 read 0.28 to 0.54** for a transmitter sending 0.88; it
  now reads 0.93, as a compliant tester does at 20 Msps.
- **BLE df2 read 8.7 % low and df1 3.5 % low** at four samples a symbol,
  where the straight line between two readings runs under the curve.

### Performance

On the i3 this is developed on, as a share of real time (the same
measurement run on 0.6.1 and on 0.6.2, over a quiet band):

| View | 0.6.1 | 0.6.2 |
|---|---|---|
| Classic, 4 Msps | 1.91x | 0.73x |
| Classic, 8 Msps | 5.28x | 1.88x |
| Classic, 20 Msps | 11.22x | 3.28x |
| Survey, 8 Msps | 0.82x | 0.73x, with a classic channel |
| Survey, 20 Msps | 1.52x | 0.99x |

The Classic view at 4 Msps now keeps up with the radio on that machine.

No config change.

## [0.6.1] - 2026-09-25

**NET, a second look.**

0.6.0 put a Bluetooth bench on the screen; this release sat in front of it,
live, and wrote down everything that read wrong, behaved oddly or measured
the wrong thing. Two of those were numbers that were simply false, and they
are the reason this is a release and not a note to self.

### Fixed

- **BLE carrier offset and modulation index off the tuned centre.** The
  survey tunes to `x.500 MHz`, putting an advertising channel half a
  megahertz off centre, and the receiver read that half megahertz as every
  transmitter's crystal error: about -205 ppm and a modulation index near 1,
  averaged into the census. The receiver now mixes the channel down to its
  own centre.
- **Surveying decoded advertising about a tenth of the time, and channel 37
  never.** The decoder took only the channel at a survey stop's centre; it
  now takes the advertising channel anywhere in view. The Census view
  rotates the three advertising channels itself, as the BLE view does.
- **`df2 max` could not fail.** A maximum of noisy readings held against a
  floor only ever rose above it. The floor is on the minimum (Core 5.4 Vol 6
  A 3.1); the row is now `df2 avg` with its standard error.
- **Ctrl+C** reached the key handlers as a plain `c` and focused a panel; it
  now quits without saving, as the key guide always said.
- Table columns cut readings (`-10.21 ±0.26 kH`); they grow to their widest
  value now. A long focused footer cut the panel's name.
- LOCK inherited from the Survey could leave the BLE list on a data channel,
  where advertising never comes: opening an advertising view locked moves
  the radio to the nearest advertising channel, once, and says so.

### Added

- **Classic Bluetooth says what a LAP is.** Inquiry codes are named (`GIAC`,
  `LIAC`, `DIAC`) instead of shown as piconets; a **page** is recognised by
  its two signs (no header after any hit, and odd half-slot spacings beyond
  chance) and named `paged`; the roster has a KIND column. A piconet's
  **clock error** comes from its slot grid, relative until a reference
  corrects it and holds it to 20 ppm.
- **A footer per section**, built from the key table, with live state
  (`mode SURVEY`, `addresses full`, `stage chain`).
- **Any gain stage from any layout**: `,` `.` pick one, named by the device's
  own driver, and `↑` `↓` move it alone.
- **`←` `→` step a locked NET radio**: the three advertising channels on BLE
  and Census, a block of the band elsewhere.
- **The NET header** shows the window the radio sees on the band strip, the
  watched classic channels and the BLE decoder's channel, and names each
  decoder's channels (`● BLE 17 data · ■ BT 34–41`).
- Leaving a focused panel puts its cursor back where it started; the
  Census-to-BLE carry stays.

### Changed

- **Masked** hides advertised names, payload bytes, LAPs and UAPs too, not
  only addresses, on screen and in every export. `oui` still shows them.
- **Every BLE limit is read from the Core Specification**, drift and drift
  rate included (Vol 6 A 3.3), and LE 2M is now held to its drift limits.
- The **`P` key (LE 2M) is gone**: the decoder listens for the advertising
  access address, which LE 2M traffic in a connection does not carry. LE 2M
  returns with connection following.
- **Exports**: `net-ble` has `df2_avg_khz`, `df2_avg_khz_sigma` in place of
  `df2_max_khz`; `net-bt` gains `lap_kind`, `clock_ppm`, `clock_ppm_sigma`.
- The gain-stage keys moved from the Command Rail's focus mode to every
  layout.
- The look of several NET panels: the Capability modes on one log scale with
  the ceiling as one rule, the Survey drawn against a stated scale, the
  coexistence history coloured on the same scale, Feed Health's funnel and
  load as bars, the census detail beside the clock dial, and the watched
  classic channels bracketed.

No config change.

## [0.6.0] - 2026-09-24

**Bluetooth, measured. And a tinySA.**

A new section, **NET**, points the Lab's habits at the 2.4 GHz band: it decodes
BLE advertising and finds classic Bluetooth piconets, and then measures their
transmitters the way an RF test set would, without ever transmitting. Every
figure carries its uncertainty or a dash, limits read from the Bluetooth Core
Specification cite their section, and a reading that could be chance is refused
as one. It is not a device list with extra steps; the device list is the part
that was easy.

And [@AlCalzone](https://github.com/AlCalzone) taught sdrtop the tinySA, and
made the native radio libraries something it loads rather than links.

### Added

- **The NET section**, five views, on any radio that reaches the band
  ([`user_docs/net.md`](user_docs/net.md)):
  - **Capability**: what the radio can tune and sample here, and how fast it
    retunes.
  - **Survey**: duty cycle per megahertz against a noise floor that must pass
    its own checks, over a coexistence history with decoded traffic marked,
    beside the feed's health.
  - **Census**: one row per confirmed BLE transmitter, with SNR, CRC share,
    crystal error in ppm, modulation index and advertising interval (on or off
    the 0.625 ms grid), every clock in the room on a null meter against the
    specification.
  - **BLE**: CRC-checked advertising packets on LE 1M and LE 2M, every
    advertised structure decoded, company and service names from dated SIG
    snapshots, a `CONNECT_IND`'s parameters with its hop sequence predicted by
    Channel Selection Algorithm #1 or #2 (held to the specification's sample
    data) and never followed, per-packet modulation and drift against limits,
    and the frame error rate against SNR.
  - **Classic**: access-code search across the watched channels, a piconet
    roster with the UAP narrowed from headers (and settled by a payload's CRC),
    hops shown as where and when, and for a piconet with enough traffic its BR
    modulation index and slot jitter against Core 5.4's 1 µs.
- **Frequency references**: `y` on a WWV station, or `T` on a census device you
  trust, takes our own oscillator's error out of every offset; every panel says
  whether an offset is relative, referenced or traceable, and a reference
  expires after fifteen minutes.
- **Address privacy**: `i` shows addresses in full, by registrant or kind, or
  masked with session numbers, on every panel and export at once.
- **`o` exports** the band, the census, the BLE packets, the error curve and the
  classic hits as CSV, each file opening with its provenance; a field the screen
  would dash is blank, never zero.
- **tinySA and tinySA Ultra backend**: calibrated power traces on the spectrum
  and waterfall, native band sweeps, and device controls in the menu's
  **Options** pane, typed numbers included. Verified on a tinySA Ultra ZS405.

### Changed

- **libhackrf and librtlsdr are loaded at runtime**, not linked. The release
  tarball needs no SDR library; a missing one disables only its backend, and
  `install.sh --hackrf`, `--rtlsdr` or `--soapy` installs the runtime your radio
  needs. Building no longer needs SDR development packages.
- **The config file gains `[net]` and `[tinysa]`**, which is the new shape this
  minor bump is for. Old files load unchanged.
- **The menu**: a colour per section, one selection mark shared with every list
  in the app, a live line under each NET view, and a Keys pane that opens with
  the section's own focus keys, generated from the panels.

### Known limits

- The classic header decode, BR modulation and slot jitter pass their synthetic
  tests but have not yet met a piconet whose UAP resolved on the air; they are
  marked "unchecked on air" where they appear. BLE's modulation limits are
  recalled from test documentation rather than read from the specification.
- Decoding BLE and classic together is real work: on an old dual-core i3, 4 Msps
  runs at about 1.5 times real time, and the panels say `[FEED LOSS]` when
  blocks are dropped.
- The masked address mode masks addresses only; an advertised name or a
  piconet's LAP is shown as sent.

## [0.5.1] - 2026-09-04

**A separation, and one number that was wrong because of it.**

0.5.0 taught sdrtop to speak SoapySDR, and it did that by adding a variant to
the type the two native backends already shared. That worked, and it meant a
fact about one radio's gain chain lived in the file the other two read. This
release moves the wall: the backends are separated in the source tree, and one
module is allowed to know both sides exist because deciding what to show when
two of them find the same radio is a question neither can answer alone.

Nothing on screen moved. That is checked rather than hoped: the panel tests
render through the real registry, and not one of them needed its expected text
edited.

### Fixed

- **Gain on a SoapySDR device clamped against the wrong range.** The primary
  gain was held inside the whole chain's span rather than inside the stage the
  value actually goes into. On a HackRF reached through `SoapyHackRF` the driver
  reports 0 to 116 dB for the chain while the front stage stops at 40, so asking
  for 100 stored 100, displayed it as legal, and only the radio disagreed. Every
  device now clamps through its own stage list, which is what the two native
  backends always did.
- Three stale intra-doc links, and `src/hardware/buffer.rs`, which held a licence
  header, no code, and no module declaration to compile it.

### Changed

- **The hardware layer is reorganised.** `native/hackrf/` and `native/rtlsdr/`
  are the backends sdrtop drives itself and has tested on real hardware;
  `soapy/` is everything reached through libSoapySDR, under the replacement rule
  described in its own directory. `discovery.rs` owns enumeration and is the one
  module permitted to see both. `main.rs` names no backend module at all.
- `GainModel` is a struct each backend fills in rather than an enum with a
  variant per backend, so a driver that has to describe itself differently
  changes its own constructor and nothing else. The eleven questions the UI asks
  it are unchanged.
- Stepping a gain stage now reads the stage's own grid. HackRF's 8 dB LNA and
  2 dB VGA were constants in the input layer; they are the model's statement
  now, and they step exactly as they did.

### Note on RTL-SDR

The two native backends are the ones sdrtop's own rule says land only after
physical testing, and an RTL-SDR was not available for this one. The change to
that path is narrower than the diff suggests: **not one line of its `SdrDevice`
implementation changed**, only how it describes its gain chain and which trait
call the boost key selects, both of which are covered by tests. It is said here
rather than left for anyone to find out, and a report either way is welcome.

## [0.5.0] - 2026-09-03

**This was going to be 0.4.5**, and the gain work is what changed that: `[radio]` now stores one `gain` line in place of `lna_gain` and
`vga_gain`, which is a change to the shape of the config file and is exactly what
this file's version promise is about. Loading stays forgiving in both directions,
so nothing is lost and nothing needs editing (see *Changed, part three*), but the
file a fresh quit writes is not the file 0.4.x wrote, and that earns the minor
bump on its own.

The number keys also change meaning, which is a real break in muscle memory.

sdrtop had grown to fifteen layouts and ten digits to reach them with. One layout
never got a key at all, `?` opened a help overlay that had been quietly wrong for
several releases, and `0` cycled the micro views in a fixed order you had to walk
through. The fix is a menu and four sections: layouts are grouped by what they
are for, and each section has its own `1` to `9`. The same nine digits, four
times over, instead of one exhausted row.

### Added

- **A menu**, opened with `Esc` and shown at startup. Two columns: the sections
  on the left, the layouts in the selected one on the right. It opens with the
  cursor on the layout you are already using, so `Enter` resumes. At startup that
  is the layout you quit from.
- **Sections.** Layouts are grouped into **Command Rail**, **Lab**, **Sweep** and
  **Micro**. Which section a layout belongs to, and which number opens it, are
  declared by the layout itself rather than hardcoded in the key dispatch.
- **A Keys pane** in the menu, replacing the `?` overlay. It is checked against
  the app's own dispatch by the test suite, in both directions: a key with no
  entry fails the build, and an entry for a key that no longer exists fails it
  too. The overlay it replaces had no such check, which is why it was wrong.
- **An Options pane**, empty for now and saying so. It exists ahead of its first
  setting so that adding one is a row rather than a rebuild of the pane.
- **`main` is reachable.** It is `Command Rail 5`. It has been in the app since
  0.2.0 with no key of its own.
- **Four optional preset fields**: `section`, `slot`, `title` and `blurb`. A
  layout of your own can now sit in a section with a number key and a description,
  instead of only being reachable by cycling. Documented in
  [`user_docs/presets.md`](user_docs/presets.md).

### Changed

- **`1` to `9` are scoped to the section you are in.** `2` is the RF bench inside
  Lab and the spectrum inside Command Rail. The docs write this as `Lab 2`.
- **`p` cycles within the current section** and wraps at the end, instead of
  walking every preset in the app in alphabetical order.
- **`Esc` opens the menu**, and steps out one level at a time: out of a focused
  panel first, and only then into the menu.
- **The footer and the lab banner read the live section** rather than each
  keeping its own copy of the key map. There were three such copies, and each was
  a place the app could tell you about a key that did nothing.
- Your existing `config.toml` needs no changes. The new preset fields are
  optional, and a config written by an older version loads unchanged.

### Removed

- **`?`**, the help overlay. Its content is the menu's Keys pane, which cannot go
  stale the way the overlay did.
- **`0`**, the micro cycle. The micro views are the **Micro** section, on `1` to
  `4`, so you can go straight to the one you want instead of pressing `0` until it
  comes round.
- The compact sweep left the micro cycle for the **Sweep** section, as `Sweep 2`,
  next to the full-size sweep it is a small version of.

### Added, part two: SoapySDR

**sdrtop speaks [SoapySDR](https://github.com/pothosware/SoapySDR).** One API,
and behind it Airspy, SDRplay's RSP line, PlutoSDR, LimeSDR, bladeRF, USRP and
SoapyRemote. If `libSoapySDR` is installed, those devices appear in the picker
alongside a HackRF or an RTL-SDR.

**This is a different kind of "supported" and the docs say so.** The backend was
written from the SoapySDR headers rather than from owning the hardware, which
suspends the project's standing rule that support lands only after physical
testing. What replaces it:

- **Nothing about a device is hardcoded.** Frequency range, sample rates, gain
  range, whether there is an automatic gain mode, whether there is a baseband
  filter, the native sample format and its full scale: all queried at open.
- **What cannot be queried is refused, never guessed.** A capability sdrtop
  cannot determine reads as unavailable.
- **Failures name the driver, the call and the library's own error text**, in
  `~/.config/sdrtop/sdrtop.log`.
- **Verified on hardware:** loading, the ABI check, enumeration, opening,
  capability derivation and streaming at full rate, all against a HackRF One
  through `SoapyHackRF`. Everything else is unverified, and
  [`user_docs/hardware.md`](user_docs/hardware.md) says which is which.

- **`libSoapySDR` is opened at runtime, not linked.** There is no new build
  dependency and no new runtime requirement: the same binary works with it and
  without it, and a machine that has never heard of SoapySDR behaves exactly as
  it did before. The ABI version is checked at load and anything that is not 0.8
  is refused with a log line, because SoapySDR changed `setupStream`'s signature
  between 0.7 and 0.8 and calling the wrong one is not a degraded experience.
- **`--device soapy`**, and `--device soapy=driver=airspy` to name a driver or
  any other device argument.
- **A 16-bit sample path.** `CS16` joins `CS8` and `CU8`, so a 12 or 14-bit radio
  streams at its own width instead of being truncated to 8 bits.

### Changed, part two

- **The ADC bench follows the device's real converter depth.** Peak counts, ENOB
  and the SFDR ceiling were hardcoded to 8 bits, which was true of both radios
  sdrtop could open and of nothing else. A 14-bit device now reads as 14-bit, and
  both 8-bit radios read exactly as they did before.
- **The USB link ceiling counts the device's own bytes per sample**, rather than
  assuming two. A 16-bit stream at the same sample rate is twice the traffic.
- **Panels decline what a device does not have.** No front end boost means the
  `[A]` key is not offered and the rail, the header, the micro gain view and the
  Keys pane leave the row out rather than showing an `OFF` that cannot be
  changed. No modelled gain chain means the Friis noise figure, the MDS and the
  modelled linearity card stay out rather than describing a different receiver.
- **A device with no modelled chain is no longer called a "single tuner".** The
  RF bench and the lab banner used one sentence for two situations: an RTL-SDR
  really is one tuner, while a HackRF reached through SoapySDR has three gain
  elements and a chain sdrtop simply has not been told the noise figures for. The
  stages shown now come from the driver's own `listGains`.
- **The header names the backend a device came from.** It used to work this out
  from the gain model, which meant any device with one gain control introduced
  itself as an RTL-SDR.
- The same radio reached through both a native backend and SoapySDR is listed
  **once**: the native path wins. `--device soapy` overrides that.
- SoapySDR's `audio` driver is skipped by default. It presents sound cards as SDR
  sources, which is real and useful with a soundcard receiver and confusing on a
  laptop. `--device soapy=driver=audio` asks for it.

### Added, part three: the gain chain and a measured bench

**The three things that kept 0.4.5 from shipping**, all found by sitting down with
a SoapySDR device instead of reading about one.

- **Per-stage gain on any radio.** sdrtop reads every gain element the driver
  names and every element's own range, and places gain itself instead of handing
  a total over. `↑` / `↓` move the whole chain, filling the front stage first up
  to its ceiling and then the next, which is the arrangement with the best noise
  figure. On a HackRF through `SoapyHackRF` the driver's own split was not even
  monotonic: turning the knob up could collapse the LNA from 32 dB to 19.
- **`,` and `.` in the Command Rail** select one gain element by name; `↑` / `↓`
  then move that one alone by its own step, redistributing nothing. Stepping past
  either end of the list returns to the whole-chain knob. This is the only way to
  reach a third gain element, which some radios have and sdrtop previously could
  not address at all.
- **`gain` in the config and on the command line takes named stages**, comma or
  semicolon separated: `gain = "LNA=32,VGA=20"`. A bare number still works and is
  placed the same way the `↑` key places it, so the file and the knob cannot
  disagree. Names are matched case-insensitively against the device's own; a name
  the device does not have is reported in the log along with the ones it does
  have, never applied to the nearest guess.
- **`K` on the RF bench runs a noise step sweep.** It walks the front gain stage
  across its settings, settles at each, and reports the **knee**: the lowest gain
  from which the noise floor follows the gain, which is the lowest gain at which
  the front end rather than the converter sets the sensitivity. Six settings in
  about five seconds. Measured on a HackRF, the knee sat at LNA 24 dB on a busy
  FM channel and 32 dB on quiet UHF, which is the direction physics requires.
  It is not a noise figure and the panel says so: that needs a known source at
  the input. The stage is restored on completion, on stop, when RX stops and on
  quit, and quitting mid-sweep saves the gain you chose rather than the step it
  was parked on. A sweep stopped early reports nothing.

### Changed, part three

- **`[radio].gain` replaces `lna_gain` and `vga_gain`.** The old fields still
  load and still override the first and second stage, so an existing config opens
  exactly where it left off; they are no longer written, and the first quit
  replaces them with one `gain` line. They were a HackRF's shape imposed on every
  other radio: a device with three gain elements had no way to say so.
- **The rail's GAIN card draws one bar per stage the device reports**, with the
  driver's own names and in the driver's own order, plus the total. It was a
  fixed LNA/VGA pair, which left a SoapySDR device showing one combined bar while
  the focus mode could point at stages that had no row on screen.
- **The RF bench is gated per block rather than as a whole.** Only the Friis
  noise figure and the MDS need per-stage noise figures; the level line-up, the
  staging advice and the verdict are measured. A device with no modelled chain
  now keeps those and gets one line naming what is missing, instead of a bench
  reduced to four lines on a twenty row panel. The staging bars and the level
  line-up are drawn from the device's own stage list.
- **The timing bench measures a pull backend by occupancy, not by deadline.** A
  HackRF or RTL-SDR pushes blocks and can be late; a SoapySDR device is read in a
  loop and cannot be, because a slow reader simply waits less. Grading pull
  traffic against a deadline that does not exist is what made a healthy link
  report a permanent USB overload. The panel now measures how much of each read
  cycle was spent working rather than waiting, and the strip chart, its caption
  and the verdict all use the vocabulary of whichever transport is in use.
- **The timing verdict names its own cause.** `Sample clock is off the configured
  rate / 182 ppm out, nothing lost` no longer shares a grade and a sentence with a
  link that is genuinely dropping samples.

### Fixed

- **The sample-rate estimate was quantisation noise.** It counted whole blocks in
  a fixed window, which on a HackRF's 262144-byte transfers gave a resolution of
  437 ppm against a 500 ppm threshold, and readings that swung between -159 and
  +499 ppm on a radio doing nothing wrong. It is now timed between block arrivals
  over a sliding baseline, and reads a steady few tens of ppm with visible
  thermal drift, which is what a crystal actually does. The baseline resets on a
  mid-stream sample-rate change; it previously carried the old rate across.
- **The gain string's diagnostics reached nobody.** A `gain` naming a stage the
  radio does not have produced a perfectly good note listing the stages it does
  have, and `resolve_tuning` discarded it, so a typo looked exactly like a
  setting that worked. The notes are now pushed to the log at startup.
- The `[0.4.2]` release had no compare link at the bottom of this file, and
  `[Unreleased]` still compared against `v0.4.1`.

## [0.4.2] - 2026-08-29

> 🎧 Written on two days without sleep, most of which were spent losing an
> argument to a YAML file. It is a good release. I would not do it again.
>
> Soundtrack, if you want the authentic experience:
> [What's Happening 2 BATTLE](https://www.youtube.com/watch?v=eYWDZrn3ptQ)

**No radio-facing code changed.** Not one line. The spectrum is the spectrum,
RDS still decodes, the FM discriminator is still hand written and still correct.
What changed is everything about how sdrtop reaches you.

This is the first release built end to end by the current pipeline: reproducible
bytes, a signed provenance attestation, and a release page written by a human
instead of assembled from commit subjects.

Things that were true a week ago and are no longer true:

- the checksum check in the installer was a **decoration**. It lived inside an
  `if` whose every branch continued, so a network hiccup silently skipped it
- the build container **never rebuilt** after its recipe changed
- "what version is this" had **two different answers**, one of which was a
  regular expression applied to JSON
- there was, briefly, a plan to ship a `.dmg`. On Linux.

Things that are true and will remain true forever:

- Debian says `librtlsdr0`, Ubuntu says `librtlsdr2`, and they are the same
  source code
- docs.rs says "sdrtop is not a library", and docs.rs is right
- it is `release.yaml`. With an `a`.

### Added

- **`sdrtop --version` now names the commit**, like `0.4.2 (a1b2c3d)`, with a
  `-dirty` marker when it was built from an edited tree. A bug report saying
  "0.4.2" now identifies exactly one tree, which matters because `install.sh`
  can hand you the `main` branch on request.
- **Signed build provenance.** Release artefacts carry a Sigstore attestation
  binding them to this repository and this workflow. Verify with
  `gh attestation verify <file> --repo musithang/sdrtop`. The checksum says a
  download arrived intact; this says where it came from.
- **`install.sh --git`** builds the `main` branch, and **`install.sh
  --no-verify`** skips the checksum for whoever has a reason.
- **`RELEASING.md`**, the release procedure written down instead of remembered.

### Changed

- **`install.sh` no longer builds sdrtop itself.** It used to carry its own
  download-and-compile pipeline, a second unmaintained copy of the build recipe.
  It now does the two jobs cargo cannot (your distribution's libraries, and a
  Rust new enough to matter) and hands the rest to
  `cargo install sdrtop --locked`.
- **The installer reports on device permissions instead of arranging them.** It
  no longer writes its own udev rules or edits your groups. The `libhackrf` and
  `rtl-sdr` packages ship rules already, and a second set that agrees only by
  coincidence is worse than one.
- **The release tarball is named after the full Rust target triple**,
  `sdrtop-0.4.2-x86_64-unknown-linux-gnu.tar.gz`. The old short form did not say
  which libc, which is the exact axis this project has trouble on. `install.sh`
  still understands the old name for 0.4.1.
- **Release notes come from this file**, not from a list of commit subjects.
- Publishing to crates.io happens automatically on a tag, through Trusted
  Publishing, before the GitHub release is drafted.
- The README documents three install paths in order, and states plainly which
  machines the prebuilt binary actually serves. It does not serve Ubuntu or Mint.

### Fixed

- **Checksum verification could silently not happen.** The check lived inside an
  `if` whose every branch continued, so a failed `SHA256SUMS` download, or a
  machine without `sha256sum`, installed an unverified binary without a word. It
  now stops.
- **The build container was never rebuilt after its recipe changed.** Editing
  `Containerfile` on a machine that already had an image produced a tarball
  built by the old recipe, with nothing on screen to say so.
- Two different rules decided what "the version" was, one of them a regular
  expression applied to `cargo metadata` JSON. There is now one.
- `README.md` claimed the installer adds you to `plugdev`, which it no longer
  does, and its one example of `--version` pointed at a release that does not
  exist.

### Internal

- **The release tarball is reproducible.** The same commit built twice produces
  the same bytes, archive and binary alike: base image pinned by digest,
  compiler pinned, `SOURCE_DATE_EPOCH` from the commit date, deterministic `tar`
  and `gzip -n`.
- The release workflow asserts the glibc floor, the exact set of shared
  libraries the binary needs, and that the binary reports the version the
  archive is named after.
- CI gained an MSRV job on 1.88, `--locked` everywhere, `cargo package` on every
  push, and shellcheck.

### Removed

- The `.deb` matrix, the architecture matrix, and the QEMU-emulated `armhf`
  runner that built a package for a machine nobody owned and then tested it on a
  machine that did not exist. It is in the git history if anyone gets nostalgic.
- The plan to ship a `.dmg`. For a terminal application. On Linux.
- 48 consecutive hours of the maintainer's sleep. Unlike a crates.io version,
  this cannot be yanked either.

<!--
     .  *  .   .
  .    \ | /    .           you found it
.   --== 📡 ==--   .
  .    / | \    .        0.4.2 was assembled across 48 hours
     .  *  .   .         without meaningful sleep, in a fight
                         that was ultimately against a YAML file.

                         the YAML file lost. eventually. at 04:00.

                         if you are reading the raw markdown of a
                         changelog looking for jokes, you are exactly
                         the kind of person this program was written
                         for. plug in a radio. press space.

                                              73 de sdrtop 📻
-->

## [0.4.1] - 2026-08-29

The first release published to [crates.io](https://crates.io/crates/sdrtop), so
`cargo install sdrtop --locked` works from here on. Packaging only: the program
behaves exactly as 0.4.0 did, and no radio-facing code was touched.

### Changed

- The crate is publishable. `user_docs/pics`, `packaging/`, `.github/` and
  `dev_docs/` are excluded from the source package, which takes it from 278
  files and 18 MB to 256 files and 1.8 MB, 516 KB compressed. The 15.8 MB demo
  video alone put it over the crates.io ceiling.
- `README.md` addresses its screenshots and demo video by absolute URL. They are
  no longer inside the source package, so a relative path would render broken on
  the crates.io page.
- Container runtime detection (podman, then docker) lives in
  `packaging/build-tarball.sh` rather than in a shared helper, now that one build
  script is left to use it.

### Fixed

- `build.rs` no longer fails on docs.rs. The `libhackrf` pkg-config probe is
  skipped when `DOCS_RS` is set, since docs.rs cannot install system packages
  and `cargo doc` never links the binary.

## [0.4.0] - 2026-08-29

### Lab Signal

Every instrument up to here described a signal from the outside: how strong, how
wide, how clean. Lab Signal (`8`) opens the channel and reads what is inside it.
There is still no audio in sdrtop and there is not going to be. This is a bench.

Two focus modes answer two questions: what is this signal, and what is it
carrying?

### Added

- **FM MPX and Demod** (focus `m`).
  - Deviation, peak and RMS, measured about the carrier, so a mistuned radio
    reports its error as offset instead of inflating the modulation figure.
    Drawn against 75 kHz broadcast or 5 kHz narrowband.
  - MPX baseband from 0 to 60 kHz as a live profile, with the 19 k pilot, the
    38 k stereo difference and the 57 k RDS subcarrier visible where they live.
  - Pilot and stereo: STEREO / MARGINAL / MONO, plus injection percentage
    against the 8 to 10 % norm. That reads the transmitter's health, not your
    reception.
  - RDS: station name, PI code, programme type, traffic flags and RadioText.
    Nothing is shown until it has been confirmed twice, so no character appears
    and then gets corrected in front of you.
  - CTCSS against the standard 40 tone table, with the margin it won by and an
    honest "searching" while its window fills.
  - AM depth, positive and negative peaks separately, because a negative peak
    near 100 % pinches the carrier off and splatters.
  - Tune the demodulated channel inside the capture with `←`/`→`. `P` snaps to
    the strongest carrier and ignores the local LO leakage, `T` overrides the
    classifier.
- **Signal Characterization** (focus `x`).
  - Occupied bandwidth by the 99 % method, bounded to the carrier.
  - Channel power integrated over the channel rather than the capture.
  - ACPR on the adjacent bands, each sized from the measured occupancy. An
    undefined ratio reads undefined, never a guess.
  - A modulation classifier that is honest about being a bandwidth heuristic,
    and a verdict card that says what it thinks and why.
- Themes and layouts are files. A TOML dropped in `~/.config/sdrtop/themes/` or
  `~/.config/sdrtop/presets/` exists on the next start. Nothing to register,
  nothing to rebuild.
- `--version`, and a generated man page.
- One-line install for any distribution via `packaging/install.sh`, plus an
  x86_64 tarball and `SHA256SUMS` on the release page.

All of the signal processing is hand written: the FIRs, the FM discriminator,
the AM envelope detector, the Goertzel tone search, and the whole RDS chain down
to the CRC. The only maths dependencies in the program are an FFT for drawing
the MPX spectrum and a complex number type.

### Changed

- **One saturation scale.** SAT used to read green on the Command Rail and red
  in the micro views at the same instant, because two functions with the same
  name escalated at 1 % / 5 % and at 10 % / 50 %. The number means one thing
  everywhere now, and the reassuring half moved to clip headroom, where it
  belongs.
- Occupied bandwidth is bounded to the carrier, not to the capture. A broadcast
  station at 10 Msps used to report 7.49 MHz, which was the sample rate read
  back at you.
- Channel power no longer grows when the span widens.
- The waterfall buffer is deeper, so `J` and `K` have more history to scroll
  back through.
- The declared MSRV is 1.88, which is what the source has actually required
  since `slice::as_chunks` entered the hot path. The README claimed 1.78, which
  was the lockfile floor; a toolchain between the two compiled the lockfile and
  then failed on the source.

### Fixed

- **RadioText never arrived.** Every gap in reception threw away half confirmed
  characters, and RadioText needs eleven unbroken seconds where a station name
  needs two.
- `+` and `-` were dead keys on the spectrum-only view (`2`), which also
  discarded any zoom set on the rail.
- The waterfall left a blank strip on tall terminals.
- On RTL-SDR the field gain rows started in three different columns, because the
  labels were sized for three-letter names and `Tuner` is five. HackRF was never
  affected, which is why it went unnoticed.
- Per-field theme overrides were deleted on quit. `save_config` rewrites the
  whole file, so anything the running app did not hold in memory was lost.
- Keys `[1]` to `[4]` reported switching presets when they had not.

### Internal

- No function is over 200 lines, down from fourteen that were.
- Tests went from roughly 550 to 831.
- Built-in presets and themes are data (`config/presets/*.toml`,
  `theme/palettes/*.toml`) rather than code.

## [0.3.5] - 2026-06-28

### Added

- **Lab Timing** (`7`), the real-time bench: `TimingVitalsPanel` with link
  utility and buffer telemetry, `TimingDiagnosticsPanel` for pipeline
  profiling, and `TimingStripchartPanel`, a zero-centred bipolar braille drift
  trace that tags the direction of over-range spikes.
- Rolling callback gap tracking and real-time deadline budget metrics in the RX
  path.
- A reusable zero-centred `bipolar_braille_strip` chart widget.
- Gain clamping, so a config saved on one device family is snapped into the
  other's legal range at startup rather than rejected.

### Changed

- Timing views use the lab-standard coloured bars and airy layouts.
- `fit_spacers` replaces `collapse_spacers` for panel density, and `pad_to_fill`
  handles the leftover rows.
- Lab side-panel subheadings share one `section` helper.

### Fixed

- Carrier detection folds the noise floor into its SNR calculation.
- Frequency bounds in spectrum and waterfall focus handling.
- The AGC flag stayed out of sync with manual gain on single-tuner devices.
- Body panel specs were rendered without a visibility check.

## [0.3.0] - 2026-06-27

### Added

- **Command Rail** (`1`, and now the default view): a left instrument rail with
  a segmented frequency hero, an analog S-meter, the HUNT / MONITOR / BENCH mode
  tabs whose lead card follows what you are doing, recall slots with live
  activity pips, and a SIGNAL zone where SNR, PWR, NF and SAT each ride their
  own braille trace beside the value.
- **Lab RF rebuilt as a front-end bench** (`6`): RF Diagnostics (gain lineup,
  staging, Friis noise figure, sensitivity, verdict), a Gain-Staging Level
  Diagram tracing signal and noise through ANT, LNA, MIX, VGA and ADC, and an
  ADC Loading panel with a signed-sample histogram and a modeled linearity card.
  Focus with `D`, `A` to auto-stage the gain, space to freeze the bench.
- **Lab IQ redrawn**: analog null meters where centre is ideal and the needle
  shows deviation, paired with a persistence constellation whose fitted ellipse
  reports amplitude imbalance as stretch and phase imbalance as tilt.
- Cascaded RF chain modelling, Friis noise figure and linearity metrics in
  `signal/`.
- A live Image-Rejection Scope with auto-tracking carrier and image markers, and
  manual pinning with `M`.
- One-shot auto-gain and AGC-lite tracking behind the RF bench focus mode.

### Changed

- Panels self-adjust their spacers, so a stack breathes or compresses to the
  terminal height instead of clipping.
- Noise-figure colour thresholds are bound to the live NF measurement.
- The noise figure label reads FLR for consistency.
- RF diagnostics and noise bars share the `gain_bar_colored` widget.

### Fixed

- Waterfall frame averaging and row reads survive a change in bin count.
- Frequency mapping drift and signed image suppression in the IQ path.
- The clip row shifted the layout vertically; it now sits in the SAT padding
  slot.
- IQ diagnostics sparkline overflow, with a responsive chip fallback.
- The Image-Rejection Scope left an empty gap instead of taking the height.
- Gain calculation uses ADC peak levels.

## [0.2.0] - 2026-06-23

First tagged release. The point where the TUI became feature-complete and
sdrtop stopped being a one-radio program.

### Added

- **RTL-SDR support** (R820T, R828D, E4000) alongside the HackRF One, behind the
  `SdrDevice` abstraction. Both radios share the same RX, FFT and UI pipeline,
  in normal RX and in observer mode. A device picker appears when more than one
  is attached, and `--device hackrf|rtlsdr` pins one.
- **Observer mode**: when another process holds the radio, sdrtop falls back to
  sysfs-derived information rather than refusing to start.
- The preset and layout engine, preset hotkeys `[1]` to `[0]`, the lab presets,
  the micro field views, and structural panel-focus routing.
- Native wideband sweep (`lab_sweep`, `micro_sweep`) with runtime boundary
  adjustment.
- Spectrum and waterfall, the IQ constellation with braille phosphor density
  layers, reference grids and covariance ellipses, and the IQ diagnostics panel
  with analog null meters.
- Real-time streaming timing diagnostics, session jitter-peak tracking, and
  CPU/RSS metrics.
- Radio math: minimum detectable signal, PAPR, DC spike tracking in dBFS,
  image rejection ratio, wavelength and antenna metrics.
- Config file with atomic save on quit, and the CLI flags that override it.

[Unreleased]: https://github.com/musithang/sdrtop/compare/v0.8.6...HEAD
[0.8.6]: https://github.com/musithang/sdrtop/compare/v0.8.5...v0.8.6
[0.8.5]: https://github.com/musithang/sdrtop/compare/v0.8.4...v0.8.5
[0.8.4]: https://github.com/musithang/sdrtop/compare/v0.8.3...v0.8.4
[0.8.3]: https://github.com/musithang/sdrtop/compare/v0.8.2...v0.8.3
[0.8.2]: https://github.com/musithang/sdrtop/compare/v0.8.1...v0.8.2
[0.8.1]: https://github.com/musithang/sdrtop/compare/v0.8.0...v0.8.1
[0.8.0]: https://github.com/musithang/sdrtop/compare/v0.7.4...v0.8.0
[0.7.4]: https://github.com/musithang/sdrtop/compare/v0.7.3...v0.7.4
[0.7.3]: https://github.com/musithang/sdrtop/compare/v0.7.2...v0.7.3
[0.7.2]: https://github.com/musithang/sdrtop/compare/v0.7.1...v0.7.2
[0.7.1]: https://github.com/musithang/sdrtop/compare/v0.7.0...v0.7.1
[0.7.0]: https://github.com/musithang/sdrtop/compare/v0.6.9...v0.7.0
[0.6.9]: https://github.com/musithang/sdrtop/compare/v0.6.8...v0.6.9
[0.6.8]: https://github.com/musithang/sdrtop/compare/v0.6.7...v0.6.8
[0.6.7]: https://github.com/musithang/sdrtop/compare/v0.6.6...v0.6.7
[0.6.6]: https://github.com/musithang/sdrtop/compare/v0.6.5...v0.6.6
[0.6.5]: https://github.com/musithang/sdrtop/compare/v0.6.4...v0.6.5
[0.6.4]: https://github.com/musithang/sdrtop/compare/v0.6.3...v0.6.4
[0.6.3]: https://github.com/musithang/sdrtop/compare/v0.6.2...v0.6.3
[0.6.2]: https://github.com/musithang/sdrtop/compare/v0.6.1...v0.6.2
[0.6.1]: https://github.com/musithang/sdrtop/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/musithang/sdrtop/compare/v0.5.1...v0.6.0
[0.5.1]: https://github.com/musithang/sdrtop/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/musithang/sdrtop/compare/v0.4.2...v0.5.0
[0.4.2]: https://github.com/musithang/sdrtop/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/musithang/sdrtop/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/musithang/sdrtop/compare/v0.3.5...v0.4.0
[0.3.5]: https://github.com/musithang/sdrtop/compare/v0.3.0...v0.3.5
[0.3.0]: https://github.com/musithang/sdrtop/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/musithang/sdrtop/releases/tag/v0.2.0
