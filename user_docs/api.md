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

**Contents:** [Conventions](#conventions) · [Routes](#routes) · [Types](#types) · [Commands and events](monas/api/commands.md)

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

**What you can lean on.** A test holds each release to what the one before it
answered: a field keeps its name and its type, and a command keeps working as
it was sent. New fields, commands and names for a value do appear, so skip what
you don't know. If something has to break, the changelog says so.

**The testimony** of a group:

| Field | Type | |
|---|---|---|
| `at_unix_ms` | integer or null | When it was measured, in milliseconds since the Unix epoch: for a reader on another machine. Reported as stamped; never used to decide staleness, which runs on the monotonic clock. |
| `stale` | boolean | Whether it has stopped being live, by its `Staleness` rule. |
| `feed_loss` | boolean | Whether the feed lost samples inside the span it covers, by its `FeedSpan`: its counts are then lower bounds. |
| `absent` | string or null | Why there is no value, where there is none. |

## Routes

### [The radio, the spectrum and the recordings](monas/api/radio.md)

| Route | What it serves | Returns |
|---|---|---|
| `GET /v1/health` | Whether the radio is delivering, and which radio, where, doing what; the samples lost this session, split as the timing bench splits them; each sample feed's own account; and what the process costs the machine. | [`Health`](monas/api/radio.md#health) |
| `GET /v1/radios` | The radios found at start, verified or reasoned, and which one runs. | list of [`server::Radio`](monas/api/radio.md#serverradio) |
| `GET /v1/config` | The engine's blocks of the config as they would be saved now. Only the engine's: the server's own block, with its token, is not among them, so there is nothing to withhold. | the engine's blocks of the config, as JSON |
| `GET /v1/provenance` | Where the measurements come from: the same fields an export's header carries, by the same names. | an object: `monas` (the version) and each header field by name, as text |
| `GET /v1/spectrum` | The latest spectrum frame with its testimony, or why there is none. Its own route, so a client that wants the figures is not sent thousands of bins with every snapshot. | group of [`spectrum::Frame`](monas/api/radio.md#spectrumframe) or absent |
| `POST /v1/recording` | Start a SigMF recording into the recordings folder, named by the time, with `{"seconds": .., "gigabytes": ..}` in place of the config's limits where given: answered as a command is. | [a reply](monas/api/commands.md#commands) |
| `POST /v1/recording/stop` | Stop the recording running, keeping every block already captured: answered as a command is. | [a reply](monas/api/commands.md#commands) |
| `GET /v1/recordings` | The recordings in the recordings folder, oldest first. Their data stays on this machine; their metadata is one route further. | [`Listing`](monas/api/radio.md#listing) |
| `GET /v1/recordings/{name}` | One recording's `.sigmf-meta`, by the name the listing gives it: what it holds, where its samples are missing and why, and how it ended. | the recording's `.sigmf-meta`, as JSON; 404 for a name the folder does not hold |
| `POST /v1/export` | Write the CSV export of what the engine computes, as the terminal's export key does: NET's six files in a NET mode, the FT8 decodes in an FT8 mode, into the folder the recordings go to. Answered as a command is, each file named with its rows. | [a reply](monas/api/commands.md#commands) |

### [The snapshot](monas/api/snapshot.md)

| Route | What it serves | Returns |
|---|---|---|
| `GET /v1/snapshot` | Everything the engine reads: each reading a value or the reason it has none, each group with its testimony. Built from a copy of the state, so the engine's lock is held only for the copy. | [`Snapshot`](monas/api/snapshot.md#snapshot) |

### [The decoders and the slow measurements](monas/api/decoders.md)

| Route | What it serves | Returns |
|---|---|---|
| `GET /v1/pager` | The pages the pager shows, as it shows them: masked, only the kind and length; answering one address, only that address's. | group of [`Pages`](monas/api/decoders.md#pages) |
| `GET /v1/adsb` | The aircraft heard, each field with the age of the frame that said it, where to look for each from the station, and when a straight course brings each closest, labelled as the forecast it is. | group of [`Aircraft`](monas/api/decoders.md#aircraft) |
| `GET /v1/castaway` | What a radio that knows nothing has worked out from Iridium's ring calls: where it is, its frequency error, which way its aerial sees and which satellites are overhead, each with how far off it may be or why there is none yet. The place is your own. | group of [`Night`](monas/api/decoders.md#night) |
| `GET /v1/castaway/satellites/{number}` | One Iridium satellite by its own number, 0 to 127: the pass it is on or was last on with every call of it, what had been foretold of that pass and how late it came, where its beams lie, and when it comes again. | group of [`Satellite`](monas/api/decoders.md#satellite); 404 for a number no satellite can have |
| `GET /v1/ft8` | The FT8 decodes held, each with what it measured beside what it said: the CSV export's account, as JSON. | group of [`Decodes`](monas/api/decoders.md#decodes) |
| `GET /v1/doppler` | The doppler lab's rows newer than `since`, each carrier's and the differential's, with what every frequency is relative to. | group of [`Doppler`](monas/api/decoders.md#doppler) |
| `GET /v1/floor` | The floor lab's exposure: its depth, the band in cells, the lines chance does not explain and the grids they fall on, relative to a floor it names. | group of [`Floor`](monas/api/decoders.md#floor) |

### [Listening](monas/api/listen.md)

| Route | What it serves | Returns |
|---|---|---|
| `GET /v1/listen` | What is listened to and what was heard: the listening frequency and the radio's centre apart, the channel's level over its own noise, the squelch and why, and where the sound stands on its way out. | group of [`Listen`](monas/api/listen.md#listen) |
| `GET /v1/listen/watch` | A band watched whole: every channel's level over the band's floor, the conversations heard with their codes where the listener measured them, the band's spectrum and its last minute, and how the listener follows. | group of [`Watch`](monas/api/listen.md#watch) |
| `POST /v1/listen/recording` | Record what is listened to into the recordings folder: a WAV of the sound before the volume, and a journal of every tuning and loss in it, answered as a command is. | Response |
| `POST /v1/listen/recording/stop` | Stop the sound recording, writing what was taken: answered as a command is. | Response |

### [Listening to shortwave and the ham bands](monas/api/listen-hf.md)

| Route | What it serves | Returns |
|---|---|---|
| `GET /v1/listen/shortwave` | The shortwave screen: the broadcasting bands where the listener is, the stations of the band watched (each carrier heard, and what the schedule has on it, kept apart), the listened station's card, and the clock with the schedule's season. | group of [`Shortwave`](monas/api/listen-hf.md#shortwave) |
| `GET /v1/listen/ham` | The ham voice screen: the amateur bands and the voices found on each, the watched band's voice segment by the plan of the station's Region, each signal in it (a voice, or a carrier or data, which are not), the listened frequency's last two minutes and its overs, the beacons on a clock checked against the air, and the light where the station is. | group of [`Ham`](monas/api/listen-hf.md#ham) |

### [Listening to the airband and the weather radio](monas/api/listen-vhf.md)

| Route | What it serves | Returns |
|---|---|---|
| `GET /v1/listen/airband` | The airband screen: the airports near the station, the watched desk's frequencies each with its level or why it has none, the radio's window, every over kept this session, the one playing back, and who is heard. | group of [`Airband`](monas/api/listen-vhf.md#airband) |
| `GET /v1/listen/noaa` | The weather radio screen: NOAA Weather Radio's seven channels, each with its level, its last hour and the transmitter it likely is, and every alert read on any of them this session. | group of [`Noaa`](monas/api/listen-vhf.md#noaa) |

### [Bluetooth and Wi-Fi](monas/api/net.md)

| Route | What it serves | Returns |
|---|---|---|
| `GET /v1/net/band` | The 2.4 GHz band's occupancy, one megahertz to a cell: the occupancy export's account, unobserved cells unobserved rather than zero. | group of [`Band`](monas/api/net.md#band) or absent |
| `GET /v1/net/census` | The census of transmitters, in the panel's order, addresses shown as the panel shows them: the census export's account. | group of [`Census`](monas/api/net.md#census) |
| `GET /v1/net/ble` | The LE 1M and 2M packet list as it is showing, newest first, each with what was measured of it: the BLE export's account. `?since=N` sends only packets numbered after `N`. | group of [`Packets`](monas/api/net.md#packets) |
| `GET /v1/net/coded` | The LE Coded packet list, the same way. | group of [`Packets`](monas/api/net.md#packets) |
| `GET /v1/net/bt` | The classic Bluetooth hits kept, oldest first: the BR/EDR export's account. | group of [`Hits`](monas/api/net.md#hits) |
| `GET /v1/net/fer` | The frame error rate against SNR, all traffic and each device: the FER export's account. | group of [`Fer`](monas/api/net.md#fer) |
| `GET /v1/net/wifi/survey` | The Wi-Fi survey: each channel's busy share over its visits, its airtime by family, and which channel is least busy or why none can be named yet. | group of [`Survey`](monas/api/net.md#survey) |
| `GET /v1/net/wifi/frames` | The Wi-Fi frames heard on the radio's centre, newest first, worded as the Frames list words them. `?since=N` sends only frames after `N`. | group of [`Frames`](monas/api/net.md#frames) |
| `GET /v1/net/wifi/airtime` | The locked channel's airtime: its share, who spent it, and the rhythm of the gaps. | group of [`Airtime`](monas/api/net.md#airtime) |
| `GET /v1/net/wifi/paths` | The path from one router to the antenna, read from its 802.11b beacons: how much it is changing now, how far it is from the picture kept, and each second of the last five minutes. `?since=N` sends only the seconds after second `N`. | group of [`Paths`](monas/api/net.md#paths) |

### [Commands and events](monas/api/commands.md)

| Route | What it serves | Returns |
|---|---|---|
| `POST /v1/command` | One command, answered: 200 when applied, 422 with the reason when not. | [a reply](monas/api/commands.md#commands) |
| `GET /v1/events` | The events, as they happen, one JSON message each. | [a WebSocket of events](monas/api/commands.md#events) |

## Types

What the routes return, each type on the page of the routes that serve it.

**[The radio, the spectrum and the recordings](monas/api/radio.md)**: [`Health`](monas/api/radio.md#health), [`server::Radio`](monas/api/radio.md#serverradio), [`spectrum::Frame`](monas/api/radio.md#spectrumframe), [`Listing`](monas/api/radio.md#listing), [`LostSamples`](monas/api/radio.md#lostsamples), [`Feeds`](monas/api/radio.md#feeds), [`Process`](monas/api/radio.md#process), [`Entry`](monas/api/radio.md#entry), [`server::Feed`](monas/api/radio.md#serverfeed)

**[The snapshot](monas/api/snapshot.md)**: [`Snapshot`](monas/api/snapshot.md#snapshot), [`view::Radio`](monas/api/snapshot.md#viewradio), [`Signal`](monas/api/snapshot.md#signal), [`Iq`](monas/api/snapshot.md#iq), [`Vitals`](monas/api/snapshot.md#vitals), [`Recording`](monas/api/snapshot.md#recording), [`Pager`](monas/api/snapshot.md#pager), [`Adsb`](monas/api/snapshot.md#adsb), [`Castaway`](monas/api/snapshot.md#castaway), [`Ft8`](monas/api/snapshot.md#ft8), [`Demod`](monas/api/snapshot.md#demod), [`Net`](monas/api/snapshot.md#net), [`Stage`](monas/api/snapshot.md#stage), [`Boost`](monas/api/snapshot.md#boost), [`Reference`](monas/api/snapshot.md#reference), [`Irr`](monas/api/snapshot.md#irr), [`Lost`](monas/api/snapshot.md#lost), [`RadioDrops`](monas/api/snapshot.md#radiodrops), [`Throughput`](monas/api/snapshot.md#throughput), [`Dropped`](monas/api/snapshot.md#dropped), [`pager::Feed`](monas/api/snapshot.md#pagerfeed), [`Funnel`](monas/api/snapshot.md#funnel), [`ClockVerdict`](monas/api/snapshot.md#clockverdict), [`Cycle`](monas/api/snapshot.md#cycle), [`Fm`](monas/api/snapshot.md#fm), [`Am`](monas/api/snapshot.md#am), [`Pilot`](monas/api/snapshot.md#pilot), [`Ctcss`](monas/api/snapshot.md#ctcss), [`Rds`](monas/api/snapshot.md#rds), [`NetFeed`](monas/api/snapshot.md#netfeed)

**[The decoders and the slow measurements](monas/api/decoders.md)**: [`Pages`](monas/api/decoders.md#pages), [`Aircraft`](monas/api/decoders.md#aircraft), [`Night`](monas/api/decoders.md#night), [`Satellite`](monas/api/decoders.md#satellite), [`Decodes`](monas/api/decoders.md#decodes), [`Doppler`](monas/api/decoders.md#doppler), [`Floor`](monas/api/decoders.md#floor), [`PageView`](monas/api/decoders.md#pageview), [`Plane`](monas/api/decoders.md#plane), [`Time`](monas/api/decoders.md#time), [`Spot`](monas/api/decoders.md#spot), [`Under`](monas/api/decoders.md#under), [`Crystal`](monas/api/decoders.md#crystal), [`Window`](monas/api/decoders.md#window), [`Way`](monas/api/decoders.md#way), [`Up`](monas/api/decoders.md#up), [`Rising`](monas/api/decoders.md#rising), [`Now`](monas/api/decoders.md#now), [`Passing`](monas/api/decoders.md#passing), [`Foretold`](monas/api/decoders.md#foretold), [`Lateness`](monas/api/decoders.md#lateness), [`HeardBeam`](monas/api/decoders.md#heardbeam), [`Beam`](monas/api/decoders.md#beam), [`UnderIt`](monas/api/decoders.md#underit), [`Earlier`](monas/api/decoders.md#earlier), [`Next`](monas/api/decoders.md#next), [`Decode`](monas/api/decoders.md#decode), [`CarrierView`](monas/api/decoders.md#carrierview), [`DiffView`](monas/api/decoders.md#diffview), [`Span`](monas/api/decoders.md#span), [`CellView`](monas/api/decoders.md#cellview), [`floor::LineView`](monas/api/decoders.md#floorlineview), [`GridView`](monas/api/decoders.md#gridview), [`ZoomView`](monas/api/decoders.md#zoomview), [`Link`](monas/api/decoders.md#link), [`Callsign`](monas/api/decoders.md#callsign), [`Height`](monas/api/decoders.md#height), [`Climb`](monas/api/decoders.md#climb), [`GroundSpeed`](monas/api/decoders.md#groundspeed), [`Course`](monas/api/decoders.md#course), [`Airspeed`](monas/api/decoders.md#airspeed), [`Position`](monas/api/decoders.md#position), [`Look`](monas/api/decoders.md#look), [`Pass`](monas/api/decoders.md#pass), [`PathPoint`](monas/api/decoders.md#pathpoint), [`Level`](monas/api/decoders.md#level), [`CrystalHour`](monas/api/decoders.md#crystalhour), [`CallSaid`](monas/api/decoders.md#callsaid), [`Found`](monas/api/decoders.md#found), [`Gap`](monas/api/decoders.md#gap), [`Foreseen`](monas/api/decoders.md#foreseen), [`RowView`](monas/api/decoders.md#rowview), [`doppler::LineView`](monas/api/decoders.md#dopplerlineview)

**[Listening](monas/api/listen.md)**: [`Listen`](monas/api/listen.md#listen), [`Watch`](monas/api/listen.md#watch), [`Tuned`](monas/api/listen.md#tuned), [`ChannelLevel`](monas/api/listen.md#channellevel), [`SquelchView`](monas/api/listen.md#squelchview), [`CarrierLock`](monas/api/listen.md#carrierlock), [`OutputView`](monas/api/listen.md#outputview), [`SinkView`](monas/api/listen.md#sinkview), [`RdsView`](monas/api/listen.md#rdsview), [`NameView`](monas/api/listen.md#nameview), [`SoundSpectrum`](monas/api/listen.md#soundspectrum), [`FollowMode`](monas/api/listen.md#followmode), [`ChannelReading`](monas/api/listen.md#channelreading), [`CallReading`](monas/api/listen.md#callreading), [`BandSpectrum`](monas/api/listen.md#bandspectrum), [`Demodulation`](monas/api/listen.md#demodulation), [`SquelchSetting`](monas/api/listen.md#squelchsetting), [`ClockView`](monas/api/listen.md#clockview), [`Code`](monas/api/listen.md#code), [`OverSpan`](monas/api/listen.md#overspan)

**[Listening to shortwave and the ham bands](monas/api/listen-hf.md)**: [`Shortwave`](monas/api/listen-hf.md#shortwave), [`Ham`](monas/api/listen-hf.md#ham), [`Place`](monas/api/listen-hf.md#place), [`BandTile`](monas/api/listen-hf.md#bandtile), [`StationRow`](monas/api/listen-hf.md#stationrow), [`NowCard`](monas/api/listen-hf.md#nowcard), [`ClockReading`](monas/api/listen-hf.md#clockreading), [`HamPlace`](monas/api/listen-hf.md#hamplace), [`HamTile`](monas/api/listen-hf.md#hamtile), [`SegmentReading`](monas/api/listen-hf.md#segmentreading), [`HamNow`](monas/api/listen-hf.md#hamnow), [`SignalRow`](monas/api/listen-hf.md#signalrow), [`BeaconBoard`](monas/api/listen-hf.md#beaconboard), [`HamClock`](monas/api/listen-hf.md#hamclock), [`Allotted`](monas/api/listen-hf.md#allotted), [`VisitReading`](monas/api/listen-hf.md#visitreading), [`Scheduled`](monas/api/listen-hf.md#scheduled), [`HamVisit`](monas/api/listen-hf.md#hamvisit), [`ScanMark`](monas/api/listen-hf.md#scanmark), [`MarkReading`](monas/api/listen-hf.md#markreading), [`HzSpan`](monas/api/listen-hf.md#hzspan), [`OverReading`](monas/api/listen-hf.md#overreading), [`HamPlaying`](monas/api/listen-hf.md#hamplaying), [`BeaconRow`](monas/api/listen-hf.md#beaconrow), [`SiteReading`](monas/api/listen-hf.md#sitereading), [`PathReading`](monas/api/listen-hf.md#pathreading)

**[Listening to the airband and the weather radio](monas/api/listen-vhf.md)**: [`Airband`](monas/api/listen-vhf.md#airband), [`Noaa`](monas/api/listen-vhf.md#noaa), [`AirportName`](monas/api/listen-vhf.md#airportname), [`NearAirport`](monas/api/listen-vhf.md#nearairport), [`DeskLine`](monas/api/listen-vhf.md#deskline), [`AirWindow`](monas/api/listen-vhf.md#airwindow), [`AirSpectrum`](monas/api/listen-vhf.md#airspectrum), [`AirOver`](monas/api/listen-vhf.md#airover), [`AirPlayback`](monas/api/listen-vhf.md#airplayback), [`AirListening`](monas/api/listen-vhf.md#airlistening), [`AirSource`](monas/api/listen-vhf.md#airsource), [`NoaaChannel`](monas/api/listen-vhf.md#noaachannel), [`Listed`](monas/api/listen-vhf.md#listed), [`Alert`](monas/api/listen-vhf.md#alert), [`ChannelName`](monas/api/listen-vhf.md#channelname), [`Likely`](monas/api/listen-vhf.md#likely), [`AlertHeader`](monas/api/listen-vhf.md#alertheader), [`AlertCopy`](monas/api/listen-vhf.md#alertcopy), [`AlertPlace`](monas/api/listen-vhf.md#alertplace)

**[Bluetooth and Wi-Fi](monas/api/net.md)**: [`Band`](monas/api/net.md#band), [`Census`](monas/api/net.md#census), [`Packets`](monas/api/net.md#packets), [`Hits`](monas/api/net.md#hits), [`Fer`](monas/api/net.md#fer), [`Survey`](monas/api/net.md#survey), [`Frames`](monas/api/net.md#frames), [`Airtime`](monas/api/net.md#airtime), [`Paths`](monas/api/net.md#paths), [`Cell`](monas/api/net.md#cell), [`Device`](monas/api/net.md#device), [`Packet`](monas/api/net.md#packet), [`Hit`](monas/api/net.md#hit), [`Bin`](monas/api/net.md#bin), [`Channel`](monas/api/net.md#channel), [`Verdict`](monas/api/net.md#verdict), [`wifi::Frame`](monas/api/net.md#wififrame), [`Share`](monas/api/net.md#share), [`Spent`](monas/api/net.md#spent), [`RhythmView`](monas/api/net.md#rhythmview), [`Router`](monas/api/net.md#router), [`Changing`](monas/api/net.md#changing), [`FromPicture`](monas/api/net.md#frompicture), [`Tone`](monas/api/net.md#tone), [`PathSecond`](monas/api/net.md#pathsecond), [`Sigma`](monas/api/net.md#sigma), [`Advertising`](monas/api/net.md#advertising), [`Advertised`](monas/api/net.md#advertised), [`Busy`](monas/api/net.md#busy), [`FamilyShare`](monas/api/net.md#familyshare), [`Said`](monas/api/net.md#said), [`AirReading`](monas/api/net.md#airreading)

**[Commands and events](monas/api/commands.md)**: [`CarrierSetting`](monas/api/commands.md#carriersetting), [`FloorSetting`](monas/api/commands.md#floorsetting), [`ListenSetting`](monas/api/commands.md#listensetting), [`SinkSetting`](monas/api/commands.md#sinksetting), [`LogLevel`](monas/api/commands.md#loglevel), [`ZoomSpan`](monas/api/commands.md#zoomspan)

---

← [monasd](monas/monasd.md)
