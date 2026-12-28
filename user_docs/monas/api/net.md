# Bluetooth and Wi-Fi

<!-- Generated from the source by crates/monasd/src/api_doc.rs. Do not edit:
     MONAS_WRITE_API=1 cargo test -p monasd api_reference writes it anew. -->

← [The monasd API](../../api.md)

---

The 2.4 GHz band, its transmitters and their packets. The routes, and what *absent*, *group* and `?since` mean, are on [the first page](../../api.md).

## Band

The band's occupancy, one megahertz to a cell.

| Field | Type | |
|---|---|---|
| `noise_dbfs` | number or null | The noise floor every cell was measured against, dBFS. |
| `window_s` | number | The length of one measuring window, seconds. |
| `cells` | list of [`Cell`](#cell) |  |

## Census

The census, for its own route.

| Field | Type | |
|---|---|---|
| `devices` | list of [`Device`](#device) |  |

## Packets

A packet list, for its route.

| Field | Type | |
|---|---|---|
| `note` | string or null | Why the list is not every packet, when it is not: held, filtered, narrowed to a kind; for LE Coded, which tests its columns are. |
| `packets` | list of [`Packet`](#packet) | Newest first, as on screen; `since` leaves out those numbered up to it. |

## Hits

The hits, for their route.

| Field | Type | |
|---|---|---|
| `note` | string | Where the header fields come from, and whether the session heard more than it keeps. |
| `hits` | list of [`Hit`](#hit) | Oldest first. |

## Fer

The curves, for their route.

| Field | Type | |
|---|---|---|
| `note` | string | What the counts are, and why a device's rate is a ceiling. |
| `bins` | list of [`Bin`](#bin) |  |

## Survey

The survey, for its route.

| Field | Type | |
|---|---|---|
| `refused` | string or null | Why Wi-Fi's receiver does not run, when it does not. |
| `channels` | list of [`Channel`](#channel) |  |
| `least_busy` | [`Verdict`](#verdict) |  |

## Frames

The frames, for their route.

| Field | Type | |
|---|---|---|
| `channel` | integer or null |  |
| `refused` | string or null |  |
| `heard_session` | integer | Frames heard this session, including those the list let go. |
| `frames` | list of [`wifi::Frame`](#wififrame) | Newest first; `since` leaves out those numbered up to it. |

## Airtime

The airtime views, for their route.

| Field | Type | |
|---|---|---|
| `channel` | integer or null | The channel the radio is locked on, when it is. |
| `share` | [`Share`](#share) or absent |  |
| `ledger` | list of [`Spent`](#spent) or absent |  |
| `rhythm` | [`RhythmView`](#rhythmview) or absent |  |

## Paths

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

## Cell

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

## Device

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

## Packet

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

## Hit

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

## Bin

One SNR bin of a frame error curve.

| Field | Type | |
|---|---|---|
| `scope` | string | `all`, or a census device's address as the address mode shows it. |
| `snr_from_db` | number or null |  |
| `snr_to_db` | number or null |  |
| `packets` | integer |  |
| `crc_failed` | integer |  |
| `fer_pct` | [`Sigma`](#sigma) or null | Only where the panel draws a rate. |

## Channel

One channel of the survey.

| Field | Type | |
|---|---|---|
| `channel` | integer |  |
| `busy` | [`Busy`](#busy) or absent |  |
| `airtime` | list of [`FamilyShare`](#familyshare) | The share of its time its frames stated, by family, over its visits. |

## Verdict

Which channel is least busy, or why none can be named yet.

| Field | Type | |
|---|---|---|
| `status` | string | `first_pass`, `no_spread_yet`, `alone`, `few` or `not_apart`. |
| `channels` | list of integer | The quietest channel and those within 2 sigma of it. |
| `visited` | integer or null | Channels visited so far, on the first pass. |
| `passes` | integer or null | Passes more that would settle it, where that can be said. |

## wifi::Frame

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

## Share

The locked channel's share of the time over the last whole seconds.

| Field | Type | |
|---|---|---|
| `frames` | [`AirReading`](#airreading) | The frames' share of the time, mean and standard error. |
| `busy` | [`AirReading`](#airreading) | The energy's busy share. |
| `airtime` | list of [`FamilyShare`](#familyshare) |  |
| `columns` | integer |  |
| `heard_s` | number |  |
| `span_s` | number |  |

## Spent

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

## RhythmView

The gaps between frames, binned, as the rhythm strip draws them.

| Field | Type | |
|---|---|---|
| `bins` | list of integer |  |
| `under` | integer |  |
| `past` | integer |  |
| `corrected` | integer |  |
| `unplaced` | integer |  |

## Router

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

## Changing

How much the path is changing now.

| Field | Type | |
|---|---|---|
| `over_noise` | number | Each beacon against the one 0.3 s before it, in units of what noise alone gives: about 1 for a path that stays. The median over the last `window_s`. |
| `changing` | boolean | `over_noise` is over 1.35. No room that stayed was, and every one somebody walked in, in the takes that was judged on. |
| `window_s` | number |  |

## FromPicture

How far the path is from the picture that was kept.

| Field | Type | |
|---|---|---|
| `kept_s_ago` | integer |  |
| `beacons` | integer | The beacons the picture is the mean of. |
| `change_db` | number | The difference's power as a share of the picture's, in dB, over the last second, and what noise alone would give. |
| `noise_db` | number |  |

## Tone

The response at one tone.

| Field | Type | |
|---|---|---|
| `offset_mhz` | number | From the channel's centre. |
| `db` | number | Against the tones' mean. |
| `sigma_db` | number |  |

## PathSecond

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

## Sigma

A value and its standard uncertainty.

| Field | Type | |
|---|---|---|
| `value` | number |  |
| `sigma` | number |  |

## Advertising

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

## Advertised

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

## Busy

A channel's busy share over its visits.

| Field | Type | |
|---|---|---|
| `mean` | number | The mean share, from 0 to 1. |
| `sigma` | number or null | The standard error of the mean, once there are enough visits. |
| `visits` | integer |  |
| `seconds` | number |  |

## FamilyShare

A share of the time, by family.

| Field | Type | |
|---|---|---|
| `family` | string |  |
| `share` | number | From 0 to 1. |

## Said

What a frame's signalling said, worded as the Frames list words it.

| Field | Type | |
|---|---|---|
| `format` | string | Its format (`HT`, `HE SU`, `11b long`), or for another channel's frame, how far off it is and what kind (`+5 MHz · OFDM`). |
| `rate` | string or null | `54 Mb/s`, `MCS 7`, where it was read. |
| `length_bytes` | integer or null | Its length in octets, where it was read. |
| `network` | string or null | HE and later: the BSS colour and the direction. |

## AirReading

| Field | Type | |
|---|---|---|
| `mean` | number |  |
| `sigma` | number or null |  |

---

← [The monasd API](../../api.md)
