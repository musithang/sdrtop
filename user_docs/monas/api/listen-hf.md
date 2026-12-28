# Listening to shortwave and the ham bands

<!-- Generated from the source by crates/monasd/src/api_doc.rs. Do not edit:
     MONAS_WRITE_API=1 cargo test -p monasd api_reference writes it anew. -->

← [The monasd API](../../api.md)

---

The broadcasters and the voices, band by band. The routes, and what *absent*, *group* and `?since` mean, are on [the first page](../../api.md).

## Shortwave

The shortwave screen's readings.

| Field | Type | |
|---|---|---|
| `band` | string or absent | The shortwave band watched. |
| `place` | [`Place`](#place) or absent | Where the listener is. |
| `bands` | list of [`BandTile`](#bandtile) | The bands allocated to broadcasting where the listener is, and the tropical ones marked; every band without a position. |
| `stations` | list of [`StationRow`](#stationrow) | The band's raster frequencies heard, scheduled or listened to, by frequency. |
| `now` | [`NowCard`](#nowcard) or absent | The station listened to. |
| `clock` | [`ClockReading`](#clockreading) | The time, and the schedule's season. |

## Ham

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

## Place

Where the listener is, by the position set under Options.

| Field | Type | |
|---|---|---|
| `lat` | number | Degrees north. |
| `lon` | number | Degrees east. |
| `region` | integer | The ITU Region, 1 to 3, by the Radio Regulations' lines A, B and C. |
| `tropical` | boolean | Whether the place is in the Tropical Zone of its Region. |

## BandTile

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

## StationRow

One raster frequency that is heard, scheduled or listened to.

| Field | Type | |
|---|---|---|
| `khz` | integer | The raster frequency, kHz. |
| `heard` | number or absent | The carrier over the band's floor, dB, when one is heard. |
| `scheduled` | list of [`Scheduled`](#scheduled) | What the schedule has on it now, aimed at the listener first, then the nearest. |
| `aimed` | boolean | Whether any of it is aimed at the listener. |
| `listened` | boolean | Whether it is the frequency listened to. |

## NowCard

The station listened to.

| Field | Type | |
|---|---|---|
| `khz` | number | The frequency listened to, kHz. |
| `heard` | number or absent | The carrier over the band's floor, dB, when one is heard. |
| `minute` | list of number | Its level over the last minute, oldest first, dB over the floor. |
| `scheduled` | list of [`Scheduled`](#scheduled) | What the schedule has on it now. |
| `mode` | string | `AM` or `SAM`. |
| `width_hz` | number | The listening width, Hz. |
| `sync` | [`CarrierLock`](listen.md#carrierlock) or absent | Where sync AM's loop stands on the carrier. |

## ClockReading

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

## HamPlace

Where the listener is, by the position set under Options.

| Field | Type | |
|---|---|---|
| `lat` | number | Degrees north. |
| `lon` | number | Degrees east. |
| `region` | integer | The ITU Region, 1 to 3, whose band plan is used. |
| `plan` | string | The plan's document and edition. |

## HamTile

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

## SegmentReading

The watched band's voice segment.

| Field | Type | |
|---|---|---|
| `lo_hz` | integer | Its low edge, Hz. |
| `hi_hz` | integer | Its high edge, Hz. |
| `words` | string | What the plan calls it. |
| `every_region` | boolean | Whether it is every Region's together, no position being set. |
| `marks` | list of [`MarkReading`](#markreading) | The frequencies the Region's plan names on the band; none without a Region. |
| `window` | [`HzSpan`](#hzspan) or absent | The part of it inside the radio's usable span; the rest is outside the radio's window, not quiet. |

## HamNow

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

## SignalRow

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

## BeaconBoard

The band's beacon frequency.

| Field | Type | |
|---|---|---|
| `freq_hz` | integer | The beacon frequency, Hz. |
| `sending` | integer | The beacon sending now, by its place in the rotation. |
| `left_s` | number | How long its turn has left, seconds. |
| `clock_off_s` | number or absent | How late the host's clock is against the air, seconds; early is negative. |
| `rows` | list of [`BeaconRow`](#beaconrow) | The eighteen, in the order they send. |

## HamClock

The time, and the light where the listener is.

| Field | Type | |
|---|---|---|
| `utc_unix_s` | integer | Now, seconds since the Unix epoch. |
| `sun_alt_deg` | number or absent | The sun's altitude at the listener, degrees. |
| `day` | boolean or absent | Whether the sun is up at the listener. |
| `local_offset_s` | integer or absent | The local time's offset from UTC, seconds, as the computer keeps it. |

## Allotted

What a band is to broadcasting where the listener is.

| Field | Type | |
|---|---|---|
| `lo_khz` | integer | The low edge of the part allocated to broadcasting here, kHz. |
| `hi_khz` | integer | Its high edge, kHz. |
| `tropics_only` | boolean | Whether it is allocated here only inside the Tropical Zone, which the place is outside. |

## VisitReading

A band as it was when last watched.

| Field | Type | |
|---|---|---|
| `heard` | integer | How many carriers were heard on it. |
| `ago_s` | number | How long ago, seconds. |

## Scheduled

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

## HamVisit

A band as it was when last watched.

| Field | Type | |
|---|---|---|
| `voices` | integer | How many voices were found on it when it was left. |
| `ago_s` | number | How long ago, seconds. |

## ScanMark

A band's place in a running band scan.

| Field | Type | |
|---|---|---|
| `done` | boolean | Whether the scan has been and gone. |
| `now` | boolean | Whether the scan is on it now. |
| `voices` | integer or null | How many voices it found there, once it has been. |

## MarkReading

A frequency the plan names.

| Field | Type | |
|---|---|---|
| `hz` | integer | Its frequency, Hz. |
| `name` | string | What the plan calls it. |
| `kind` | string | `beacons`, `dxpedition`, `sstv`, `qrp`, `emergency` or `calling`. |

## HzSpan

A stretch of frequency, Hz.

| Field | Type | |
|---|---|---|
| `lo_hz` | number | Its low edge, Hz. |
| `hi_hz` | number | Its high edge, Hz. |

## OverReading

One over on the listened frequency.

| Field | Type | |
|---|---|---|
| `began_ago_s` | number | How long ago it began, seconds. |
| `length_s` | number | How long it lasted, seconds. |
| `peak_db` | number | Its strongest, dB over the floor. |

## HamPlaying

What is played back in place of live.

| Field | Type | |
|---|---|---|
| `what` | string | `earlier` for the last two minutes, `over` for an over of the airband's desk, `alert` for one of NOAA Weather Radio's. |
| `from_ago_s` | number or null | How long ago what plays began, seconds, for the last two minutes. |
| `length_s` | number | How long it is, seconds. |
| `played_s` | number | How much of it has been played, seconds. |
| `missed_s` | number | How long live was heard meanwhile, seconds. |

## BeaconRow

One beacon of the rotation.

| Field | Type | |
|---|---|---|
| `call` | string | Its call. |
| `place` | string | Where it stands. |
| `dashes` | list of boolean or absent | Which of its four dashes (100 W, 10 W, 1 W, 0.1 W) were heard in its last turn. |
| `sending` | boolean | Whether it is sending now. |

## SiteReading

The site the schedule says a broadcast is sent from.

| Field | Type | |
|---|---|---|
| `name` | string | The site's name, as the schedule's table of sites gives it. |
| `country` | string | The country it is in. |
| `path` | [`PathReading`](#pathreading) or absent | From the listener to it. |

## PathReading

The light along the path from the listener to a site.

| Field | Type | |
|---|---|---|
| `km` | number | Great-circle distance, km. |
| `bearing_deg` | number | The bearing from the listener, degrees from north. |
| `compass` | string | That bearing as one of eight compass points. |
| `midpoint_sun_deg` | number | The sun's altitude at the path's midpoint, degrees. |
| `dark` | boolean | Whether the midpoint is in darkness: the sun more than 6 degrees under the horizon. |

---

← [The monasd API](../../api.md)
