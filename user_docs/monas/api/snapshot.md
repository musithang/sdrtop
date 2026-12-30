# The snapshot

<!-- Generated from the source by crates/monasd/src/api_doc.rs. Do not edit:
     MONAS_WRITE_API=1 cargo test -p monasd api_reference writes it anew. -->

← [The monasd API](../../api.md)

---

Everything the engine reads, in one answer, group by group. The routes, and what *absent*, *group* and `?since` mean, are on [the first page](../../api.md).

## Snapshot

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
| `castaway` | group of [`Castaway`](#castaway) |  |
| `ft8` | group of [`Ft8`](#ft8) |  |
| `demod` | group of [`Demod`](#demod) |  |
| `net` | group of [`Net`](#net) |  |

## view::Radio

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

## Signal

The signal's figures as the Lab benches print them: the frame taken at the last quarter-second tick, and channel power as the S-meter reads it.

| Field | Type | |
|---|---|---|
| `peak_to_nf_db` | number or absent |  |
| `channel_power_dbfs` | number or absent | Approximate: the S-meter's smoothed readout. |
| `occupied_bw_hz` | integer or absent | The carrier's, so a gap between bursts does not occupy the span. |
| `noise_floor_dbfs` | number or absent |  |

## Iq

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

## Vitals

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

## Recording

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

## Pager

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

## Adsb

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

## Castaway

The receiver's summary, for the snapshot. It holds no place.

| Field | Type | |
|---|---|---|
| `readiness` | string | `waiting`, `listening`, `beside_the_channel` or `too_slow`. |
| `readiness_detail` | string or null | What to do about it, in words, when it is not listening. |
| `listened_s` | number | Seconds listened, of the calls held. |
| `calls` | integer | Ring calls held: two days' at most. |
| `placed` | boolean | Whether a place has been worked out. |
| `feed` | [`pager::Feed`](#pagerfeed) |  |

## Ft8

The decoder's summary, for the snapshot.

| Field | Type | |
|---|---|---|
| `decoding` | boolean | Whether a cycle is being decoded now. |
| `decoded_session` | integer |  |
| `held` | integer | Decodes held, at most the newest few hundred. |
| `clock` | [`ClockVerdict`](#clockverdict) or absent | The clock as the band hears it: the decodes' median time offset. |
| `last_cycle` | [`Cycle`](#cycle) or absent |  |
| `feed` | [`pager::Feed`](#pagerfeed) |  |

## Demod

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

## Net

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

## Stage

One gain stage: what it is set to, and what that gives in dB.

| Field | Type | |
|---|---|---|
| `name` | string |  |
| `setting` | number | The stage's setting as stored: dB, or the radio's own step. |
| `db` | number or absent |  |

## Boost

The front end's boost (an amplifier, or the tuner's AGC) and whether it is on.

| Field | Type | |
|---|---|---|
| `name` | string |  |
| `on` | boolean |  |

## Reference

Our oscillator's error, what it was measured against, and how long ago.

| Field | Type | |
|---|---|---|
| `provenance` | string | `relative`, `referenced` or `traceable`. |
| `ppm` | number |  |
| `sigma_ppm` | number |  |
| `source` | string |  |
| `age_s` | integer |  |

## Irr

The image rejection the imbalance allows, capped where the formula runs away: as the imbalance approaches zero it gives hundreds of dB, and no front end measures that.

| Field | Type | |
|---|---|---|
| `db` | number |  |
| `at_least` | boolean | `db` is a floor: the formula said more, and more is arithmetic, not a radio. |

## Lost

Samples lost: by the driver before the engine saw them, or by the engine's own intake.

| Field | Type | |
|---|---|---|
| `all` | integer |  |
| `driver` | integer |  |
| `monas` | integer |  |

## RadioDrops

The radio's own count of what it dropped since the stream started.

| Field | Type | |
|---|---|---|
| `stream` | integer |  |
| `longest_ms` | number | The longest of them, in milliseconds of samples. |

## Throughput

The link's traffic: on the bus, where the radio's wire format is known, else what was delivered; and the ceiling the radio's top rate would need.

| Field | Type | |
|---|---|---|
| `what` | string | `bus` or `delivered`. |
| `mb_s` | number |  |
| `ceiling_mb_s` | number |  |
| `utilisation` | number | `mb_s` over the ceiling, from 0 to 1. |

## Dropped

A count lately and over the session.

| Field | Type | |
|---|---|---|
| `recent` | integer |  |
| `session` | integer |  |

## pager::Feed

A sample feed's account: what it took, what it lost, and how hard its worker works.

| Field | Type | |
|---|---|---|
| `blocks_in` | integer |  |
| `gaps` | integer | Breaks in the stream the worker saw. |
| `blocks_lost` | integer | Blocks lost inside those breaks. |
| `refused` | integer | Blocks the feed had no room for, lately and over the session. |
| `refused_session` | integer |  |
| `load` | number or null | The worker's time per block over the stream time it covered: above 1 it falls behind. |

## Funnel

What the receiver made of every preamble it found, over the session.

| Field | Type | |
|---|---|---|
| `accepted` | integer | Passed the CRC; no bit is ever repaired. |
| `crc_rejected` | integer | Candidates that looked like DF17 and failed the CRC. |
| `unsupported_format` | integer | Candidates whose header was another downlink format. |
| `incomplete` | integer | Too short to read: cut off by the end of a receive epoch. |
| `ambiguous` | integer | Candidates close together that read as different valid frames: neither is believed. |

## ClockVerdict

The clock as heard: the median of the decodes' DT, their spread, and how many it rests on.

| Field | Type | |
|---|---|---|
| `median_dt_s` | number |  |
| `spread_s` | number |  |
| `decodes` | integer |  |

## Cycle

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

## Fm

| Field | Type | |
|---|---|---|
| `peak_dev_hz` | number |  |
| `rms_dev_hz` | number |  |
| `carrier_offset_hz` | number |  |

## Am

| Field | Type | |
|---|---|---|
| `depth_pct` | number |  |
| `positive_pct` | number |  |
| `negative_pct` | number |  |
| `carrier_dbfs` | number |  |

## Pilot

| Field | Type | |
|---|---|---|
| `state` | string | `absent`, `marginal` (detectable, below a trustworthy injection) or `locked`. |
| `deviation_hz` | number |  |
| `injection_pct` | number |  |

## Ctcss

| Field | Type | |
|---|---|---|
| `tone_hz` | number |  |
| `deviation_hz` | number |  |
| `margin_db` | number |  |

## Rds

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

## NetFeed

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

---

← [The monasd API](../../api.md)
