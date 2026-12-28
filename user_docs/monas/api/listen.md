# Listening

<!-- Generated from the source by crates/monasd/src/api_doc.rs. Do not edit:
     MONAS_WRITE_API=1 cargo test -p monasd api_reference writes it anew. -->

← [The monasd API](../../api.md)

---

What is listened to, and a band of channels watched whole. The routes, and what *absent*, *group* and `?since` mean, are on [the first page](../../api.md).

## Listen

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
| `feed` | [`pager::Feed`](snapshot.md#pagerfeed) | The listening feed's account: each gap a fade in the sound. |

## Watch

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

## Tuned

What is listened to.

| Field | Type | |
|---|---|---|
| `mode` | [`Demodulation`](#demodulation) | How the channel is turned into sound. |
| `hz` | integer | The listening frequency, Hz. |
| `bandwidth_hz` | number | The channel's width edge to edge, Hz. |
| `deemphasis_us` | integer | Broadcast FM's de-emphasis, µs; WFM only uses it. |
| `offset_hz` | integer | How far the channel sits from the radio's centre, Hz. |

## ChannelLevel

The channel's level.

| Field | Type | |
|---|---|---|
| `channel_dbfs` | number | Everything inside the channel, dB under full scale. |
| `noise_dbfs` | number | What the channel would hold with nothing on it, from the floor beside it, dB under full scale. |
| `snr_db` | number | What is on the channel over that noise, dB. |

## SquelchView

Whether the squelch lets the sound through, and why.

| Field | Type | |
|---|---|---|
| `setting` | [`SquelchSetting`](#squelchsetting) | What opens it. |
| `open` | boolean | Whether the sound goes through. |
| `why` | string | Why it is open or shut: the level it stands at against the one it opens at, the tone heard or missing. |

## CarrierLock

Where sync AM's loop stands on the carrier.

| Field | Type | |
|---|---|---|
| `locked` | boolean | Whether the loop holds the carrier in phase; when it does not, the sound is the envelope's. |
| `offset_hz` | number | How far the carrier is off the listening frequency, Hz. |
| `upper_share` | number or null | The upper sideband's share of the sound, while locked: 0.5 with both sides heard alike, toward 0 with the upper left out for a neighbour on it, toward 1 with the lower; null while not locked. |

## OutputView

Where the sound stands on its way out.

| Field | Type | |
|---|---|---|
| `taken` | boolean | Whether a sink takes the sound. |
| `latency_s` | number or absent | Sound waiting for the sink, seconds. |
| `clock` | [`ClockView`](#clockview) or absent | How much faster the sink's clock runs than the radio's, over the last minute of it playing. |
| `underruns` | integer | Times the sink found nothing to play, this run. |
| `overruns` | integer | Times sound was dropped unplayed because too much waited, this run. |

## SinkView

One place the sound goes.

| Field | Type | |
|---|---|---|
| `sink` | string | Which sink: `speakers`, ... |
| `playing_on` | string or absent | What it plays on, or why it cannot. |

## RdsView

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

## NameView

A station's name as its RDS gave it, where it was heard: what the dial prints, never a name from a list.

| Field | Type | |
|---|---|---|
| `hz` | integer | The listening frequency it was heard on, Hz. |
| `ps` | string |  |
| `pty` | string or null | The programme type, by its name. |
| `age_s` | number | Since it was last read whole, seconds. |

## SoundSpectrum

What you hear, drawn: the spectrogram of the sound after the squelch.

| Field | Type | |
|---|---|---|
| `edges_hz` | list of number | The bands' edges, Hz, lowest first: one more than a column's values. |
| `column_s` | number | The time a column stands for, seconds. |
| `columns` | list of list of number | The columns, oldest first, each a band's power in dB under full scale, lowest band first. |

## FollowMode

Whether the listener follows whoever talks or stays where it is.

One of: `"follow"`, `"lock"`.

## ChannelReading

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

## CallReading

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

## BandSpectrum

The band's spectrum and its last minute.

| Field | Type | |
|---|---|---|
| `lo_hz` | number | The band's low edge, Hz. |
| `hi_hz` | number | The band's high edge, Hz. |
| `dbfs` | list of number | From the low edge to the high, dB under full scale. |
| `floor_dbfs` | number | What one channel's width holds with nothing on it, dB under full scale. |
| `history` | list of list of number | The band over the last minute, oldest first, a row each `row_s`, each row a level as it was measured. |
| `row_s` | number | How long one row of the history covers, seconds. |

## Demodulation

How a channel is turned into sound.

One of: `"am"`, `"nfm"`, `"wfm"`, `"lsb"`, `"usb"`, `"cw"`, `"sam"`.

## SquelchSetting

What opens the squelch, as the squelch command takes it.

| Name | Fields | |
|---|---|---|
| `"by": "off"` |  | Always open. |
| `"by": "snr"` | `db`: number | Open while the channel stands `db` over its own noise. |
| `"by": "tone"` | `hz`: number | Open while this CTCSS tone, Hz, is on the channel; NFM only. |

## ClockView

How much faster the sink's clock runs than the radio's, ppm, with its standard error.

| Field | Type | |
|---|---|---|
| `ppm` | number | Positive when the sink runs fast. |
| `sigma_ppm` | number | The standard error, from the scatter over the minute measured. |

## Code

A CTCSS tone, with its handheld number where it has one.

| Field | Type | |
|---|---|---|
| `hz` | number | The tone, Hz. |
| `number` | integer or null | Its number in the order most handhelds count the 38 standard tones (1 is 67.0 Hz, 8 is 88.5 Hz); null for a tone they do not number. |

## OverSpan

One over of a conversation, as the timeline draws it.

| Field | Type | |
|---|---|---|
| `began_ago_s` | number | How long ago it began, seconds. |
| `ended_ago_s` | number or null | How long ago it ended, seconds; null while it lasts. |
| `peak_db` | number | Its strongest level over the band's floor, dB. |
| `heard` | boolean | Whether the listener was on its channel. |

---

← [The monasd API](../../api.md)
