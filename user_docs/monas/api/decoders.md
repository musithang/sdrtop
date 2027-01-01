# The decoders and the slow measurements

<!-- Generated from the source by crates/monasd/src/api_doc.rs. Do not edit:
     MONAS_WRITE_API=1 cargo test -p monasd api_reference writes it anew. -->

← [The monasd API](../../api.md)

---

The pager, the aircraft, Iridium, FT8, the doppler lab and the floor lab. The routes, and what *absent*, *group* and `?since` mean, are on [the first page](../../api.md).

## Pages

The pages, for their own route.

| Field | Type | |
|---|---|---|
| `masked` | boolean |  |
| `mine` | integer or null |  |
| `pages` | list of [`PageView`](#pageview) | Oldest first, each with its number; `since` leaves out the ones numbered up to it. |

## Aircraft

The aircraft, for their own route and for the screen.

| Field | Type | |
|---|---|---|
| `aircraft` | list of [`Plane`](#plane) |  |

## Night

All that has been worked out, for its own route and for the screen.

| Field | Type | |
|---|---|---|
| `listened_s` | number | Seconds listened, of the calls held. |
| `calls` | integer | Ring calls held: two days' at most. |
| `passes` | integer | Separate passes heard, of all satellites. |
| `answered_ago_s` | number or absent | Seconds since the answers below were worked out. |
| `clock_jumped` | boolean | What was heard before was dropped: the computer had slept, or its clock was set. |
| `time` | [`Time`](#time) or absent | What time it is, as the satellites say in their broadcasts. |
| `place` | [`Spot`](#spot) or absent | Where the radio is. |
| `under` | [`Under`](#under) or absent | Before there is a place: the ground under a beam that was heard. |
| `crystal` | [`Crystal`](#crystal) or absent | How far off the radio's own frequency is. |
| `window` | [`Window`](#window) or absent | Which way the aerial sees. |
| `ways` | list of [`Way`](#way) or absent | How much is heard each way, north first and round by east. What stands in the way is not known. |
| `satellites_known` | integer | Satellites with an orbit worked out, of 66. |
| `overhead` | list of [`Up`](#up) or absent | Those of them over the horizon now, highest first. |
| `next` | list of [`Rising`](#rising) or absent | Those of them that come up next, soonest first. |

## Satellite

One satellite, as far as it is known.

| Field | Type | |
|---|---|---|
| `satellite` | integer | Iridium's own number for it, 0 to 127. Not its name in any catalogue. |
| `heard_ago_s` | number or absent | Seconds since its last call. |
| `now` | [`Now`](#now) or absent | Where it is now, by its orbit. Absent under the horizon. |
| `pass` | [`Passing`](#passing) or absent | The pass it is on, or the last one it was heard on. |
| `foretold` | [`Foretold`](#foretold) or absent | What was said of that pass before it began. |
| `late` | [`Lateness`](#lateness) or absent | How much later than that it came. |
| `last_beam` | [`HeardBeam`](#heardbeam) or absent | The beam it was last heard in, on that pass. Not the beam you are under: strong ones come in from their sides. |
| `beams` | list of [`Beam`](#beam) or absent | Where the 48 beams lie under a satellite, those known so far. All of them carry the same. |
| `you` | [`UnderIt`](#underit) or absent | Where you lie among them, while it is up. |
| `earlier` | list of [`Earlier`](#earlier) or absent | Its passes before that one, newest first. |
| `next` | [`Next`](#next) or absent | When it comes up again. |

## Decodes

The decodes, for their own route.

| Field | Type | |
|---|---|---|
| `decodes` | list of [`Decode`](#decode) | Oldest first; `since` leaves out the ones numbered up to it. |
| `note` | string or null | What the list cannot hold or no longer holds, when that is anything. |

## Doppler

The doppler lab's readings, for their route.

| Field | Type | |
|---|---|---|
| `relative_to` | string | What every frequency here is relative to. |
| `carriers` | list of [`CarrierView`](#carrierview) |  |
| `differential` | list of [`DiffView`](#diffview) | Oldest first; free of our oscillator. |
| `differential_refused` | string or null | Why there is no differential, when there cannot be one. |
| `missed` | integer | Rows newer than `since` the history had already let go: a client polling too slowly is told what it missed rather than handed a gap. |
| `feed` | [`pager::Feed`](snapshot.md#pagerfeed) |  |

## Floor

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
| `feed` | [`pager::Feed`](snapshot.md#pagerfeed) |  |

## PageView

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

## Plane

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

## Time

The satellites' own time. Seconds are of UTC.

| Field | Type | |
|---|---|---|
| `unix_s` | number | Seconds since 1970, now. |
| `within_s` | number | How far off it may be. Never said to be under a tenth of a second: what the radio holds its samples back by is not known. |
| `computer_ahead_s` | number | How far this computer's clock is ahead of it; below zero, behind. More than a day, and one of the two is wrong. |
| `satellite` | integer | Whose broadcast said it last. |
| `heard_ago_s` | number |  |

## Spot

| Field | Type | |
|---|---|---|
| `latitude_deg` | number |  |
| `longitude_deg` | number |  |
| `within_km` | number | How far off it may be. Never said to be under 2 km. |
| `residual_hz` | number | What the calls' pitch still differs by, rms. |
| `calls` | integer | Calls it is from. |

## Under

| Field | Type | |
|---|---|---|
| `satellite` | integer |  |
| `beam` | integer |  |
| `latitude_deg` | number |  |
| `longitude_deg` | number |  |
| `within_km` | number |  |

## Crystal

The radio's frequency error, taking the satellites' for none.

| Field | Type | |
|---|---|---|
| `ppm` | number | Over the last hour it was heard in. Above zero, what is received reads too high. |
| `hz` | number | The same at the ring channel. |
| `hours` | list of [`CrystalHour`](#crystalhour) | Hour by hour, oldest first. |

## Window

| Field | Type | |
|---|---|---|
| `faces` | string | `towards` one way, or `all_round`. |
| `bearing_deg` | number or null | Degrees clockwise from true north, when it faces one way. |
| `within_deg` | number or null |  |

## Way

| Field | Type | |
|---|---|---|
| `way` | string | `N`, `NE`, and so on. |
| `share` | number or absent | The share of the time a satellite 9 to 60 degrees up there was heard. |
| `half_from_deg` | number or absent | How high one must be to be heard half of the time. |

## Up

| Field | Type | |
|---|---|---|
| `satellite` | integer |  |
| `bearing_deg` | number | Degrees clockwise from true north. |
| `elevation_deg` | number |  |
| `range_km` | number |  |
| `heard_ago_s` | number | Since its last call. |

## Rising

| Field | Type | |
|---|---|---|
| `satellite` | integer |  |
| `in_s` | number |  |
| `bearing_deg` | number | Where it comes up, degrees clockwise from true north. |
| `top_deg` | number | How high it will get. |

## Now

| Field | Type | |
|---|---|---|
| `bearing_deg` | number | Degrees clockwise from true north. |
| `elevation_deg` | number |  |
| `range_km` | number | In a straight line. |
| `coming_km_s` | number | Kilometres a second it comes nearer by; under zero, it goes. |
| `latitude_deg` | number | The ground under it, and how high over that it is. |
| `longitude_deg` | number |  |
| `height_km` | number |  |

## Passing

| Field | Type | |
|---|---|---|
| `rose_ago_s` | number | Seconds since it rose. |
| `sets_in_s` | number | Seconds until it sets; under zero, it has set. |
| `highest_in_s` | number | Seconds until it is highest; under zero, it has been. |
| `highest_deg` | number |  |
| `highest_at_deg` | number | Which way that is, degrees clockwise from true north. |
| `nearest_km` | number | How near it comes, in a straight line. |
| `calls` | list of [`CallSaid`](#callsaid) | Its calls that were heard, by time. |
| `unread` | list of [`Found`](#found) | Its bursts that were found and could not be read, by time. They are taken for its own by when they came and at what pitch. |
| `not_listening` | list of [`Gap`](#gap) | Stretches of it the radio was not listening through: silence there says nothing. |

## Foretold

| Field | Type | |
|---|---|---|
| `made_before_s` | number | How long before it rose that was said. |
| `points` | list of [`Foreseen`](#foreseen) | By time. |

## Lateness

| Field | Type | |
|---|---|---|
| `by_s` | number | Seconds later than foretold; under zero, earlier. |
| `within_s` | number |  |
| `crystal_moved_hz` | number | Hertz every call read higher than foretold: the crystal has moved. |

## HeardBeam

| Field | Type | |
|---|---|---|
| `beam` | integer |  |
| `ago_s` | number |  |

## Beam

| Field | Type | |
|---|---|---|
| `beam` | integer |  |
| `ahead_km` | number | Its middle on the ground, from the point under the satellite: the way it flies among the stars, and to the right of that. |
| `right_km` | number |  |
| `calls` | integer | Calls it is from. |

## UnderIt

| Field | Type | |
|---|---|---|
| `ahead_km` | number |  |
| `right_km` | number |  |

## Earlier

| Field | Type | |
|---|---|---|
| `ago_s` | number | Seconds since it began, or since listening to it did. |
| `highest_deg` | number | How high it got while the radio listened. |
| `highest_at_deg` | number | Which way that was. |
| `heard` | number | The share of the time it was heard, 0 to 1. |

## Next

| Field | Type | |
|---|---|---|
| `in_s` | number |  |
| `lasts_s` | number |  |
| `rises_at_deg` | number | Where it comes up, degrees clockwise from true north. |
| `highest_deg` | number |  |
| `highest_at_deg` | number |  |

## Decode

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
| `clock` | [`ClockVerdict`](snapshot.md#clockverdict) or null | The clock verdict the cycle was read with. |
| `margin_min_db` | number | The least margin a data symbol was decided by. |
| `held` | boolean or null | Whether the radio held its level in the cycle. |
| `floor_db_hz` | number or null |  |
| `unread` | string or null | `start` or `end`: the part of the transmission read as unknown. |

## CarrierView

One carrier: its settings, why it is not measured if it is not, and its rows.

| Field | Type | |
|---|---|---|
| `hz` | integer |  |
| `span_hz` | number |  |
| `resolution_hz` | number |  |
| `refused` | string or null | Why the tuning cannot hold this carrier, when it cannot. |
| `discarded` | integer | Windows thrown away because the tuning changed inside them. |
| `rows` | list of [`RowView`](#rowview) | Oldest first; `since` leaves out the ones numbered up to it. |

## DiffView

One carrier's shift against the first's, for one window.

| Field | Type | |
|---|---|---|
| `seq` | integer |  |
| `at_unix_ms` | integer |  |
| `fi_hz` | integer | The carrier differenced against the first. |
| `line` | [`doppler::LineView`](#dopplerlineview) or absent |  |

## Span

A frequency span, Hz, absolute.

| Field | Type | |
|---|---|---|
| `from_hz` | number |  |
| `to_hz` | number |  |

## CellView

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

## floor::LineView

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

## GridView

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

## ZoomView

The band at full resolution over the chosen span.

| Field | Type | |
|---|---|---|
| `from_hz` | number | Its first bin's centre, Hz, absolute. |
| `bin_hz` | number |  |
| `excess_db` | list of number | Each bin's excess over the floor, dB. |
| `spread` | list of number | Each bin's spread. |

## Link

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

## Callsign

The flight's callsign, as its identification frame spelled it.

| Field | Type | |
|---|---|---|
| `text` | string |  |
| `age_s` | number | Since the frame that said it, as every `age_s` here. |

## Height

| Field | Type | |
|---|---|---|
| `feet` | integer | Above the standard pressure level for `barometric`, above the ellipsoid for `geometric`. |
| `source` | string | `barometric` (pressure altitude, uncorrected) or `geometric` (GNSS). |
| `age_s` | number |  |

## Climb

| Field | Type | |
|---|---|---|
| `feet_per_minute` | integer | Below zero descending. |
| `source` | string | `barometric` or `geometric`. |
| `age_s` | number |  |

## GroundSpeed

| Field | Type | |
|---|---|---|
| `knots` | number | Over the ground, from the aircraft's own velocity frame. |
| `age_s` | number |  |

## Course

| Field | Type | |
|---|---|---|
| `degrees` | number | Degrees clockwise from true north, over the ground. |
| `age_s` | number |  |

## Airspeed

| Field | Type | |
|---|---|---|
| `kind` | string | `indicated` or `true`. |
| `knots` | integer | Through the air: never a ground speed. |
| `age_s` | number |  |

## Position

| Field | Type | |
|---|---|---|
| `latitude_deg` | number |  |
| `longitude_deg` | number |  |
| `fresh` | boolean | Younger than the freshness limit: where it is, rather than where it was. |
| `age_s` | number |  |

## Look

Where to look, from the station, on the sphere.

| Field | Type | |
|---|---|---|
| `bearing_deg` | number | Degrees clockwise from true north. |
| `elevation_deg` | number | Degrees above the geometric horizon, refraction aside. |
| `distance_km` | number | Along the ground. |

## Pass

The closest point of the course, as forecast.

| Field | Type | |
|---|---|---|
| `in_s` | number | Seconds from now; below zero when it has passed. |
| `distance_km` | number | From the station, along the ground. |
| `bearing_deg` | number | Where to look then. |
| `elevation_deg` | number |  |
| `basis` | string | `FORECAST`. |

## PathPoint

A resolved position behind the aircraft.

| Field | Type | |
|---|---|---|
| `age_s` | number |  |
| `latitude_deg` | number |  |
| `longitude_deg` | number |  |
| `feet` | integer or null | The height the aircraft had last said when this position was resolved, or null before it had said one. |

## Level

How clearly one frame stood out.

| Field | Type | |
|---|---|---|
| `age_s` | number |  |
| `contrast` | number | The preamble's pulses over its gaps, 0 to 1: a relative level, not a power. |

## CrystalHour

| Field | Type | |
|---|---|---|
| `ago_s` | number | Seconds ago. |
| `ppm` | number |  |
| `calls` | integer |  |

## CallSaid

One call, what it said to everybody.

| Field | Type | |
|---|---|---|
| `ago_s` | number |  |
| `offset_hz` | number | Hertz over the ring channel, as the radio read it: the satellite's motion and the radio's own error. |
| `off_foretold_hz` | number or null | Hertz over what was foretold for that moment, where something was. |
| `beam` | integer or null | The beam. A call gives either that and the ground under it, or the satellite's own place and height. |
| `latitude_deg` | number |  |
| `longitude_deg` | number |  |
| `height_km` | number or null |  |
| `level_db` | number or null | A symbol's energy over the noise in one hertz. |
| `again_in_s` | number or null | Seconds until this beam is called again, as it says. |
| `broadcast_slot` | integer or null | The slot and the sub-band of the beam's broadcast channel. |
| `broadcast_sub_band` | integer or null |  |

## Found

A burst that could not be read.

| Field | Type | |
|---|---|---|
| `ago_s` | number |  |
| `offset_hz` | number | Hertz over the ring channel, as the radio read it. |
| `level_db` | number | A symbol's energy over the noise in one hertz. |

## Gap

| Field | Type | |
|---|---|---|
| `from_ago_s` | number |  |
| `to_ago_s` | number |  |

## Foreseen

| Field | Type | |
|---|---|---|
| `in_s` | number | Seconds from now; under zero, that long ago. |
| `offset_hz` | number |  |

## RowView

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

## doppler::LineView

A line: its offset in Hz, and that offset's standard uncertainty.

| Field | Type | |
|---|---|---|
| `hz` | number |  |
| `sigma_hz` | number |  |

---

← [The monasd API](../../api.md)
