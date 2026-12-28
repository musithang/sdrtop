# Listening to the airband and the weather radio

<!-- Generated from the source by crates/monasd/src/api_doc.rs. Do not edit:
     MONAS_WRITE_API=1 cargo test -p monasd api_reference writes it anew. -->

← [The monasd API](../../api.md)

---

An airport's frequencies, and NOAA Weather Radio's seven channels. The routes, and what *absent*, *group* and `?since` mean, are on [the first page](../../api.md).

## Airband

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
| `follow` | [`FollowMode`](listen.md#followmode) | Whether the listener follows whoever talks. |
| `hold_left_s` | number or null | How much longer the channel just heard is held for its reply, seconds; null when nothing is held. |
| `source` | [`AirSource`](#airsource) | Where the airports and their frequencies come from. |

## Noaa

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

## AirportName

The airport watched.

| Field | Type | |
|---|---|---|
| `ident` | string | Its ICAO ident, or OurAirports' own where it has none. |
| `name` | string | Its name as OurAirports gives it. |

## NearAirport

An airport near the station.

| Field | Type | |
|---|---|---|
| `ident` | string | Its ICAO ident, or OurAirports' own where it has none. |
| `name` | string | Its name as OurAirports gives it. |
| `km` | number | How far from the station, km. |
| `bearing_deg` | number | Which way from the station, degrees from true north. |
| `watched` | boolean | Whether it is the airport watched. |

## DeskLine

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

## AirWindow

The radio's usable window.

| Field | Type | |
|---|---|---|
| `lo_hz` | number | The low edge of what the radio hears clear of its own filter's slopes, Hz. |
| `hi_hz` | number | Its high edge, Hz. |
| `centre_hz` | integer | The radio's centre, Hz. |

## AirSpectrum

The live spectrum over the desk's watched frequencies.

| Field | Type | |
|---|---|---|
| `lo_hz` | number | Its low and high edges: the lowest and highest frequency the window holds, Hz. |
| `hi_hz` | number | Its high edge, Hz. |
| `dbfs` | list of number | From the low edge to the high, dB under full scale. |
| `floor_dbfs` | number | What one channel's width holds with nothing on it, dB under full scale. |

## AirOver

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

## AirPlayback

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

## AirListening

Who is heard now.

| Field | Type | |
|---|---|---|
| `hz` | integer | The frequency listened to, Hz. |
| `kind` | string or absent | Its role on the desk. |
| `talking_for_s` | number or absent | How long the over on it has lasted, seconds. |
| `snr_db` | number or absent | Its level over its own noise, dB. |

## AirSource

Where the airports and their frequencies come from.

| Field | Type | |
|---|---|---|
| `name` | string | The source and its terms. |
| `fetched` | string | The day the embedded copy was fetched. |

## NoaaChannel

One of the seven channels.

| Field | Type | |
|---|---|---|
| `number` | integer | Its number, 1 to 7 by frequency. |
| `hz` | integer | Its frequency, Hz. |
| `level_db` | number or absent | Its level over the band's floor, dB. |
| `change_db` | number or absent | How much stronger it is than ten minutes ago, dB. |
| `minutes_db` | list of number or null | Its level minute by minute over the last hour, oldest first; null for a minute with nothing measured. |
| `likely` | [`Likely`](#likely) or absent | The transmitter it likely is. |

## Listed

A transmitter on the list round the station, on any of the channels.

| Field | Type | |
|---|---|---|
| `call` | string |  |
| `number` | integer | Its channel's number. |
| `km` | number |  |
| `bearing_deg` | number | The way to it, degrees clockwise from north. |

## Alert

An alert heard.

| Field | Type | |
|---|---|---|
| `heard_unix_ms` | integer | When its first header began, by the host's clock. |
| `header` | [`AlertHeader`](#alertheader) or absent | What it said; absent for a header that began and was not read. |
| `on` | list of [`AlertCopy`](#alertcopy) | The channels it was heard on: those that kept the message whole first, then the clearest. |

## ChannelName

A frequency's channel, by its name on the raster.

| Field | Type | |
|---|---|---|
| `name` | string | As a pilot dials it ("118.035"). |
| `hz` | integer | Where it is, Hz. |

## Likely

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

## AlertHeader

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

## AlertCopy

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

## AlertPlace

A place an alert is for.

| Field | Type | |
|---|---|---|
| `code` | string | Its six digits as sent: the part, the state, the county. |
| `part` | string or absent | The part of the county, as "northwest"; absent for all of it. |
| `county` | string or absent | The county; absent for a whole state and for a code not listed. |
| `state` | string or absent | Its state's two letters. |

---

← [The monasd API](../../api.md)
