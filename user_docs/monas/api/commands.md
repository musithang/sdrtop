# Commands and events

<!-- Generated from the source by crates/monasd/src/api_doc.rs. Do not edit:
     MONAS_WRITE_API=1 cargo test -p monasd api_reference writes it anew. -->

← [The monasd API](../../api.md)

---

Telling the radio what to do, and hearing what happened. The routes, and what *absent*, *group* and `?since` mean, are on [the first page](../../api.md).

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
| `"command": "squelch"` | *(the fields of)* [`SquelchSetting`](listen.md#squelchsetting) | What opens the squelch. |
| `"command": "volume"` | `level`: number<br>`muted`: boolean | The sound's level, from silence at 0 to full scale at 1, and whether it is muted. |
| `"command": "denoise"` | `on`: boolean | The noise reduction on the voice modes (AM, sync AM, LSB, USB), on or off; on to begin with. |
| `"command": "audio_sink"` | *(the fields of)* [`SinkSetting`](#sinksetting) | Send the sound somewhere besides the speakers, or stop. |
| `"command": "watch"` | `band`: string or null<br>`at_hz`: integer or null | Watch a band whole, by its id ("pmr446"), or stop watching (left out). The radio moves to hold the band clear of DC, and the listener goes to its first channel. An amateur band ("ssb_20") is watched over its voice segment for the station's Region, the listener put on `at_hz` when given, else on the strongest voice once one is found. |
| `"command": "follow"` | `mode`: [`FollowMode`](listen.md#followmode) | Whether the listener follows whoever talks on the watched band, or stays locked where it is. |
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

## CarrierSetting

One carrier to watch: its absolute frequency and its two settings.

| Field | Type | |
|---|---|---|
| `hz` | integer | The carrier's nominal frequency, Hz. |
| `span_hz` | number | The half-width watched around it, Hz: 25 when left out. |
| `resolution_hz` | number | The finest separation between two lines that is wanted, Hz: 0.1 when left out. |

## FloorSetting

What the floor is asked to do: its bin width, and an optional span to serve at full resolution.

| Field | Type | |
|---|---|---|
| `bin_hz` | number | The bin width, Hz: 0.25 to 10. |
| `zoom` | [`ZoomSpan`](#zoomspan) or null | A span served at full resolution, for a closer look. |

## ListenSetting

What is to be heard, as the listen command takes it.

| Field | Type | |
|---|---|---|
| `mode` | [`Demodulation`](listen.md#demodulation) | How the channel is turned into sound. |
| `hz` | integer | The listening frequency, Hz. |
| `bandwidth_hz` | number or null | The channel's width edge to edge, Hz; the mode's own when left out (AM and SAM 8 kHz, NFM 12.5 kHz, WFM 200 kHz, LSB and USB 2.7 kHz, CW 500 Hz). A sideband's passband starts 300 Hz from the carrier and is this wide. |
| `deemphasis_us` | integer or null | Broadcast FM's de-emphasis, 50 or 75 µs; 50 when left out, as Europe and most of the world transmit. Only WFM uses it. |

## SinkSetting

Where the sound goes, as the audio_sink command takes it.

| Name | Fields | |
|---|---|---|
| `"sink": "udp"` | `on`: boolean<br>`to`: string or null<br>`stereo`: boolean or null | UDP datagrams as gqrx sends them: 48 kHz, signed 16-bit little-endian, the sound before the volume. `to` is `host:port`, 127.0.0.1:7355 when left out; `stereo` sends left and right interleaved, mono (their mean) when left out. |
| `"sink": "tcp"` | `on`: boolean<br>`listen`: string or null<br>`stereo`: boolean or null | The same bytes over TCP, to every client that connects, each behind a queue of its own so a slow one loses its own sound and stalls nobody. `listen` is `host:port`, 127.0.0.1:7356 (this machine only) when left out; `stereo` as for UDP. |

## LogLevel

Severity of a log line, used by the log panel to pick a status lamp + colour. Derived from the message text (see `LogLevel::infer`) so the ~86 existing `push_log` call sites keep working unchanged.

One of: `"info"`, `"ok"`, `"warn"`, `"error"`.

## ZoomSpan

An absolute frequency span, Hz.

| Field | Type | |
|---|---|---|
| `from_hz` | integer |  |
| `to_hz` | integer |  |

---

← [The monasd API](../../api.md)
