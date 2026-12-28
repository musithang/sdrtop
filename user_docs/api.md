# The monasd API

<!-- Generated from the source by crates/monasd/src/api_doc.rs. Do not edit:
     MONAS_WRITE_API=1 cargo test -p monasd api_reference writes it anew. -->

← [monasd](monas/monasd.md)

---

This page is written by a test, from the code that serves the API: the
routes from the router, every field from the type it is serialised from,
each description from the comment above it in the source. If the two ever
disagree, the test fails before a release does. So everything here is true
of the version it came with, and a little dry, because I didn't write it.
[monasd](monas/monasd.md) is the page with the context, the token and examples.

Everything is under `http://ADDR/v1`, JSON in and out. Off loopback every
request carries `Authorization: Bearer TOKEN`.

**Contents:** [Conventions](#conventions) · [Routes](#routes) ·
[Commands](#commands) · [Events](#events) · [Types](#types)

## Conventions

**A reading** is `{"value": ...}` or `{"absent": "why"}`, never a bare
number: a figure the screen would dash arrives as the reason it is missing,
so no client can read it as zero. Written below as *X or absent*.

**A group** is a set of readings with its testimony beside them: the
object has a `testimony` key, and the group's own fields at the same level.
Written below as *group of X*.

**`?since=N`** on a list leaves out the entries numbered `N` and below, so a
client that polls is sent each entry once.

**`null`** is a field that has nothing to say for this entry, for the reason
its description gives: a message with no locator, a stage with no measured
dB here, a header that could not be read.

**The testimony** of a group:

| Field | Type | |
|---|---|---|
| `at_unix_ms` | integer or null | When it was measured, in milliseconds since the Unix epoch: for a reader on another machine. Reported as stamped; never used to decide staleness, which runs on the monotonic clock. |
| `stale` | boolean | Whether it has stopped being live, by its `Staleness` rule. |
| `feed_loss` | boolean | Whether the feed lost samples inside the span it covers, by its `FeedSpan`: its counts are then lower bounds. |
| `absent` | string or null | Why there is no value, where there is none. |

## Routes

| Route | What it serves | Returns |
|---|---|---|
| `GET /v1/health` | Whether the radio is delivering, and which radio, where, doing what; the samples lost this session, split as the timing bench splits them; each sample feed's own account; and what the process costs the machine. | [`Health`](#health) |
| `GET /v1/radios` | The radios found at start, verified or reasoned, and which one runs. | list of [`server::Radio`](#serverradio) |
| `GET /v1/config` | The engine's blocks of the config as they would be saved now. Only the engine's: the server's own block, with its token, is not among them, so there is nothing to withhold. | the engine's blocks of the config, as JSON |
| `GET /v1/snapshot` | Everything the engine reads: each reading a value or the reason it has none, each group with its testimony. Built from a copy of the state, so the engine's lock is held only for the copy. | [`Snapshot`](#snapshot) |
| `GET /v1/provenance` | Where the measurements come from: the same fields an export's header carries, by the same names. | an object: `monas` (the version) and each header field by name, as text |
| `GET /v1/spectrum` | The latest spectrum frame with its testimony, or why there is none. Its own route, so a client that wants the figures is not sent thousands of bins with every snapshot. | group of [`spectrum::Frame`](#spectrumframe) or absent |
| `GET /v1/pager` | The pages the pager shows, as it shows them: masked, only the kind and length; answering one address, only that address's. | group of [`Pages`](#pages) |
| `GET /v1/adsb` | The aircraft heard, each field with the age of the frame that said it, where to look for each from the station, and when a straight course brings each closest, labelled as the forecast it is. | group of [`Aircraft`](#aircraft) |
| `GET /v1/ft8` | The FT8 decodes held, each with what it measured beside what it said: the CSV export's account, as JSON. | group of [`Decodes`](#decodes) |
| `GET /v1/doppler` | The doppler lab's rows newer than `since`, each carrier's and the differential's, with what every frequency is relative to. | group of [`Doppler`](#doppler) |
| `GET /v1/floor` | The floor lab's exposure: its depth, the band in cells, the lines chance does not explain and the grids they fall on, relative to a floor it names. | group of [`Floor`](#floor) |
| `GET /v1/listen` | What is listened to and what was heard: the listening frequency and the radio's centre apart, the channel's level over its own noise, the squelch and why, and where the sound stands on its way out. | group of [`Listen`](#listen) |
| `GET /v1/listen/watch` | A band watched whole: every channel's level over the band's floor, the conversations heard with their codes where the listener measured them, the band's spectrum and its last minute, and how the listener follows. | group of [`Watch`](#watch) |
| `GET /v1/listen/shortwave` | The shortwave screen: the broadcasting bands where the listener is, the stations of the band watched (each carrier heard, and what the schedule has on it, kept apart), the listened station's card, and the clock with the schedule's season. | group of [`Shortwave`](#shortwave) |
| `GET /v1/listen/ham` | The ham voice screen: the amateur bands and the voices found on each, the watched band's voice segment by the plan of the station's Region, each signal in it (a voice, or a carrier or data, which are not), the listened frequency's last two minutes and its overs, the beacons on a clock checked against the air, and the light where the station is. | group of [`Ham`](#ham) |
| `GET /v1/listen/airband` | The airband screen: the airports near the station, the watched desk's frequencies each with its level or why it has none, the radio's window, every over kept this session, the one playing back, and who is heard. | group of [`Airband`](#airband) |
| `GET /v1/listen/noaa` | The weather radio screen: NOAA Weather Radio's seven channels, each with its level, its last hour and the transmitter it likely is, and every alert read on any of them this session. | group of [`Noaa`](#noaa) |
| `POST /v1/listen/recording` | Record what is listened to into the recordings folder: a WAV of the sound before the volume, and a journal of every tuning and loss in it, answered as a command is. | Response |
| `POST /v1/listen/recording/stop` | Stop the sound recording, writing what was taken: answered as a command is. | Response |
| `GET /v1/net/band` | The 2.4 GHz band's occupancy, one megahertz to a cell: the occupancy export's account, unobserved cells unobserved rather than zero. | group of [`Band`](#band) or absent |
| `GET /v1/net/census` | The census of transmitters, in the panel's order, addresses shown as the panel shows them: the census export's account. | group of [`Census`](#census) |
| `GET /v1/net/ble` | The LE 1M and 2M packet list as it is showing, newest first, each with what was measured of it: the BLE export's account. `?since=N` sends only packets numbered after `N`. | group of [`Packets`](#packets) |
| `GET /v1/net/coded` | The LE Coded packet list, the same way. | group of [`Packets`](#packets) |
| `GET /v1/net/bt` | The classic Bluetooth hits kept, oldest first: the BR/EDR export's account. | group of [`Hits`](#hits) |
| `GET /v1/net/fer` | The frame error rate against SNR, all traffic and each device: the FER export's account. | group of [`Fer`](#fer) |
| `GET /v1/net/wifi/survey` | The Wi-Fi survey: each channel's busy share over its visits, its airtime by family, and which channel is least busy or why none can be named yet. | group of [`Survey`](#survey) |
| `GET /v1/net/wifi/frames` | The Wi-Fi frames heard on the radio's centre, newest first, worded as the Frames list words them. `?since=N` sends only frames after `N`. | group of [`Frames`](#frames) |
| `GET /v1/net/wifi/airtime` | The locked channel's airtime: its share, who spent it, and the rhythm of the gaps. | group of [`Airtime`](#airtime) |
| `GET /v1/net/wifi/paths` | The path from one router to the antenna, read from its 802.11b beacons: how much it is changing now, how far it is from the picture kept, and each second of the last five minutes. `?since=N` sends only the seconds after second `N`. | group of [`Paths`](#paths) |
| `POST /v1/recording` | Start a SigMF recording into the recordings folder, named by the time, with `{"seconds": .., "gigabytes": ..}` in place of the config's limits where given: answered as a command is. | [a reply](#commands) |
| `POST /v1/recording/stop` | Stop the recording running, keeping every block already captured: answered as a command is. | [a reply](#commands) |
| `GET /v1/recordings` | The recordings in the recordings folder, oldest first. Their data stays on this machine; their metadata is one route further. | `Listing` |
| `GET /v1/recordings/{name}` | One recording's `.sigmf-meta`, by the name the listing gives it: what it holds, where its samples are missing and why, and how it ended. | the recording's `.sigmf-meta`, as JSON; 404 for a name the folder does not hold |
| `POST /v1/export` | Write the CSV export of what the engine computes, as the terminal's export key does: NET's six files in a NET mode, the FT8 decodes in an FT8 mode, into the folder the recordings go to. Answered as a command is, each file named with its rows. | [a reply](#commands) |
| `POST /v1/command` | One command, answered: 200 when applied, 422 with the reason when not. | [a reply](#commands) |
| `GET /v1/events` | The events, as they happen, one JSON message each. | [a WebSocket of events](#events) |

## Commands

`POST /v1/command` takes one command as JSON, named by its `command` field. It is answered `200` with `{"reply": "applied", ...}` when it was done, or `422` with `{"reply": "refused", "reason": ...}` when it was not, and then nothing was changed.

| Name | Fields | |
|---|---|---|
| `"command": "tune"` | `hz`: integer | Tune to this frequency. |
| `"command": "sample_rate"` | `hz`: number | Run at this sample rate (on a swept analyser, this span). |
| `"command": "gain"` | `stage`: string<br>`db`: number | Set one gain stage, by the name the radio gives it. |
| `"command": "gains"` | `values`: list of number | Set every gain stage at once, front to back. |
| `"command": "agc"` | `on`: boolean | Switch the tuner's own AGC. |
| `"command": "boost"` | `on`: boolean | Switch the front-end boost: an amplifier, or the tuner's automatic gain, whichever the radio's boost is. |
| `"command": "reset"` |  | Back to the radio's own defaults: rate, gains, frequency, boost off. |
| `"command": "set_mode"` | `section`: string<br>`view`: string | Compute what this view in this section asks for, by the terminal's own names for both. |
| `"command": "stream"` | `on`: boolean | Stream from the radio, or stop. |
| `"command": "dc_block"` | `on`: boolean | Take the DC offset out of the samples the spectrum, the demodulator and the constellation see; the statistics stay on the raw samples. |
| `"command": "device_option"` | `id`: string<br>`choice`: string | Set one of the radio's own options, by its id, to one of its choices. |
| `"command": "addresses"` | `show`: string | Show addresses `full`, by registrant (`oui`) or `masked`, on every screen and in every export and API answer alike. |
| `"command": "pager"` | `masked`: boolean<br>`mine`: integer or null | The pager's view: text `masked` to its kind and length, and the one address it answers to (`mine`, none for every address). |
| `"command": "doppler"` | `carriers`: list of [`CarrierSetting`](#carriersetting) | The carriers the doppler lab watches, one to four, each with its span and resolution (the ionosphere's when left out); the first is the one the others are differenced against. |
| `"command": "floor"` | *(the fields of)* [`FloorSetting`](#floorsetting) | The floor lab's bin width, and a span to serve at full resolution; an exposure under way starts again when the width changes. |
| `"command": "floor_reset"` |  | Start the floor's exposure again, from nothing. |
| `"command": "listen"` | *(the fields of)* [`ListenSetting`](#listensetting) | Listen to a channel: this mode at this frequency, anywhere in the captured span. The radio is retuned, and the reply says where, when the channel leaves the span or sits on its centre. |
| `"command": "listen_off"` |  | Stop listening. |
| `"command": "squelch"` | *(the fields of)* [`SquelchSetting`](#squelchsetting) | What opens the squelch. |
| `"command": "volume"` | `level`: number<br>`muted`: boolean | The sound's level, from silence at 0 to full scale at 1, and whether it is muted. |
| `"command": "denoise"` | `on`: boolean | The noise reduction on the voice modes (AM, sync AM, LSB, USB), on or off; on to begin with. |
| `"command": "audio_sink"` | *(the fields of)* [`SinkSetting`](#sinksetting) | Send the sound somewhere besides the speakers, or stop. |
| `"command": "watch"` | `band`: string or null<br>`at_hz`: integer or null | Watch a band whole, by its id ("pmr446"), or stop watching (left out). The radio moves to hold the band clear of DC, and the listener goes to its first channel. An amateur band ("ssb_20") is watched over its voice segment for the station's Region, the listener put on `at_hz` when given, else on the strongest voice once one is found. |
| `"command": "follow"` | `mode`: [`FollowMode`](#followmode) | Whether the listener follows whoever talks on the watched band, or stays locked where it is. |
| `"command": "skip"` | `channel`: integer<br>`skipped`: boolean | Never follow a channel of the watched band (by its index, from 0), or follow it again. |
| `"command": "airport"` | `ident`: string or null | Watch an airport's frequencies on the airband, by its ident ("LOWW"); left out, the nearest to the station's position, or with no position the airband whole around 121.500 MHz. The radio moves to hold the most of them, and the listener goes to the heaviest role. |
| `"command": "custom"` | `hz`: integer or null | Add the listener's own frequency to the airport watched, Hz (an airband channel, or its 8.33 kHz name: 118035000), and listen there, locked; the radio moves to hold it first. Left out, the own frequency goes. Another airport drops it. |
| `"command": "play_over"` | `id`: integer | Play an over of the session back in place of live, by its id. |
| `"command": "play_back"` |  | Play back the over before the one last played, or the newest. |
| `"command": "play_alert"` | `id`: integer or null | Play the message kept after an alert of NOAA Weather Radio, in place of live, by its id; left out, the newest. One still read out is played on to its end. |
| `"command": "play_earlier"` | `back_s`: number<br>`for_s`: number or null | Play the listened frequency's sound again in place of live, from `back_s` seconds ago, for `for_s` seconds (left out, up to now). |
| `"command": "live"` |  | Back to live, whatever is playing. |
| `"command": "scan"` | `on`: boolean | Visit every amateur band the radio can watch, a few seconds each, the listener with it, then return to the band and the tuning it began from; off, return at once. A watch, a listen, an airport or a frequency asked for meanwhile ends it where it is. |
| `"command": "path_router"` | `address`: string | Follow the path from this router, by its address as `/v1/net/wifi/paths` lists it, or in full. |
| `"command": "path_picture"` |  | Keep a new picture of the path followed: what it is held against starts again from here. |

The reply:

| Name | Fields | |
|---|---|---|
| `"reply": "applied"` | `detail`: string | Done; what the radio is now set to. |
| `"reply": "refused"` | `reason`: string | Not done, and why. Nothing was changed. |

## Events

`GET /v1/events` opens a WebSocket that sends one JSON message per event, each as it is delivered to this client:

| Field | Type | |
|---|---|---|
| `event` | [`Event`](#events) |  |
| `lost_before` | integer | Events this client missed, its queue full, just before this one. |

The event, named by its `event` field:

| Name | Fields | |
|---|---|---|
| `"event": "applied"` | `command`: [`Command`](#commands)<br>`reply`: [`Reply`](#commands) | A command was decided and answered, by whoever sent it. |
| `"event": "log"` | `at_epoch_secs`: integer<br>`level`: [`LogLevel`](#loglevel)<br>`text`: string | A line was added to the log. |
| `"event": "gap"` | `at_unix_ms`: integer<br>`samples`: integer<br>`driver`: integer<br>`monas`: integer | Samples went missing from the stream, split by whose loss it was: the driver's, before the engine saw them, or the engine's own intake. |
| `"event": "stale"` | `stale`: boolean | The radio stopped delivering (`stale: true`) or started again. |
| `"event": "outage"` | `from_unix_ms`: integer<br>`to_unix_ms`: integer<br>`reason`: string | The radio was gone, from when its stream stopped by itself to when it streamed again: one gap with its length and its cause, so an hour without the radio is never read as a quiet hour. |

## Types

### Health

How the radio and the process are doing.

| Field | Type | |
|---|---|---|
| `radio` | string | The radio's name. |
| `streaming` | boolean |  |
| `stale` | boolean | Whether its readings have stopped being live. |
| `frequency_hz` | integer |  |
| `sample_rate_hz` | number |  |
| `view` | string | The view whose work the engine does. |
| `lost_samples` | [`LostSamples`](#lostsamples) | Samples lost this session, and whose loss each was. |
| `feeds` | [`Feeds`](#feeds) | Each sample feed's refusals: blocks it had no room for. |
| `process` | [`Process`](#process) |  |

### server::Radio

One radio found, as the API lists it.

| Field | Type | |
|---|---|---|
| `label` | string |  |
| `backend` | string | The backend, spelled as `--device` takes it. |
| `serial` | string or null |  |
| `verified` | boolean | Written with this radio on the bench, rather than reasoned from a library's headers (POLICY rule 1). |
| `open` | boolean | The one this engine runs. |

### Snapshot

Everything the engine reads, at one moment.

| Field | Type | |
|---|---|---|
| `at_unix_ms` | integer | When the snapshot was taken, milliseconds since the Unix epoch. |
| `monas` | string | The engine's version. |
| `mode` | string | What the engine computes: the name of the view whose work it does. |
| `radio` | group of [`view::Radio`](#viewradio) |  |
| `signal` | group of [`Signal`](#signal) |  |
| `iq` | group of [`Iq`](#iq) |  |
| `vitals` | group of [`Vitals`](#vitals) |  |
| `record` | group of [`Recording`](#recording) or absent |  |
| `pager` | group of [`Pager`](#pager) |  |
| `adsb` | group of [`Adsb`](#adsb) |  |
| `ft8` | group of [`Ft8`](#ft8) |  |
| `demod` | group of [`Demod`](#demod) |  |
| `net` | group of [`Net`](#net) |  |

### spectrum::Frame

One spectrum frame.

| Field | Type | |
|---|---|---|
| `center_hz` | integer |  |
| `start_hz` | number | The frequency of the axis's start, Hz. |
| `sample_rate_hz` | number |  |
| `enbw_hz` | number | The noise-equivalent bandwidth of one bin: the resolution bandwidth every bin's power was measured in. |
| `axis` | string | `fft_bins` (bin `i` covers `[start + i*w, start + (i+1)*w)`) or `measured_points` (point `i` is the power at `start + i*w`). |
| `noise_floor_dbfs` | number |  |
| `bins_dbfs` | list of number | Power per bin, dBFS, from the axis's start. |

### Pages

The pages, for their own route.

| Field | Type | |
|---|---|---|
| `masked` | boolean |  |
| `mine` | integer or null |  |
| `pages` | list of [`PageView`](#pageview) | Oldest first, each with its number; `since` leaves out the ones numbered up to it. |

### Aircraft

The aircraft, for their own route and for the screen.

| Field | Type | |
|---|---|---|
| `aircraft` | list of [`Plane`](#plane) |  |

### Decodes

The decodes, for their own route.

| Field | Type | |
|---|---|---|
| `decodes` | list of [`Decode`](#decode) | Oldest first; `since` leaves out the ones numbered up to it. |
| `note` | string or null | What the list cannot hold or no longer holds, when that is anything. |

### Doppler

The doppler lab's readings, for their route.

| Field | Type | |
|---|---|---|
| `relative_to` | string | What every frequency here is relative to. |
| `carriers` | list of [`CarrierView`](#carrierview) |  |
| `differential` | list of [`DiffView`](#diffview) | Oldest first; free of our oscillator. |
| `differential_refused` | string or null | Why there is no differential, when there cannot be one. |
| `missed` | integer | Rows newer than `since` the history had already let go: a client polling too slowly is told what it missed rather than handed a gap. |
| `feed` | [`pager::Feed`](#pagerfeed) |  |

### Floor

The floor lab's readings, for their route.

| Field | Type | |
|---|---|---|
| `relative_to` | string | What every level here is relative to. |
| `exposure_s` | number | The frames summed, as seconds of signal. |
| `frames` | integer |  |
| `dropped` | integer | Frames a gap cut short and threw away, this exposure. |
| `restarts` | integer | Exposures started again, and why the last one was. |
| `last_restart` | string or null |  |
| `depth_db` | number | How far down the exposure sees, dB: `10·log10(1 + 1/√frames)`. |
| `bin_hz` | number | The bin width delivered, Hz. |
| `span` | [`Span`](#span) | The band examined. |
| `overview` | list of [`CellView`](#cellview) | The band in at most 4096 cells. |
| `lines` | list of [`floor::LineView`](#floorlineview) | Strongest first. |
| `lines_left_out` | integer | Lines past the cap, weaker than every one listed. |
| `grids` | list of [`GridView`](#gridview) |  |
| `zoom` | [`ZoomView`](#zoomview) or absent |  |
| `feed` | [`pager::Feed`](#pagerfeed) |  |

### Listen

The listening readings, for their route.

| Field | Type | |
|---|---|---|
| `tuned` | [`Tuned`](#tuned) or absent | What is listened to, as the last listen command set it. |
| `centre_hz` | integer | The radio's centre, Hz. |
| `level` | [`ChannelLevel`](#channellevel) or absent | The channel's power and noise, once measured. |
| `squelch` | [`SquelchView`](#squelchview) or absent | Whether the squelch is open, and why. |
| `stereo` | boolean or absent | Whether left and right differ: a broadcast whose pilot is locked. |
| `pilot_hz` | number or absent | The broadcast pilot's deviation, Hz, while it is followed. |
| `gain_db` | number or absent | What the AM demodulator added to bring the carrier to full scale, dB. |
| `tone_hz` | number or absent | The CTCSS tone on the channel, Hz. |
| `sync` | [`CarrierLock`](#carrierlock) or absent | Sync AM's loop on the carrier. |
| `notched_hz` | list of number or absent | The steady carriers a sideband's notch takes out of the sound, Hz of the sound; empty while it takes none. |
| `blanked` | number or absent | The share of the last block the noise blanker cut out of the radio's stream, 0 to 1. |
| `peak_dbfs` | number or absent | The loudest sample of the last block's sound after the squelch, dB under full scale. |
| `volume` | number | The sound's level, from silence at 0 to full scale at 1. |
| `muted` | boolean | Whether the sound is muted, whatever the volume. |
| `denoise` | boolean | Whether the voice modes' noise reduction is switched on. |
| `output` | [`OutputView`](#outputview) | Where the sound stands on its way out. |
| `sinks` | list of [`SinkView`](#sinkview) | Where the sound goes; empty when nowhere. |
| `rds` | [`RdsView`](#rdsview) or absent | RDS on the channel listened to. |
| `names` | list of [`NameView`](#nameview) | The names read whole on this run, by frequency, lowest first. |
| `sound_spectrum` | [`SoundSpectrum`](#soundspectrum) or absent | What you hear, drawn. |
| `feed` | [`pager::Feed`](#pagerfeed) | The listening feed's account: each gap a fade in the sound. |

### Watch

The band watch.

| Field | Type | |
|---|---|---|
| `band` | string or absent | The band's name. |
| `since_unix_ms` | integer or null | When the watch of this band began, milliseconds since the Unix epoch; null while none is watched. |
| `follow` | [`FollowMode`](#followmode) | Whether the listener follows whoever talks. |
| `listened` | integer or absent | The index of the channel listened to. |
| `open_db` | number | The level a channel lights at, dB over the band's floor: the SNR squelch's, else 12. |
| `lit_at_default` | boolean | Whether `open_db` is the 12 dB default, because the squelch is off or on a tone and gives no level. |
| `hold_left_s` | number or null | How much longer the channel just heard is held for its reply, seconds; null when nothing is held. |
| `outside_window` | boolean | Whether the radio has moved so that none of the band is in its window. |
| `channels` | list of [`ChannelReading`](#channelreading) | Every channel of the band, lowest first. |
| `calls` | list of [`CallReading`](#callreading) | The conversations, the latest activity first. |
| `spectrum` | [`BandSpectrum`](#bandspectrum) or absent | The band's spectrum and its last minute. |

### Shortwave

The shortwave screen's readings.

| Field | Type | |
|---|---|---|
| `band` | string or absent | The shortwave band watched. |
| `place` | [`Place`](#place) or absent | Where the listener is. |
| `bands` | list of [`BandTile`](#bandtile) | The bands allocated to broadcasting where the listener is, and the tropical ones marked; every band without a position. |
| `stations` | list of [`StationRow`](#stationrow) | The band's raster frequencies heard, scheduled or listened to, by frequency. |
| `now` | [`NowCard`](#nowcard) or absent | The station listened to. |
| `clock` | [`ClockReading`](#clockreading) | The time, and the schedule's season. |

### Ham

The ham voice screen's readings.

| Field | Type | |
|---|---|---|
| `band` | string or absent | The amateur band watched. |
| `place` | [`HamPlace`](#hamplace) or absent | Where the listener is, and whose band plan is used. |
| `bands` | list of [`HamTile`](#hamtile) | Every amateur band, lowest first. |
| `segment` | [`SegmentReading`](#segmentreading) or absent | The watched band's voice segment. |
| `now` | [`HamNow`](#hamnow) or absent | The frequency listened to. |
| `voices` | list of [`SignalRow`](#signalrow) | The signals found in the segment, lowest first. |
| `beacons` | [`BeaconBoard`](#beaconboard) or absent | The band's beacons. |
| `clock` | [`HamClock`](#hamclock) | The time, and the light where the listener is. |

### Airband

The airband screen.

| Field | Type | |
|---|---|---|
| `airport` | [`AirportName`](#airportname) or absent | The airport watched; absent while the airband is watched whole. |
| `airports` | list of [`NearAirport`](#nearairport) or absent | The airports offered near the station: those a controller answers at first, then those with flight information, then the rest, each the nearer first. A closed field is never offered. |
| `airports_within` | integer or null | How many open airports lie within reach, offered or not; absent with no position. |
| `reach_km` | number | How far from the station airports are offered, km. |
| `own_mhz` | number or null | The listener's own frequency added to the desk, MHz as typed: its line is the desk's last, of kind `CUSTOM`. None while there is none. |
| `desk` | list of [`DeskLine`](#deskline) | The desk's frequencies in its order. |
| `window` | [`AirWindow`](#airwindow) or absent | What the radio hears clear of its filter's slopes. |
| `spectrum` | [`AirSpectrum`](#airspectrum) or absent | The live spectrum over the watched frequencies. |
| `outside_window` | string or null | Why none of the desk is heard, when the radio's window holds none of it, and how to bring it back. |
| `overs` | list of [`AirOver`](#airover) | Every over kept, newest first. |
| `remembered_since_unix_ms` | integer or null | When the oldest over kept began, milliseconds since the Unix epoch, once the ceiling has let any go; null while the whole session is kept. |
| `playback` | [`AirPlayback`](#airplayback) or absent | The over playing back in place of live; absent, "live", while none. |
| `listening` | [`AirListening`](#airlistening) or absent | Who is heard now. |
| `follow` | [`FollowMode`](#followmode) | Whether the listener follows whoever talks. |
| `hold_left_s` | number or null | How much longer the channel just heard is held for its reply, seconds; null when nothing is held. |
| `source` | [`AirSource`](#airsource) | Where the airports and their frequencies come from. |

### Noaa

The seven channels.

| Field | Type | |
|---|---|---|
| `listened` | integer or absent | The number of the channel listened to. |
| `strongest` | integer or absent | The number of the strongest channel heard. |
| `channels` | list of [`NoaaChannel`](#noaachannel) |  |
| `listed` | list of [`Listed`](#listed) or absent | Every transmitter listed within reach of the station, nearest first: what is there, whether it is heard or not. |
| `alerts` | list of [`Alert`](#alert) | Every alert heard this session, on any channel, newest first. |
| `listing` | string | Whose list the transmitters are from. |
| `listing_fetched` | string | The day it was fetched. |

### Band

The band's occupancy, one megahertz to a cell.

| Field | Type | |
|---|---|---|
| `noise_dbfs` | number or null | The noise floor every cell was measured against, dBFS. |
| `window_s` | number | The length of one measuring window, seconds. |
| `cells` | list of [`Cell`](#cell) |  |

### Census

The census, for its own route.

| Field | Type | |
|---|---|---|
| `devices` | list of [`Device`](#device) |  |

### Packets

A packet list, for its route.

| Field | Type | |
|---|---|---|
| `note` | string or null | Why the list is not every packet, when it is not: held, filtered, narrowed to a kind; for LE Coded, which tests its columns are. |
| `packets` | list of [`Packet`](#packet) | Newest first, as on screen; `since` leaves out those numbered up to it. |

### Hits

The hits, for their route.

| Field | Type | |
|---|---|---|
| `note` | string | Where the header fields come from, and whether the session heard more than it keeps. |
| `hits` | list of [`Hit`](#hit) | Oldest first. |

### Fer

The curves, for their route.

| Field | Type | |
|---|---|---|
| `note` | string | What the counts are, and why a device's rate is a ceiling. |
| `bins` | list of [`Bin`](#bin) |  |

### Survey

The survey, for its route.

| Field | Type | |
|---|---|---|
| `refused` | string or null | Why Wi-Fi's receiver does not run, when it does not. |
| `channels` | list of [`Channel`](#channel) |  |
| `least_busy` | [`Verdict`](#verdict) |  |

### Frames

The frames, for their route.

| Field | Type | |
|---|---|---|
| `channel` | integer or null |  |
| `refused` | string or null |  |
| `heard_session` | integer | Frames heard this session, including those the list let go. |
| `frames` | list of [`wifi::Frame`](#wififrame) | Newest first; `since` leaves out those numbered up to it. |

### Airtime

The airtime views, for their route.

| Field | Type | |
|---|---|---|
| `channel` | integer or null | The channel the radio is locked on, when it is. |
| `share` | [`Share`](#share) or absent |  |
| `ledger` | list of [`Spent`](#spent) or absent |  |
| `rhythm` | [`RhythmView`](#rhythmview) or absent |  |

### Paths

The path from one router, for its route.

| Field | Type | |
|---|---|---|
| `channel` | integer or null | The channel the radio is locked on, when it is. |
| `networks` | list of [`Router`](#router) | In the order they were first heard. |
| `changing` | [`Changing`](#changing) or absent |  |
| `picture` | [`FromPicture`](#frompicture) or absent |  |
| `response` | list of [`Tone`](#tone) or absent | Over the last second: the whole way from the router to the antenna, both radios' filters in it. |
| `tones_mhz` | list of number | Where the tones of `difference_db` lie, from the channel's centre. |
| `seconds` | list of [`PathSecond`](#pathsecond) | Oldest first, at most five minutes; `since` leaves out those up to it. |

### CarrierSetting

One carrier to watch: its absolute frequency and its two settings.

| Field | Type | |
|---|---|---|
| `hz` | integer | The carrier's nominal frequency, Hz. |
| `span_hz` | number | The half-width watched around it, Hz: 25 when left out. |
| `resolution_hz` | number | The finest separation between two lines that is wanted, Hz: 0.1 when left out. |

### FloorSetting

What the floor is asked to do: its bin width, and an optional span to serve at full resolution.

| Field | Type | |
|---|---|---|
| `bin_hz` | number | The bin width, Hz: 0.25 to 10. |
| `zoom` | [`ZoomSpan`](#zoomspan) or null | A span served at full resolution, for a closer look. |

### ListenSetting

What is to be heard, as the listen command takes it.

| Field | Type | |
|---|---|---|
| `mode` | [`Demodulation`](#demodulation) | How the channel is turned into sound. |
| `hz` | integer | The listening frequency, Hz. |
| `bandwidth_hz` | number or null | The channel's width edge to edge, Hz; the mode's own when left out (AM and SAM 8 kHz, NFM 12.5 kHz, WFM 200 kHz, LSB and USB 2.7 kHz, CW 500 Hz). A sideband's passband starts 300 Hz from the carrier and is this wide. |
| `deemphasis_us` | integer or null | Broadcast FM's de-emphasis, 50 or 75 µs; 50 when left out, as Europe and most of the world transmit. Only WFM uses it. |

### SquelchSetting

What opens the squelch, as the squelch command takes it.

| Name | Fields | |
|---|---|---|
| `"by": "off"` |  | Always open. |
| `"by": "snr"` | `db`: number | Open while the channel stands `db` over its own noise. |
| `"by": "tone"` | `hz`: number | Open while this CTCSS tone, Hz, is on the channel; NFM only. |

### SinkSetting

Where the sound goes, as the audio_sink command takes it.

| Name | Fields | |
|---|---|---|
| `"sink": "udp"` | `on`: boolean<br>`to`: string or null<br>`stereo`: boolean or null | UDP datagrams as gqrx sends them: 48 kHz, signed 16-bit little-endian, the sound before the volume. `to` is `host:port`, 127.0.0.1:7355 when left out; `stereo` sends left and right interleaved, mono (their mean) when left out. |
| `"sink": "tcp"` | `on`: boolean<br>`listen`: string or null<br>`stereo`: boolean or null | The same bytes over TCP, to every client that connects, each behind a queue of its own so a slow one loses its own sound and stalls nobody. `listen` is `host:port`, 127.0.0.1:7356 (this machine only) when left out; `stereo` as for UDP. |

### FollowMode

Whether the listener follows whoever talks or stays where it is.

One of: `"follow"`, `"lock"`.

### LogLevel

Severity of a log line, used by the log panel to pick a status lamp + colour. Derived from the message text (see `LogLevel::infer`) so the ~86 existing `push_log` call sites keep working unchanged.

One of: `"info"`, `"ok"`, `"warn"`, `"error"`.

### LostSamples

Samples lost this session: by the driver before the engine saw them, or by the engine's own intake.

| Field | Type | |
|---|---|---|
| `all` | integer |  |
| `driver` | integer |  |
| `monas` | integer |  |

### Feeds

The sample feeds, each one's refusals.

| Field | Type | |
|---|---|---|
| `spectrum` | [`server::Feed`](#serverfeed) |  |
| `net` | [`server::Feed`](#serverfeed) |  |
| `pager` | [`server::Feed`](#serverfeed) |  |
| `ft8` | [`server::Feed`](#serverfeed) |  |
| `doppler` | [`server::Feed`](#serverfeed) |  |
| `floor` | [`server::Feed`](#serverfeed) |  |
| `listen` | [`server::Feed`](#serverfeed) |  |

### Process

What the process costs the machine.

| Field | Type | |
|---|---|---|
| `cpu_pct` | number |  |
| `rss_mb` | integer |  |

### view::Radio

The radio: which, where it is tuned, the gain chain, the boost, and the frequency reference its offsets are corrected by.

| Field | Type | |
|---|---|---|
| `name` | string |  |
| `serial` | string |  |
| `streaming` | boolean |  |
| `frequency_hz` | integer |  |
| `sample_rate_hz` | number |  |
| `stages` | list of [`Stage`](#stage) | Front to back, by the radio's own names. |
| `chain_db` | number or absent | The whole chain in dB, where every stage reads in dB here. |
| `boost` | [`Boost`](#boost) or absent |  |
| `reference` | [`Reference`](#reference) or absent |  |

### Signal

The signal's figures as the Lab benches print them: the frame taken at the last quarter-second tick, and channel power as the S-meter reads it.

| Field | Type | |
|---|---|---|
| `peak_to_nf_db` | number or absent |  |
| `channel_power_dbfs` | number or absent | Approximate: the S-meter's smoothed readout. |
| `occupied_bw_hz` | integer or absent | The carrier's, so a gap between bursts does not occupy the span. |
| `noise_floor_dbfs` | number or absent |  |

### Iq

The I/Q group's readings.

| Field | Type | |
|---|---|---|
| `dc_i` | number or absent |  |
| `dc_q` | number or absent |  |
| `dc_spike_dbfs` | number or absent | How tall the spike the DC makes in the spectrum is. |
| `dc_over_signal_db` | number or absent | How far the DC stands over (positive) or under the signal's rms. |
| `gain_imbalance_db` | number or absent |  |
| `phase_imbalance_deg` | number or absent |  |
| `image_rejection` | [`Irr`](#irr) or absent |  |
| `lo_offset_hz` | integer | Where the LO sits, Hz from the centre: zero on a radio that mixes straight to 0 Hz, where the DC above is the LO's leak. |
| `lo_level_dbfs` | number or absent | The spectrum's level at an LO off the centre. |
| `corrected_by` | string or null | Who corrected DC and balance before the engine saw the samples, when someone did: the readings are what is left. |
| `dc_block_on` | boolean |  |
| `correction_applied` | boolean |  |

### Vitals

The vitals group's readings.

| Field | Type | |
|---|---|---|
| `drops_per_s` | integer or absent |  |
| `lost_session` | [`Lost`](#lost) or absent | Samples lost this session, and whose loss each was. |
| `radio_drops` | [`RadioDrops`](#radiodrops) or absent | What the radio dropped in itself before anything reached the host, where it keeps such a count: no hole in the stream shows these. |
| `adc_saturation_pct` | number or absent |  |
| `adc_saturation_peak_pct` | number or absent |  |
| `cpu_pct` | number |  |
| `rss_mb` | integer |  |
| `usb_errors_session` | integer |  |
| `throughput` | [`Throughput`](#throughput) or absent |  |
| `fft_queue_peak_pct` | number or absent | How full the spectrum feed's queue got, at its fullest lately. |
| `fft_blocks_dropped` | [`Dropped`](#dropped) or absent | Blocks the spectrum feed had no room for: frames never drawn. |

### Recording

One recording's account.

| Field | Type | |
|---|---|---|
| `file` | string | The `.sigmf-data` file's name; its `.sigmf-meta` sits beside it. |
| `running` | boolean |  |
| `rate_hz` | number |  |
| `pairs` | integer |  |
| `bytes` | integer |  |
| `lost` | integer | Pairs missing from the file, of every cause. |
| `short` | number or null | The fraction of its rate the radio did not deliver without saying so, once that is past the recording's tolerance. |
| `radio_drops` | integer or null | Drops the radio counted in itself while recording, where it keeps such a count. |
| `ended` | string or null | Why it ended; none while it runs. |

### Pager

The pager's summary, for the snapshot.

| Field | Type | |
|---|---|---|
| `received_session` | integer | Pages received this session, including any the inbox let go. |
| `held` | integer | Pages held, and of those the ones shown. |
| `shown` | integer |  |
| `locked_baud` | integer or null | The rate a receiver is locked at now: a transmission is being read. |
| `masked` | boolean |  |
| `mine` | integer or null | The address the pager answers to; none for every address. |
| `feed` | [`pager::Feed`](#pagerfeed) |  |

### Adsb

The receiver's summary, for the snapshot.

| Field | Type | |
|---|---|---|
| `readiness` | string | `waiting`, `listening`, `wrong_centre` or `unsupported_rate`. |
| `readiness_detail` | string or null | What to do about it, in words, when it is not listening. |
| `received_session` | integer | Frames accepted this session, including any let go. |
| `tracked` | integer | Aircraft heard within the time they are kept, each at least twice. |
| `placed` | integer | Aircraft with a fresh position. |
| `funnel` | [`Funnel`](#funnel) |  |
| `feed` | [`pager::Feed`](#pagerfeed) |  |

### Ft8

The decoder's summary, for the snapshot.

| Field | Type | |
|---|---|---|
| `decoding` | boolean | Whether a cycle is being decoded now. |
| `decoded_session` | integer |  |
| `held` | integer | Decodes held, at most the newest few hundred. |
| `clock` | [`ClockVerdict`](#clockverdict) or absent | The clock as the band hears it: the decodes' median time offset. |
| `last_cycle` | [`Cycle`](#cycle) or absent |  |
| `feed` | [`pager::Feed`](#pagerfeed) |  |

### Demod

The demodulator's group's readings.

| Field | Type | |
|---|---|---|
| `running` | boolean | Whether blocks are being given to the demodulator at all. |
| `offset_hz` | integer | The channel's centre, Hz from the tuned frequency. |
| `channel_rate_hz` | number or absent | The rate the channel lands on after decimation. |
| `forced` | string or null | The demodulator forced in place of the classifier's choice, if one is. |
| `fm` | [`Fm`](#fm) or absent |  |
| `am` | [`Am`](#am) or absent |  |
| `pilot` | [`Pilot`](#pilot) or absent |  |
| `ctcss` | [`Ctcss`](#ctcss) or absent |  |
| `rds` | [`Rds`](#rds) or absent |  |
| `blocks_dropped` | integer | Audio blocks missing from the channel's run this session. |

### Net

The receivers' summary, for the snapshot.

| Field | Type | |
|---|---|---|
| `mode` | string | `survey`, `lock` and the like, as the panels' tag says it. |
| `survey_refused` | string or null | Why no survey runs where the mode says one should. |
| `addresses` | string | How addresses are shown: in full, by registrant, or masked. |
| `devices` | integer |  |
| `ble_packets_heard` | integer |  |
| `coded_packets_heard` | integer |  |
| `feed` | [`NetFeed`](#netfeed) |  |

### PageView

One page and the transmission it came in.

| Field | Type | |
|---|---|---|
| `n` | integer | Its number this session, rising. |
| `unix_s` | number |  |
| `centre_hz` | integer |  |
| `ric` | integer | The 21-bit address. |
| `function` | string | `A` to `D`. |
| `kind` | string | `tone`, `numeric` or `alpha`. |
| `length` | integer or null | Digits or characters; none for a tone. |
| `text` | string or absent | The text as the screen shows it, or why it is not shown. |
| `decided` | string | How the kind was decided: `by_function`, `over_function`, `by_content`, `ambiguous`, or `no_message` (an address alone). |
| `end` | string | How the page ended: `address`, `idle`, `undecipherable` or `cut`. |
| `bits_repaired` | integer |  |
| `codewords_refused` | integer |  |
| `link` | [`Link`](#link) |  |

### Plane

One aircraft.

| Field | Type | |
|---|---|---|
| `icao` | string | The 24-bit ICAO address, six hex digits. |
| `frames` | integer | Accepted frames from it while it has been tracked. |
| `heard_s` | number | Since the newest frame of any kind. |
| `callsign` | [`Callsign`](#callsign) or absent |  |
| `height` | [`Height`](#height) or absent |  |
| `climb` | [`Climb`](#climb) or absent |  |
| `ground_speed` | [`GroundSpeed`](#groundspeed) or absent |  |
| `course` | [`Course`](#course) or absent |  |
| `airspeed` | [`Airspeed`](#airspeed) or absent |  |
| `position` | [`Position`](#position) or absent |  |
| `look` | [`Look`](#look) or absent |  |
| `closest` | [`Pass`](#pass) or absent |  |
| `path` | list of [`PathPoint`](#pathpoint) | Oldest first. |
| `levels` | list of [`Level`](#level) | Each frame's preamble contrast, oldest first. |

### Decode

One decode: what it said, and what it measured.

| Field | Type | |
|---|---|---|
| `n` | integer | Its number this session, rising. |
| `cycle_unix` | number |  |
| `slot` | string | `even` or `odd`. |
| `band` | string or null |  |
| `dial_hz` | integer |  |
| `tone_hz` | number |  |
| `tone_sigma_hz` | number |  |
| `snr_db` | number |  |
| `dt_s` | number |  |
| `drift_hz` | number |  |
| `coherence` | number |  |
| `sync_of_21` | integer | Costas tones on their tone, of 21. |
| `ldpc_iterations` | integer |  |
| `bits_repaired` | integer |  |
| `osd_order` | integer or null |  |
| `block` | integer |  |
| `pass` | integer |  |
| `message` | string |  |
| `from` | string or null |  |
| `to` | list of string |  |
| `for_me` | boolean |  |
| `locator` | string or null | The locator this message carried. |
| `station_locator` | string or null | The last locator the sender sent itself, which the distance is from. |
| `lat` | number or null |  |
| `lon` | number or null |  |
| `km` | number or null |  |
| `bearing_deg` | number or null |  |
| `clock` | [`ClockVerdict`](#clockverdict) or null | The clock verdict the cycle was read with. |
| `margin_min_db` | number | The least margin a data symbol was decided by. |
| `held` | boolean or null | Whether the radio held its level in the cycle. |
| `floor_db_hz` | number or null |  |
| `unread` | string or null | `start` or `end`: the part of the transmission read as unknown. |

### CarrierView

One carrier: its settings, why it is not measured if it is not, and its rows.

| Field | Type | |
|---|---|---|
| `hz` | integer |  |
| `span_hz` | number |  |
| `resolution_hz` | number |  |
| `refused` | string or null | Why the tuning cannot hold this carrier, when it cannot. |
| `discarded` | integer | Windows thrown away because the tuning changed inside them. |
| `rows` | list of [`RowView`](#rowview) | Oldest first; `since` leaves out the ones numbered up to it. |

### DiffView

One carrier's shift against the first's, for one window.

| Field | Type | |
|---|---|---|
| `seq` | integer |  |
| `at_unix_ms` | integer |  |
| `fi_hz` | integer | The carrier differenced against the first. |
| `line` | [`doppler::LineView`](#dopplerlineview) or absent |  |

### pager::Feed

A sample feed's account: what it took, what it lost, and how hard its worker works.

| Field | Type | |
|---|---|---|
| `blocks_in` | integer |  |
| `gaps` | integer | Breaks in the stream the worker saw. |
| `blocks_lost` | integer | Blocks lost inside those breaks. |
| `refused` | integer | Blocks the feed had no room for, lately and over the session. |
| `refused_session` | integer |  |
| `load` | number or null | The worker's time per block over the stream time it covered: above 1 it falls behind. |

### Span

A frequency span, Hz, absolute.

| Field | Type | |
|---|---|---|
| `from_hz` | number |  |
| `to_hz` | number |  |

### CellView

A stretch of the band, summarised.

| Field | Type | |
|---|---|---|
| `from_hz` | number |  |
| `to_hz` | number |  |
| `min_db` | number | The least, the median and the most of its bins' excess, dB. |
| `median_db` | number |  |
| `max_db` | number |  |
| `chance` | integer | Its bins that behave like chance, like clicks, and like a steady line. |
| `impulsive` | integer |  |
| `steady` | integer |  |

### floor::LineView

A line chance does not explain.

| Field | Type | |
|---|---|---|
| `hz` | number | Its frequency, Hz, absolute, and that frequency's standard uncertainty. |
| `hz_sigma` | number |  |
| `excess_db` | number | How far it stands over the floor, dB, and that level's uncertainty. |
| `excess_sigma_db` | number |  |
| `width_bins` | integer | Bins it spans. |
| `first_seen_s` | number | The exposure at which it first stood out, seconds. |
| `spread` | number | Its peak bin's spread (one for chance), and that spread's error. |
| `spread_sigma` | number |  |
| `steadiness` | string or absent | `steady` or `fading`, or why that cannot be told yet. |
| `grids` | list of integer | The grids it is a member of, as indices into `grids`. |

### GridView

Lines on one spacing, more of them than chance puts there.

| Field | Type | |
|---|---|---|
| `spacing_hz` | number | The spacing, Hz, and its standard uncertainty. |
| `spacing_sigma_hz` | number |  |
| `offset_hz` | number | Where the teeth sit: every `offset_hz + k · spacing_hz`. |
| `members_hz` | list of number | Its members' frequencies, lowest first. |
| `gaps` | integer | Positions inside its span with no line. |
| `span` | [`Span`](#span) |  |
| `chance` | number | The chance of so many members by accident, every grid tried counted. |

### ZoomView

The band at full resolution over the chosen span.

| Field | Type | |
|---|---|---|
| `from_hz` | number | Its first bin's centre, Hz, absolute. |
| `bin_hz` | number |  |
| `excess_db` | list of number | Each bin's excess over the floor, dB. |
| `spread` | list of number | Each bin's spread. |

### Tuned

What is listened to.

| Field | Type | |
|---|---|---|
| `mode` | [`Demodulation`](#demodulation) | How the channel is turned into sound. |
| `hz` | integer | The listening frequency, Hz. |
| `bandwidth_hz` | number | The channel's width edge to edge, Hz. |
| `deemphasis_us` | integer | Broadcast FM's de-emphasis, µs; WFM only uses it. |
| `offset_hz` | integer | How far the channel sits from the radio's centre, Hz. |

### ChannelLevel

The channel's level.

| Field | Type | |
|---|---|---|
| `channel_dbfs` | number | Everything inside the channel, dB under full scale. |
| `noise_dbfs` | number | What the channel would hold with nothing on it, from the floor beside it, dB under full scale. |
| `snr_db` | number | What is on the channel over that noise, dB. |

### SquelchView

Whether the squelch lets the sound through, and why.

| Field | Type | |
|---|---|---|
| `setting` | [`SquelchSetting`](#squelchsetting) | What opens it. |
| `open` | boolean | Whether the sound goes through. |
| `why` | string | Why it is open or shut: the level it stands at against the one it opens at, the tone heard or missing. |

### CarrierLock

Where sync AM's loop stands on the carrier.

| Field | Type | |
|---|---|---|
| `locked` | boolean | Whether the loop holds the carrier in phase; when it does not, the sound is the envelope's. |
| `offset_hz` | number | How far the carrier is off the listening frequency, Hz. |
| `upper_share` | number or null | The upper sideband's share of the sound, while locked: 0.5 with both sides heard alike, toward 0 with the upper left out for a neighbour on it, toward 1 with the lower; null while not locked. |

### OutputView

Where the sound stands on its way out.

| Field | Type | |
|---|---|---|
| `taken` | boolean | Whether a sink takes the sound. |
| `latency_s` | number or absent | Sound waiting for the sink, seconds. |
| `clock` | [`ClockView`](#clockview) or absent | How much faster the sink's clock runs than the radio's, over the last minute of it playing. |
| `underruns` | integer | Times the sink found nothing to play, this run. |
| `overruns` | integer | Times sound was dropped unplayed because too much waited, this run. |

### SinkView

One place the sound goes.

| Field | Type | |
|---|---|---|
| `sink` | string | Which sink: `speakers`, ... |
| `playing_on` | string or absent | What it plays on, or why it cannot. |

### RdsView

RDS on the channel, as a listener says it: the station's name and what it plays, the code for whoever wants it, and how old all of it is.

| Field | Type | |
|---|---|---|
| `ps` | string or absent | The station's name (PS). While it is still being read, the letters so far, the rest as spaces; `ps_whole` says which. |
| `ps_whole` | boolean | Whether every letter of the name has been read. |
| `pty` | string or absent | The programme type, by its name in the European RDS table. |
| `pi` | string or absent | Programme identification, the station's code, as four hex digits. |
| `rt` | string or absent | RadioText, when the station sends it: while it is still being read, the letters so far; `rt_whole` says when it is all there. |
| `rt_whole` | boolean | Whether all of the RadioText has been read. |
| `sync` | boolean | Whether the decoder holds block sync now. |
| `age_s` | number | Since the last good group, seconds. |
| `aged` | boolean | Past the few seconds after which the name is said with its age. |

### NameView

A station's name as its RDS gave it, where it was heard: what the dial prints, never a name from a list.

| Field | Type | |
|---|---|---|
| `hz` | integer | The listening frequency it was heard on, Hz. |
| `ps` | string |  |
| `pty` | string or null | The programme type, by its name. |
| `age_s` | number | Since it was last read whole, seconds. |

### SoundSpectrum

What you hear, drawn: the spectrogram of the sound after the squelch.

| Field | Type | |
|---|---|---|
| `edges_hz` | list of number | The bands' edges, Hz, lowest first: one more than a column's values. |
| `column_s` | number | The time a column stands for, seconds. |
| `columns` | list of list of number | The columns, oldest first, each a band's power in dB under full scale, lowest band first. |

### ChannelReading

One channel of the band.

| Field | Type | |
|---|---|---|
| `number` | integer | Its number on the band, from 1. |
| `hz` | integer | Its frequency, Hz. |
| `snr_db` | number or absent | What is on it over the band's floor, dB. |
| `open` | boolean | Whether a transmission is on it now. |
| `skipped` | boolean | Whether the follower passes it by. |
| `last_heard_s` | number or absent | How long ago its last over ended, seconds; 0 while one lasts. |
| `code` | [`Code`](#code) or absent | The last CTCSS tone heard on it. |
| `calls` | integer | The conversations on it this session. |

### CallReading

One conversation: overs on one channel under half a minute apart.

| Field | Type | |
|---|---|---|
| `channel` | integer | The channel's number on the band, from 1. |
| `began_unix_ms` | integer | When it began, milliseconds since the Unix epoch. |
| `overs` | integer | How many times a button was pressed in it. |
| `length_s` | number | From its first over's start to its last over's end, or to now while it lasts, seconds. |
| `live` | boolean | Whether its last over lasts. |
| `peak_db` | number | Its strongest level over the band's floor, dB. |
| `heard` | boolean | Whether the listener heard every over of it. |
| `skipped` | boolean | Whether its channel is skipped now. |
| `gap` | boolean | Whether the feed broke while it lasted: its times are then bounds. |
| `code` | [`Code`](#code) or absent | The CTCSS tone heard in it. |
| `spans` | list of [`OverSpan`](#overspan) | Its overs, oldest first. |

### BandSpectrum

The band's spectrum and its last minute.

| Field | Type | |
|---|---|---|
| `lo_hz` | number | The band's low edge, Hz. |
| `hi_hz` | number | The band's high edge, Hz. |
| `dbfs` | list of number | From the low edge to the high, dB under full scale. |
| `floor_dbfs` | number | What one channel's width holds with nothing on it, dB under full scale. |
| `history` | list of list of number | The band over the last minute, oldest first, a row each `row_s`, each row a level as it was measured. |
| `row_s` | number | How long one row of the history covers, seconds. |

### Place

Where the listener is, by the position set under Options.

| Field | Type | |
|---|---|---|
| `lat` | number | Degrees north. |
| `lon` | number | Degrees east. |
| `region` | integer | The ITU Region, 1 to 3, by the Radio Regulations' lines A, B and C. |
| `tropical` | boolean | Whether the place is in the Tropical Zone of its Region. |

### BandTile

One broadcasting band.

| Field | Type | |
|---|---|---|
| `id` | string | What the watch command names it by. |
| `metres` | integer | Its name in metres. |
| `lo_khz` | integer | The whole band's low edge, every Region's pieces together, kHz. |
| `hi_khz` | integer | Its high edge, kHz. |
| `regions` | list of integer | The Regions it is allocated to broadcasting in, 1 to 3. |
| `tropical_band` | boolean | Whether a piece of it is allocated only inside the Tropical Zone. |
| `allocation` | [`Allotted`](#allotted) or absent | What it is where the listener is. |
| `scheduled` | integer | How many broadcasts the schedule has on it now. |
| `visit` | [`VisitReading`](#visitreading) or absent | When it was last watched, and what was heard. |
| `current` | boolean | Whether it is the band watched. |

### StationRow

One raster frequency that is heard, scheduled or listened to.

| Field | Type | |
|---|---|---|
| `khz` | integer | The raster frequency, kHz. |
| `heard` | number or absent | The carrier over the band's floor, dB, when one is heard. |
| `scheduled` | list of [`Scheduled`](#scheduled) | What the schedule has on it now, aimed at the listener first, then the nearest. |
| `aimed` | boolean | Whether any of it is aimed at the listener. |
| `listened` | boolean | Whether it is the frequency listened to. |

### NowCard

The station listened to.

| Field | Type | |
|---|---|---|
| `khz` | number | The frequency listened to, kHz. |
| `heard` | number or absent | The carrier over the band's floor, dB, when one is heard. |
| `minute` | list of number | Its level over the last minute, oldest first, dB over the floor. |
| `scheduled` | list of [`Scheduled`](#scheduled) | What the schedule has on it now. |
| `mode` | string | `AM` or `SAM`. |
| `width_hz` | number | The listening width, Hz. |
| `sync` | [`CarrierLock`](#carrierlock) or absent | Where sync AM's loop stands on the carrier. |

### ClockReading

The time, in UTC and where the listener is, and the schedule's season.

| Field | Type | |
|---|---|---|
| `utc_unix_s` | integer | Now, seconds since the Unix epoch. |
| `local_offset_s` | integer or absent | The local time's offset from UTC, seconds, as the computer the engine runs on keeps it. |
| `sun_alt_deg` | number or absent | The sun's altitude at the listener, degrees. |
| `to_hour_s` | integer | Seconds to the top of the hour, when the stations say who they are. |
| `season` | string | The schedule's season, `B26` for winter 2026/27. |
| `season_words` | string | That season in words. |
| `fetched` | string | The day the schedule was fetched, `YYYY-MM-DD`. |
| `now_season` | string | The season now. |
| `in_season` | boolean | Whether the schedule is the season now's. |

### HamPlace

Where the listener is, by the position set under Options.

| Field | Type | |
|---|---|---|
| `lat` | number | Degrees north. |
| `lon` | number | Degrees east. |
| `region` | integer | The ITU Region, 1 to 3, whose band plan is used. |
| `plan` | string | The plan's document and edition. |

### HamTile

One amateur band.

| Field | Type | |
|---|---|---|
| `id` | string | What the watch command names it by. |
| `title` | string | Its name, `20 m`. |
| `sideband` | string | The sideband its voices are in by convention, `LSB` or `USB`. |
| `tunable` | boolean or absent | Whether the radio can be put on it to watch it, or why not. |
| `visit` | [`HamVisit`](#hamvisit) or absent | When it was last watched, and how many voices were found. |
| `current` | boolean | Whether it is the band watched. |
| `scan` | [`ScanMark`](#scanmark) or null | Its place in the band scan, while one runs. |

### SegmentReading

The watched band's voice segment.

| Field | Type | |
|---|---|---|
| `lo_hz` | integer | Its low edge, Hz. |
| `hi_hz` | integer | Its high edge, Hz. |
| `words` | string | What the plan calls it. |
| `every_region` | boolean | Whether it is every Region's together, no position being set. |
| `marks` | list of [`MarkReading`](#markreading) | The frequencies the Region's plan names on the band; none without a Region. |
| `window` | [`HzSpan`](#hzspan) or absent | The part of it inside the radio's usable span; the rest is outside the radio's window, not quiet. |

### HamNow

The frequency listened to.

| Field | Type | |
|---|---|---|
| `hz` | integer | The frequency listened to, Hz: a voice's suppressed carrier. |
| `sideband` | string | `LSB`, `USB`, or the mode's name when it is neither. |
| `width_hz` | number | The listening width, Hz. |
| `snr_db` | number or absent | Its level now, dB over the floor, over the sideband's 300 to 2700 Hz. |
| `two_minutes` | list of number | Its level over the last two minutes, oldest first, dB over the floor, a value each level of the watch. |
| `level_every_s` | number | How much of the stream one of those covers, seconds. |
| `on_air_s` | number or absent | How long the over on the air now has lasted, seconds. |
| `overs` | list of [`OverReading`](#overreading) | The overs of the last two minutes: 6 dB over the floor for half a second or more, pauses under 0.8 s joined; oldest first. |
| `playing` | [`HamPlaying`](#hamplaying) or absent | What is played back in place of live. |

### SignalRow

One signal found in the segment.

| Field | Type | |
|---|---|---|
| `carrier_hz` | number | A voice's suppressed carrier, a carrier's own frequency, a steady signal's edge, Hz, to 100 Hz. |
| `snr_db` | number | Its strongest of the last two seconds it was heard, dB over the floor. |
| `kind` | string | `voice`; or `carrier` or `steady` (data), which are not voices. |
| `on_air_s` | number | How long since it began, seconds. |
| `last_ago_s` | number | How long since it was last heard, seconds. |
| `new` | boolean | Whether it began in the last minute. |
| `mark` | string or null | The plan's mark it sits on. |
| `listened` | boolean | Whether it is the one listened to. |

### BeaconBoard

The band's beacon frequency.

| Field | Type | |
|---|---|---|
| `freq_hz` | integer | The beacon frequency, Hz. |
| `sending` | integer | The beacon sending now, by its place in the rotation. |
| `left_s` | number | How long its turn has left, seconds. |
| `clock_off_s` | number or absent | How late the host's clock is against the air, seconds; early is negative. |
| `rows` | list of [`BeaconRow`](#beaconrow) | The eighteen, in the order they send. |

### HamClock

The time, and the light where the listener is.

| Field | Type | |
|---|---|---|
| `utc_unix_s` | integer | Now, seconds since the Unix epoch. |
| `sun_alt_deg` | number or absent | The sun's altitude at the listener, degrees. |
| `day` | boolean or absent | Whether the sun is up at the listener. |
| `local_offset_s` | integer or absent | The local time's offset from UTC, seconds, as the computer keeps it. |

### AirportName

The airport watched.

| Field | Type | |
|---|---|---|
| `ident` | string | Its ICAO ident, or OurAirports' own where it has none. |
| `name` | string | Its name as OurAirports gives it. |

### NearAirport

An airport near the station.

| Field | Type | |
|---|---|---|
| `ident` | string | Its ICAO ident, or OurAirports' own where it has none. |
| `name` | string | Its name as OurAirports gives it. |
| `km` | number | How far from the station, km. |
| `bearing_deg` | number | Which way from the station, degrees from true north. |
| `watched` | boolean | Whether it is the airport watched. |

### DeskLine

One frequency of the desk.

| Field | Type | |
|---|---|---|
| `kind` | string | Its role as OurAirports types it ("TWR", "ATIS"). |
| `description` | string | What OurAirports says of it ("WIEN TURM"). |
| `listed_mhz` | number | As OurAirports lists it, MHz. |
| `channel` | [`ChannelName`](#channelname) or absent | Its channel; absent for a frequency off the raster. |
| `inside` | boolean | Whether the radio's window holds it. |
| `snr_db` | number or absent | What is on it over the band's floor, dB. |
| `open` | boolean | Whether an over is on it now. |
| `listened` | boolean | Whether it is listened to. |
| `passed_by` | string or null | Why the follower passes it by, when it does. |
| `weight` | integer | Its weight when two open at once: the heavier is followed. |
| `last_heard_s` | number or absent | How long ago its last over ended, seconds; 0 while one lasts. |

### AirWindow

The radio's usable window.

| Field | Type | |
|---|---|---|
| `lo_hz` | number | The low edge of what the radio hears clear of its own filter's slopes, Hz. |
| `hi_hz` | number | Its high edge, Hz. |
| `centre_hz` | integer | The radio's centre, Hz. |

### AirSpectrum

The live spectrum over the desk's watched frequencies.

| Field | Type | |
|---|---|---|
| `lo_hz` | number | Its low and high edges: the lowest and highest frequency the window holds, Hz. |
| `hi_hz` | number | Its high edge, Hz. |
| `dbfs` | list of number | From the low edge to the high, dB under full scale. |
| `floor_dbfs` | number | What one channel's width holds with nothing on it, dB under full scale. |

### AirOver

One over kept this session.

| Field | Type | |
|---|---|---|
| `id` | integer | What the play_over command plays it by. |
| `desk` | string | The airport it was heard at, by ident. |
| `channel` | integer | Its frequency's index on that desk. |
| `kind` | string | Its role there; empty for a desk no longer watched. |
| `hz` | integer | Its channel, Hz. |
| `began_unix_ms` | integer | When it began, milliseconds since the Unix epoch. |
| `began_ago_s` | number | How long ago it began, seconds. |
| `ended_ago_s` | number or null | How long ago it ended, seconds; null while it lasts. |
| `length_s` | number | How long it lasted, or has lasted so far, seconds. |
| `peak_db` | number | Its strongest level over the band's floor, dB. |
| `heard` | boolean | Whether it was heard live. |
| `gap` | boolean | Whether the feed broke, or the radio moved, while it lasted. |
| `sound_s` | number | The sound kept of it, seconds. |
| `playing` | boolean | Whether it is the one playing back. |

### AirPlayback

The over playing back.

| Field | Type | |
|---|---|---|
| `id` | integer | The over's id, as in `overs`. |
| `back` | integer | Which over back it is, 1 the newest, when it was asked for. |
| `played_s` | number | How much of it has been played, seconds. |
| `length_s` | number | How long it is, seconds. |
| `missed_s` | number | How long the live channel was heard meanwhile, seconds. |
| `hz` | integer | Its channel, Hz. |
| `kind` | string | Its role on the desk; empty for a desk no longer watched. |

### AirListening

Who is heard now.

| Field | Type | |
|---|---|---|
| `hz` | integer | The frequency listened to, Hz. |
| `kind` | string or absent | Its role on the desk. |
| `talking_for_s` | number or absent | How long the over on it has lasted, seconds. |
| `snr_db` | number or absent | Its level over its own noise, dB. |

### AirSource

Where the airports and their frequencies come from.

| Field | Type | |
|---|---|---|
| `name` | string | The source and its terms. |
| `fetched` | string | The day the embedded copy was fetched. |

### NoaaChannel

One of the seven channels.

| Field | Type | |
|---|---|---|
| `number` | integer | Its number, 1 to 7 by frequency. |
| `hz` | integer | Its frequency, Hz. |
| `level_db` | number or absent | Its level over the band's floor, dB. |
| `change_db` | number or absent | How much stronger it is than ten minutes ago, dB. |
| `minutes_db` | list of number or null | Its level minute by minute over the last hour, oldest first; null for a minute with nothing measured. |
| `likely` | [`Likely`](#likely) or absent | The transmitter it likely is. |

### Listed

A transmitter on the list round the station, on any of the channels.

| Field | Type | |
|---|---|---|
| `call` | string |  |
| `number` | integer | Its channel's number. |
| `km` | number |  |
| `bearing_deg` | number | The way to it, degrees clockwise from north. |

### Alert

An alert heard.

| Field | Type | |
|---|---|---|
| `heard_unix_ms` | integer | When its first header began, by the host's clock. |
| `header` | [`AlertHeader`](#alertheader) or absent | What it said; absent for a header that began and was not read. |
| `on` | list of [`AlertCopy`](#alertcopy) | The channels it was heard on: those that kept the message whole first, then the clearest. |

### Cell

One megahertz of the band.

| Field | Type | |
|---|---|---|
| `mhz` | number |  |
| `observed` | boolean | Whether anyone looked: an unobserved cell has no figures at all, which is not the same as a quiet one. |
| `duty_pct` | number or null | The share of windows something was on, where its uncertainty is within the resolution it is shown at. |
| `duty_sigma_pct` | number or null | The duty cycle's uncertainty, stated even when the value is not. |
| `coverage_pct` | number or null | The share of the cell's time it was watched. |
| `mean_dbfs` | number or null |  |
| `peak_dbfs` | number or null |  |
| `windows` | integer |  |

### Device

One transmitter of the census, every column the panel shows.

| Field | Type | |
|---|---|---|
| `address` | string | As the addresses are shown: in full, by registrant, or masked. |
| `kind` | string |  |
| `name` | string or null | What it advertised about itself, where it has. |
| `name_complete` | boolean or null |  |
| `tx_power_dbm` | integer or null |  |
| `company_id` | integer or null |  |
| `company` | string or null |  |
| `packets` | integer |  |
| `crc_failed` | integer |  |
| `crc_pass_pct` | number |  |
| `best_snr_db` | number or null |  |
| `mean_snr_db` | [`Sigma`](#sigma) or null |  |
| `crystal_offset_ppm` | [`Sigma`](#sigma) or null | Corrected for our oscillator as the panel shows it; the provenance's reference says what that is worth. |
| `modulation_index` | [`Sigma`](#sigma) or null |  |
| `pdu_types` | list of string |  |
| `advertising` | [`Advertising`](#advertising) |  |
| `first_seen_s` | integer |  |
| `last_seen_s` | integer |  |

### Packet

One packet: what it said, and what was measured of it.

| Field | Type | |
|---|---|---|
| `seq` | integer |  |
| `age_s` | integer |  |
| `channel` | integer |  |
| `phy` | string |  |
| `pdu_type` | string | The PDU's type, or an extended PDU's role. |
| `crc_ok` | boolean |  |
| `length` | integer |  |
| `address` | string or null | As the address mode shows it. |
| `address_kind` | string or null |  |
| `tx_add` | string | `public` or `random`. |
| `rx_add` | string or null | Only on a type with a target address. |
| `ch_sel` | boolean or null | Only on a type that defines it. |
| `advertised` | [`Advertised`](#advertised) |  |
| `snr_db` | number or null |  |
| `cfo_khz` | [`Sigma`](#sigma) or null | The transmitter's offset, corrected for our oscillator as on screen. |
| `cfo_ppm` | [`Sigma`](#sigma) or null |  |
| `start_khz` | [`Sigma`](#sigma) or null |  |
| `end_khz` | [`Sigma`](#sigma) or null |  |
| `mod_index` | [`Sigma`](#sigma) or null |  |
| `df1_avg_khz` | [`Sigma`](#sigma) or null |  |
| `df2_avg_khz` | [`Sigma`](#sigma) or null |  |
| `df2_df1_ratio` | [`Sigma`](#sigma) or null |  |
| `drift_khz` | [`Sigma`](#sigma) or null |  |
| `drift_rate_hz_per_us` | [`Sigma`](#sigma) or null |  |
| `fec_repairs` | integer or null | LE Coded: bits the FEC repaired. |
| `sid` | integer or null |  |
| `aux` | string or null | What became of an AuxPtr: `pending`, `heard`, `missed`, ... |

### Hit

One classic Bluetooth hit.

| Field | Type | |
|---|---|---|
| `age_s` | integer |  |
| `stream_us` | number | The hit's time on the stream's sample clock, microseconds: comparable only within one run of the stream. |
| `channel` | integer |  |
| `lap` | string | As the address mode allows; an inquiry code in hex, being no one's. |
| `lap_kind` | string | `piconet`, `paged`, or the inquiry code's name (`GIAC`, ...). |
| `uap` | string or null | Once it is one value. |
| `uap_candidates` | integer or null |  |
| `slot_residual_us` | number or null |  |
| `clock_ppm` | [`Sigma`](#sigma) or null | The piconet's slot clock against ours, from the same fit, corrected as the reference allows. |
| `header` | string | `decoded`, `none`, `not read: UAP unresolved` or `did not decode`. |
| `lt_addr` | integer or null |  |
| `packet_type` | string or null |  |
| `flow` | integer or null |  |
| `arqn` | integer or null |  |
| `seqn` | integer or null |  |

### Bin

One SNR bin of a frame error curve.

| Field | Type | |
|---|---|---|
| `scope` | string | `all`, or a census device's address as the address mode shows it. |
| `snr_from_db` | number or null |  |
| `snr_to_db` | number or null |  |
| `packets` | integer |  |
| `crc_failed` | integer |  |
| `fer_pct` | [`Sigma`](#sigma) or null | Only where the panel draws a rate. |

### Channel

One channel of the survey.

| Field | Type | |
|---|---|---|
| `channel` | integer |  |
| `busy` | [`Busy`](#busy) or absent |  |
| `airtime` | list of [`FamilyShare`](#familyshare) | The share of its time its frames stated, by family, over its visits. |

### Verdict

Which channel is least busy, or why none can be named yet.

| Field | Type | |
|---|---|---|
| `status` | string | `first_pass`, `no_spread_yet`, `alone`, `few` or `not_apart`. |
| `channels` | list of integer | The quietest channel and those within 2 sigma of it. |
| `visited` | integer or null | Channels visited so far, on the first pass. |
| `passes` | integer or null | Passes more that would settle it, where that can be said. |

### wifi::Frame

One frame.

| Field | Type | |
|---|---|---|
| `seq` | integer | Its place in the session's arrivals, from 1. |
| `epoch` | integer | The stream's clock it was heard on, and the run of it: starts compare only within one run of one clock. |
| `run` | integer |  |
| `start` | integer | The stream pair its first sample arrived at. |
| `age_s` | integer |  |
| `centre_hz` | number | The centre of the channel it was sent on: ours, or another's. |
| `family` | string or null | Its family, for a frame of this channel; another channel's is none. |
| `said` | [`Said`](#said) |  |
| `airtime_us` | integer or null | The airtime it stated, where it was read. |
| `gap_us` | number or null | From the end of the frame before it, where that is known. |
| `offset_khz` | [`Sigma`](#sigma) or null | Its carrier against its channel's centre, corrected for our oscillator as on screen. |
| `snr_db` | number or null |  |

### Share

The locked channel's share of the time over the last whole seconds.

| Field | Type | |
|---|---|---|
| `frames` | [`AirReading`](#airreading) | The frames' share of the time, mean and standard error. |
| `busy` | [`AirReading`](#airreading) | The energy's busy share. |
| `airtime` | list of [`FamilyShare`](#familyshare) |  |
| `columns` | integer |  |
| `heard_s` | number |  |
| `span_s` | number |  |

### Spent

Who spent the channel's airtime, by sender and rate.

| Field | Type | |
|---|---|---|
| `who` | string | The spender and its rate, as the ledger names them. |
| `frames` | integer |  |
| `stated` | integer | Frames that stated their length. |
| `air_us` | number |  |
| `share` | number | The share of the heard time. |
| `per_s` | number |  |
| `mean_us` | number or null |  |

### RhythmView

The gaps between frames, binned, as the rhythm strip draws them.

| Field | Type | |
|---|---|---|
| `bins` | list of integer |  |
| `under` | integer |  |
| `past` | integer |  |
| `corrected` | integer |  |
| `unplaced` | integer |  |

### Router

A network heard to beacon in 802.11b.

| Field | Type | |
|---|---|---|
| `name` | string or null | Its name as the address mode shows it; none for one that hides it. |
| `address` | string | Its BSSID as the address mode shows it: what the `path_router` command takes. |
| `followed` | boolean | The one whose path is followed. |
| `interval_ms` | number or null | How often it says it sends a beacon. |
| `beacons` | integer | Its beacons read over the last 5 s, and how many were due. |
| `due` | number or null |  |
| `silent_s` | number | Since the last one read: it may be gone, or too weak to read. |

### Changing

How much the path is changing now.

| Field | Type | |
|---|---|---|
| `over_noise` | number | Each beacon against the one 0.3 s before it, in units of what noise alone gives: about 1 for a path that stays. The median over the last `window_s`. |
| `changing` | boolean | `over_noise` is over 1.35. No room that stayed was, and every one somebody walked in, in the takes that was judged on. |
| `window_s` | number |  |

### FromPicture

How far the path is from the picture that was kept.

| Field | Type | |
|---|---|---|
| `kept_s_ago` | integer |  |
| `beacons` | integer | The beacons the picture is the mean of. |
| `change_db` | number | The difference's power as a share of the picture's, in dB, over the last second, and what noise alone would give. |
| `noise_db` | number |  |

### Tone

The response at one tone.

| Field | Type | |
|---|---|---|
| `offset_mhz` | number | From the channel's centre. |
| `db` | number | Against the tones' mean. |
| `sigma_db` | number |  |

### PathSecond

One second of the path.

| Field | Type | |
|---|---|---|
| `at_s` | integer | Whole seconds since the network was followed. |
| `beacons` | integer |  |
| `gap` | boolean | The feed lost samples in it. |
| `over_noise` | number or null |  |
| `changing` | boolean or null | `over_noise` is over 1.35; none where there is no figure. |
| `tone_snr_db` | number or null | One beacon's tones over the noise on them. |
| `change_db` | number or null |  |
| `noise_db` | number or null |  |
| `difference_db` | list of number or null or null | How much stronger or weaker than in the picture, at each of `tones_mhz`; none in a second with no beacon or before the picture. |

### ZoomSpan

An absolute frequency span, Hz.

| Field | Type | |
|---|---|---|
| `from_hz` | integer |  |
| `to_hz` | integer |  |

### Demodulation

How a channel is turned into sound.

One of: `"am"`, `"nfm"`, `"wfm"`, `"lsb"`, `"usb"`, `"cw"`, `"sam"`.

### server::Feed

One feed's refusals, lately and over the session.

| Field | Type | |
|---|---|---|
| `refused` | integer |  |
| `refused_session` | integer |  |

### Stage

One gain stage: what it is set to, and what that gives in dB.

| Field | Type | |
|---|---|---|
| `name` | string |  |
| `setting` | number | The stage's setting as stored: dB, or the radio's own step. |
| `db` | number or absent |  |

### Boost

The front end's boost (an amplifier, or the tuner's AGC) and whether it is on.

| Field | Type | |
|---|---|---|
| `name` | string |  |
| `on` | boolean |  |

### Reference

Our oscillator's error, what it was measured against, and how long ago.

| Field | Type | |
|---|---|---|
| `provenance` | string | `relative`, `referenced` or `traceable`. |
| `ppm` | number |  |
| `sigma_ppm` | number |  |
| `source` | string |  |
| `age_s` | integer |  |

### Irr

The image rejection the imbalance allows, capped where the formula runs away: as the imbalance approaches zero it gives hundreds of dB, and no front end measures that.

| Field | Type | |
|---|---|---|
| `db` | number |  |
| `at_least` | boolean | `db` is a floor: the formula said more, and more is arithmetic, not a radio. |

### Lost

Samples lost: by the driver before the engine saw them, or by the engine's own intake.

| Field | Type | |
|---|---|---|
| `all` | integer |  |
| `driver` | integer |  |
| `monas` | integer |  |

### RadioDrops

The radio's own count of what it dropped since the stream started.

| Field | Type | |
|---|---|---|
| `stream` | integer |  |
| `longest_ms` | number | The longest of them, in milliseconds of samples. |

### Throughput

The link's traffic: on the bus, where the radio's wire format is known, else what was delivered; and the ceiling the radio's top rate would need.

| Field | Type | |
|---|---|---|
| `what` | string | `bus` or `delivered`. |
| `mb_s` | number |  |
| `ceiling_mb_s` | number |  |
| `utilisation` | number | `mb_s` over the ceiling, from 0 to 1. |

### Dropped

A count lately and over the session.

| Field | Type | |
|---|---|---|
| `recent` | integer |  |
| `session` | integer |  |

### Funnel

What the receiver made of every preamble it found, over the session.

| Field | Type | |
|---|---|---|
| `accepted` | integer | Passed the CRC; no bit is ever repaired. |
| `crc_rejected` | integer | Candidates that looked like DF17 and failed the CRC. |
| `unsupported_format` | integer | Candidates whose header was another downlink format. |
| `incomplete` | integer | Too short to read: cut off by the end of a receive epoch. |
| `ambiguous` | integer | Candidates close together that read as different valid frames: neither is believed. |

### ClockVerdict

The clock as heard: the median of the decodes' DT, their spread, and how many it rests on.

| Field | Type | |
|---|---|---|
| `median_dt_s` | number |  |
| `spread_s` | number |  |
| `decodes` | integer |  |

### Cycle

One 15 s cycle and what became of it.

| Field | Type | |
|---|---|---|
| `start_unix` | number |  |
| `dial_hz` | integer |  |
| `outcome` | string | `decoded`, `cut` (the stream broke or was retuned inside it) or `skipped` (the decoder was still busy with the one before). |
| `decodes` | integer |  |
| `candidates` | integer |  |
| `malformed` | integer |  |
| `seconds` | number | How long the decode took. |
| `floor_db_hz` | number or null |  |

### Fm

| Field | Type | |
|---|---|---|
| `peak_dev_hz` | number |  |
| `rms_dev_hz` | number |  |
| `carrier_offset_hz` | number |  |

### Am

| Field | Type | |
|---|---|---|
| `depth_pct` | number |  |
| `positive_pct` | number |  |
| `negative_pct` | number |  |
| `carrier_dbfs` | number |  |

### Pilot

| Field | Type | |
|---|---|---|
| `state` | string | `absent`, `marginal` (detectable, below a trustworthy injection) or `locked`. |
| `deviation_hz` | number |  |
| `injection_pct` | number |  |

### Ctcss

| Field | Type | |
|---|---|---|
| `tone_hz` | number |  |
| `deviation_hz` | number |  |
| `margin_db` | number |  |

### Rds

| Field | Type | |
|---|---|---|
| `pi` | integer or null |  |
| `pty` | integer or null |  |
| `ps` | string or null | The station's name, as broadcast. |
| `rt` | string or null | RadioText, as broadcast. |
| `groups_ok` | integer |  |
| `groups_session` | integer |  |
| `sync` | boolean | Whether the block synchroniser is tracking the groups now. |
| `age_s` | number | Seconds since the last whole group. |
| `aged` | boolean | Past the few seconds after which the name is said with its age. |

### NetFeed

The NET feed's account.

| Field | Type | |
|---|---|---|
| `blocks_in` | integer |  |
| `pairs_in` | integer |  |
| `gaps` | integer | Breaks in the stream the worker saw, and blocks lost inside them. |
| `blocks_lost` | integer |  |
| `refused` | integer | Blocks the feed had no room for, lately and over the session. |
| `refused_session` | integer |  |
| `decode_load` | number or null | The decoders' time per block over the stream time it covered. |
| `last_loss_s` | number or null | Seconds since the feed last lost anything, if it ever has. |

### Link

The transmission's physics.

| Field | Type | |
|---|---|---|
| `baud` | integer |  |
| `measured_baud` | number | The rate it ran at, by this radio's clock. |
| `clock_ppm` | number |  |
| `shift_hz` | number |  |
| `offset_hz` | number |  |
| `decision_snr_db` | number or null |  |
| `level_dbfs` | number |  |
| `preamble_bits` | integer |  |
| `sync_errors` | integer |  |
| `batches` | integer |  |

### Callsign

The flight's callsign, as its identification frame spelled it.

| Field | Type | |
|---|---|---|
| `text` | string |  |
| `age_s` | number | Since the frame that said it, as every `age_s` here. |

### Height

| Field | Type | |
|---|---|---|
| `feet` | integer | Above the standard pressure level for `barometric`, above the ellipsoid for `geometric`. |
| `source` | string | `barometric` (pressure altitude, uncorrected) or `geometric` (GNSS). |
| `age_s` | number |  |

### Climb

| Field | Type | |
|---|---|---|
| `feet_per_minute` | integer | Below zero descending. |
| `source` | string | `barometric` or `geometric`. |
| `age_s` | number |  |

### GroundSpeed

| Field | Type | |
|---|---|---|
| `knots` | number | Over the ground, from the aircraft's own velocity frame. |
| `age_s` | number |  |

### Course

| Field | Type | |
|---|---|---|
| `degrees` | number | Degrees clockwise from true north, over the ground. |
| `age_s` | number |  |

### Airspeed

| Field | Type | |
|---|---|---|
| `kind` | string | `indicated` or `true`. |
| `knots` | integer | Through the air: never a ground speed. |
| `age_s` | number |  |

### Position

| Field | Type | |
|---|---|---|
| `latitude_deg` | number |  |
| `longitude_deg` | number |  |
| `fresh` | boolean | Younger than the freshness limit: where it is, rather than where it was. |
| `age_s` | number |  |

### Look

Where to look, from the station, on the sphere.

| Field | Type | |
|---|---|---|
| `bearing_deg` | number | Degrees clockwise from true north. |
| `elevation_deg` | number | Degrees above the geometric horizon, refraction aside. |
| `distance_km` | number | Along the ground. |

### Pass

The closest point of the course, as forecast.

| Field | Type | |
|---|---|---|
| `in_s` | number | Seconds from now; below zero when it has passed. |
| `distance_km` | number | From the station, along the ground. |
| `bearing_deg` | number | Where to look then. |
| `elevation_deg` | number |  |
| `basis` | string | `FORECAST`. |

### PathPoint

A resolved position behind the aircraft.

| Field | Type | |
|---|---|---|
| `age_s` | number |  |
| `latitude_deg` | number |  |
| `longitude_deg` | number |  |
| `feet` | integer or null | The height the aircraft had last said when this position was resolved, or null before it had said one. |

### Level

How clearly one frame stood out.

| Field | Type | |
|---|---|---|
| `age_s` | number |  |
| `contrast` | number | The preamble's pulses over its gaps, 0 to 1: a relative level, not a power. |

### RowView

One window of one carrier.

| Field | Type | |
|---|---|---|
| `seq` | integer | The window's number; carriers of one resolution share it. |
| `at_unix_ms` | integer | When the row was published, milliseconds since the Unix epoch. |
| `window_s` | number |  |
| `bin_hz` | number | The width of one value of `bins_db`: the resolution. |
| `start_hz` | number | The offset the first value of `bins_db` starts at, Hz. |
| `bins_db` | list of number | Power per resolution bin, dB over the row's median. |
| `line` | [`doppler::LineView`](#dopplerlineview) or absent | The strongest line in the span, which is the carrier only when nothing louder is inside it. |
| `snr_db` | number or null | The strongest bin over the noise per bin, dB. |
| `feed_loss` | boolean | Whether the feed lost samples inside this window. |

### doppler::LineView

A line: its offset in Hz, and that offset's standard uncertainty.

| Field | Type | |
|---|---|---|
| `hz` | number |  |
| `sigma_hz` | number |  |

### ClockView

How much faster the sink's clock runs than the radio's, ppm, with its standard error.

| Field | Type | |
|---|---|---|
| `ppm` | number | Positive when the sink runs fast. |
| `sigma_ppm` | number | The standard error, from the scatter over the minute measured. |

### Code

A CTCSS tone, with its handheld number where it has one.

| Field | Type | |
|---|---|---|
| `hz` | number | The tone, Hz. |
| `number` | integer or null | Its number in the order most handhelds count the 38 standard tones (1 is 67.0 Hz, 8 is 88.5 Hz); null for a tone they do not number. |

### OverSpan

One over of a conversation, as the timeline draws it.

| Field | Type | |
|---|---|---|
| `began_ago_s` | number | How long ago it began, seconds. |
| `ended_ago_s` | number or null | How long ago it ended, seconds; null while it lasts. |
| `peak_db` | number | Its strongest level over the band's floor, dB. |
| `heard` | boolean | Whether the listener was on its channel. |

### Allotted

What a band is to broadcasting where the listener is.

| Field | Type | |
|---|---|---|
| `lo_khz` | integer | The low edge of the part allocated to broadcasting here, kHz. |
| `hi_khz` | integer | Its high edge, kHz. |
| `tropics_only` | boolean | Whether it is allocated here only inside the Tropical Zone, which the place is outside. |

### VisitReading

A band as it was when last watched.

| Field | Type | |
|---|---|---|
| `heard` | integer | How many carriers were heard on it. |
| `ago_s` | number | How long ago, seconds. |

### Scheduled

One broadcast, as the schedule gives it: what should be on the air, not what was heard.

| Field | Type | |
|---|---|---|
| `station` | string | The station, as the schedule names it. |
| `country` | string | The country the station is of. |
| `language` | string | The language, or languages, of the broadcast. |
| `target` | string | The target area's code, as the schedule writes it. |
| `target_words` | string or absent | What that code names. |
| `aimed` | boolean | Whether the target area holds the listener. |
| `start_utc_min` | integer | When it begins, minutes after 00:00 UTC. |
| `end_utc_min` | integer | When it ends, minutes after 00:00 UTC; 1440 is midnight. |
| `left_s` | number | How long until it ends, seconds. |
| `site` | [`SiteReading`](#sitereading) or absent | Where it is sent from. |

### HamVisit

A band as it was when last watched.

| Field | Type | |
|---|---|---|
| `voices` | integer | How many voices were found on it when it was left. |
| `ago_s` | number | How long ago, seconds. |

### ScanMark

A band's place in a running band scan.

| Field | Type | |
|---|---|---|
| `done` | boolean | Whether the scan has been and gone. |
| `now` | boolean | Whether the scan is on it now. |
| `voices` | integer or null | How many voices it found there, once it has been. |

### MarkReading

A frequency the plan names.

| Field | Type | |
|---|---|---|
| `hz` | integer | Its frequency, Hz. |
| `name` | string | What the plan calls it. |
| `kind` | string | `beacons`, `dxpedition`, `sstv`, `qrp`, `emergency` or `calling`. |

### HzSpan

A stretch of frequency, Hz.

| Field | Type | |
|---|---|---|
| `lo_hz` | number | Its low edge, Hz. |
| `hi_hz` | number | Its high edge, Hz. |

### OverReading

One over on the listened frequency.

| Field | Type | |
|---|---|---|
| `began_ago_s` | number | How long ago it began, seconds. |
| `length_s` | number | How long it lasted, seconds. |
| `peak_db` | number | Its strongest, dB over the floor. |

### HamPlaying

What is played back in place of live.

| Field | Type | |
|---|---|---|
| `what` | string | `earlier` for the last two minutes, `over` for an over of the airband's desk, `alert` for one of NOAA Weather Radio's. |
| `from_ago_s` | number or null | How long ago what plays began, seconds, for the last two minutes. |
| `length_s` | number | How long it is, seconds. |
| `played_s` | number | How much of it has been played, seconds. |
| `missed_s` | number | How long live was heard meanwhile, seconds. |

### BeaconRow

One beacon of the rotation.

| Field | Type | |
|---|---|---|
| `call` | string | Its call. |
| `place` | string | Where it stands. |
| `dashes` | list of boolean or absent | Which of its four dashes (100 W, 10 W, 1 W, 0.1 W) were heard in its last turn. |
| `sending` | boolean | Whether it is sending now. |

### ChannelName

A frequency's channel, by its name on the raster.

| Field | Type | |
|---|---|---|
| `name` | string | As a pilot dials it ("118.035"). |
| `hz` | integer | Where it is, Hz. |

### Likely

The transmitter a channel likely is: the nearest listed on it.

| Field | Type | |
|---|---|---|
| `call` | string |  |
| `site` | string | The place it is named after, and its state's two letters. |
| `state` | string |  |
| `watts` | number |  |
| `km` | number |  |
| `bearing_deg` | number | The way to it, degrees clockwise from north. |
| `counties` | list of string | The counties it serves, in alphabetical order. |

### AlertHeader

What an alert's header said.

| Field | Type | |
|---|---|---|
| `text` | string | The header as sent. |
| `event` | string | The event's three letters. |
| `name` | string or absent | The event's name; absent for one not listed. |
| `kind` | string or absent | `warning`, `watch`, `emergency`, `statement`, `test` or `control`. |
| `originator` | string or absent | Who began it. |
| `sender` | string | The office or station that sent it, as `KILX/NWS`. |
| `places` | list of [`AlertPlace`](#alertplace) | Where it is for. |
| `issued_unix_ms` | integer or absent | When it was sent. |
| `holds_until_unix_ms` | integer or absent | Until when the message holds, which is not when the weather is over. |

### AlertCopy

An alert on one of the channels it was heard on.

| Field | Type | |
|---|---|---|
| `id` | integer | What the play_alert command plays it by. |
| `number` | integer | Its channel's number. |
| `copies` | integer | The copies of the header heard by when it was given, of three. |
| `agreed` | integer or absent | How many of them said the same, each on its own. |
| `decision_db` | number or absent | How far the header's bits stood out from their own spread, dB. |
| `end` | string | How the message kept ended: `lasting`, `heard`, `no end heard`, `the next began` or `channel left`. |
| `gap` | boolean | Whether the stream broke in it. |
| `sound_s` | number | The message kept, seconds. |
| `playing` | boolean | Whether it is being played back now. |

### Sigma

A value and its standard uncertainty.

| Field | Type | |
|---|---|---|
| `value` | number |  |
| `sigma` | number |  |

### Advertising

The advertising timing as read in LOCK, or why there is none.

| Field | Type | |
|---|---|---|
| `status` | string | `estimated`, or why not: `not timed in LOCK`, `collecting 3 of 8`, ... |
| `interval_ms` | [`Sigma`](#sigma) or null |  |
| `events` | integer or null |  |
| `channel` | integer or null |  |
| `delay` | string or null | `none`, `uniform` or `not uniform`. |
| `delay_width_ms` | number or null |  |
| `grid` | string or null | `on`, `off` or `cannot tell`. |
| `grid_steps` | string or null |  |
| `grid_off_ms` | number or null |  |

### Advertised

What a packet advertised about its sender: the AD structures, flattened.

| Field | Type | |
|---|---|---|
| `name` | string or null | As the address mode allows it, as on screen. |
| `name_complete` | boolean or null |  |
| `flags` | list of string |  |
| `tx_power_dbm` | integer or null |  |
| `services` | list of string |  |
| `service_data` | list of string | `uuid=bytes`, the bytes as the address mode allows them. |
| `company_id` | integer or null |  |
| `company` | string or null |  |
| `mfr_data` | list of string |  |
| `other_ad` | list of string | `0xCODE=bytes` for structures with no column of their own. |
| `malformed` | string or null | Where the structures stopped making sense, and why. |

### Busy

A channel's busy share over its visits.

| Field | Type | |
|---|---|---|
| `mean` | number | The mean share, from 0 to 1. |
| `sigma` | number or null | The standard error of the mean, once there are enough visits. |
| `visits` | integer |  |
| `seconds` | number |  |

### FamilyShare

A share of the time, by family.

| Field | Type | |
|---|---|---|
| `family` | string |  |
| `share` | number | From 0 to 1. |

### Said

What a frame's signalling said, worded as the Frames list words it.

| Field | Type | |
|---|---|---|
| `format` | string | Its format (`HT`, `HE SU`, `11b long`), or for another channel's frame, how far off it is and what kind (`+5 MHz · OFDM`). |
| `rate` | string or null | `54 Mb/s`, `MCS 7`, where it was read. |
| `length_bytes` | integer or null | Its length in octets, where it was read. |
| `network` | string or null | HE and later: the BSS colour and the direction. |

### AirReading

| Field | Type | |
|---|---|---|
| `mean` | number |  |
| `sigma` | number or null |  |

### SiteReading

The site the schedule says a broadcast is sent from.

| Field | Type | |
|---|---|---|
| `name` | string | The site's name, as the schedule's table of sites gives it. |
| `country` | string | The country it is in. |
| `path` | [`PathReading`](#pathreading) or absent | From the listener to it. |

### AlertPlace

A place an alert is for.

| Field | Type | |
|---|---|---|
| `code` | string | Its six digits as sent: the part, the state, the county. |
| `part` | string or absent | The part of the county, as "northwest"; absent for all of it. |
| `county` | string or absent | The county; absent for a whole state and for a code not listed. |
| `state` | string or absent | Its state's two letters. |

### PathReading

The light along the path from the listener to a site.

| Field | Type | |
|---|---|---|
| `km` | number | Great-circle distance, km. |
| `bearing_deg` | number | The bearing from the listener, degrees from north. |
| `compass` | string | That bearing as one of eight compass points. |
| `midpoint_sun_deg` | number | The sun's altitude at the path's midpoint, degrees. |
| `dark` | boolean | Whether the midpoint is in darkness: the sun more than 6 degrees under the horizon. |

---

← [monasd](monas/monasd.md)
