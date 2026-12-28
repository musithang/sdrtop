<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../pics/monas/monas-mark-on-dark-512.png">
    <img src="../pics/monas/monas-mark-on-light-512.png" alt="monas logo" width="75">
  </picture>
</p>

<h1 align="center">monasd</h1>

← [Monas](../../monas/README.md)

---

monasd is [Monas](../../monas/README.md) with no screen. Same radios as sdrtop,
same config file, but instead of panels it gives you a small HTTP API and a
WebSocket, and it runs until something tells it to stop. I wrote it because I
kept wanting the radio in the attic and the terminal on my laptop, and an SSH
session with tmux in it is a fine thing right up until the Wi-Fi blinks.

The three names, once, so the rest of this page makes sense: **Monas** is the
engine (the radio, the receivers, the measurements), **sdrtop** is the terminal
you already know, and **monasd** is Monas with no screen. sdrtop and monasd
are two programs built on the same engine. Neither knows the other exists.

**What it does, honestly.** monasd opens the radio, computes the mode you
ask for (the same receivers sdrtop would run for that view), takes commands,
tells you how it is doing and streams events. It records SigMF and writes the
CSV exports, can log the 2.4 GHz band unattended for as long as you like,
and when the radio goes away it brings it back and says how long
it was gone. Of the measurements it serves nearly everything the screen has: the radio with its gain chain
and frequency reference, the signal's figures, the I/Q front end, the
pipeline's vital signs, the recorder, the spectrum itself, the demodulator,
the pagers and FT8 decodes with their physics, and on 2.4 GHz the band's
occupancy, the census of transmitters, the packet lists and the frame error
curve, and Wi-Fi's survey, frames and airtime, each with the same right to
say "I don't know" that the screen has. Still only on the screen: the band
sweep, the timing bench's finer figures (jitter, the callback deviations) and
the RF bench's staging verdicts. And the colours, which I'm keeping.

## Starting it

```sh
monasd
```

That opens the one radio it finds, computes the plain spectrum, and serves on
`127.0.0.1:7373`. The log goes to stderr, a line per line, so a terminal, a
pipe or the journal can take it. `Ctrl-C` or `SIGTERM` stops the stream and
writes the radio's settings back to the config, the same way `q` does in
sdrtop. On a terminal it opens with the Monas mark, the same one `--help`
starts with; a pipe or the journal is spared and gets only the log.

The flags are the ones that make sense without a screen:

```sh
monasd --device rtlsdr                 # pick the backend, as sdrtop's --device
monasd --frequency 433920000           # Hz, overrides the config
monasd --gain "LNA=24,VGA=30"          # or --lna / --vga, as in sdrtop
monasd --mode net_survey               # what to compute (below)
monasd --listen 0.0.0.0:7373           # where to serve (needs a token, below)
monasd --config /etc/sdrtop/config.toml
```

With more than one radio plugged in, monasd will not guess which one you
meant: there is nobody at a terminal to ask, so it refuses and lists them, and
`--device` says which. `monasd --help` has every flag, the modes, the API
and a few examples, and `man monasd` the same words in a man page. `-h` is the
short version, for when you only forgot one flag's name.

### The modes

`--mode` takes the name of the sdrtop view whose work you want done, so a
script and the person at the terminal mean the same thing by `net_survey`:

`spectrum` (the default), `net`, `net_survey`, `net_ble`, `net_census`,
`net_connection`, `net_coded`, `net_bt`, `net_piconet`, `net_bench`,
`wifi_survey`, `wifi_frames`, `wifi_airtime`, `wifi_paths`, `radio_pocsag`, `radio_ft8`,
`lab_ft8_signal`, `lab_ft8_band`, `lab_ft8_receiver`, `lab_signal`.

A name it doesn't know is refused with that list. `lab_signal` is the one
Lab bench with a name, because it runs the demodulator; the other benches
and the compact views ask for nothing beyond the spectrum, and `spectrum`
computes that. Your own layouts from
`~/.config/sdrtop/presets/` don't count: monasd doesn't read sdrtop's presets,
on purpose.

## The token

On loopback, anyone on the machine may talk to it, the same people who could
already run sdrtop there. Anywhere else, every request needs a token, because
a command retunes a radio somebody may be relying on, and that is not an
anonymous thing to do. monasd won't even start on `0.0.0.0` without one:

```toml
[monasd]
listen = "0.0.0.0:7373"
token  = "a long random string, not this one"
mode   = "net_survey"
```

and then every request carries it:

```sh
curl -H "Authorization: Bearer $TOKEN" http://attic:7373/v1/health
```

There is no TLS. On a network you don't trust, put it behind something that
does TLS, or behind SSH (`ssh -L 7373:127.0.0.1:7373 attic` and talk to
loopback), which is what I do.

## The API

Everything lives under `/v1`, so a later change of shape is a new prefix
rather than a surprise for every script written against this one. Every
field of every answer, every command and every event is in
**[the API reference](../api.md)**, which a test writes from the code, so it
can't fall behind it. The routes, in short:

| Route | What it gives |
|---|---|
| `GET /v1/health` | The radio, whether it streams, whether its data is stale, the tuning, the mode, samples lost (the driver's and sdrtop's own, apart), each feed's refusals, the process's CPU and memory |
| `GET /v1/radios` | Every radio found at start, which one is open, and whether its support was tested on a real one or written from the library's headers |
| `GET /v1/config` | The engine's blocks of the config, as they would be saved now |
| `GET /v1/snapshot` | What the engine reads, group by group: the radio and its gain chain, the signal's figures, the I/Q front end, the pipeline's vitals, the recorder, the demodulator, the pager's and FT8's counts, and the 2.4 GHz receivers and their feed. Each figure a `value` or the reason it is `absent`, each group with its testimony: when it was read, whether it is stale |
| `GET /v1/spectrum` | The latest spectrum frame: every bin in dBFS, the axis they lie on and the resolution bandwidth they were measured in. Its own route, so a script that wants five numbers isn't handed eight thousand |
| `GET /v1/pager` | The pages, as the pager view shows them: with the text, or with the pager masked, only each page's kind and length; only its own address's when it answers to one. Each with the transmission's physics (rate, clock error, shift, SNR, level, repairs). `?since=N` sends only the ones after page `N` |
| `GET /v1/ft8` | The FT8 decodes held, each with what it measured beside what it said: the same fields as the CSV export, `null` wherever the file is blank. `?since=N` the same way |
| `GET /v1/net/band` | The 2.4 GHz band, one megahertz to a cell, measured on the survey: each cell's duty cycle with its uncertainty, how much of its time was watched, its levels. A cell nobody looked at says so instead of reading zero, a duty cycle too uncertain to state has no value but keeps its uncertainty, and a floor that failed its own checks takes the whole band with it. The occupancy export's figures, as JSON |
| `GET /v1/net/census` | Every transmitter heard, in the order the census panel shows them, with what it said about itself and what was measured of it (SNR, crystal offset, modulation index, advertising timing), each with its uncertainty. Addresses are shown the way the panel's address mode shows them. The census export's figures, as JSON |
| `GET /v1/net/ble` | The BLE packet list as it is showing, newest first: what each packet said (type, address as the address mode shows it, what it advertised) and what was measured of it (SNR, offset, modulation index, Δf1 and Δf2, drift), each with its uncertainty, and nothing read from a packet whose CRC failed. The note says when the list was held, filtered or narrowed. `?since=N` sends only packets after number `N` |
| `GET /v1/net/coded` | The LE Coded list, the same way, its readings the Coded tests' own |
| `GET /v1/net/bt` | The classic Bluetooth hits kept, oldest first: channel, LAP and UAP, the slot residual against the piconet's fitted grid, its clock, and the header where it could be read |
| `GET /v1/net/fer` | The frame error rate against SNR, for all traffic and for each device, the counts always and a rate only where there are enough packets to give one |
| `GET /v1/net/wifi/survey` | Channels 1 to 13 as the survey visits them: each one's busy share with its uncertainty, its airtime by family, and which channel is quietest, or why that can't be said yet |
| `GET /v1/net/wifi/frames` | The Wi-Fi frames heard on the channel the radio sits on, newest first, worded as the Frames list words them (format, rate, length), with their airtime, gap, offset and SNR. Another channel's frame is only how far off it was, because nothing it said was read. `?since=N` the same way |
| `GET /v1/net/wifi/airtime` | The locked channel's airtime: its share of the time, who spent it at which rate, and the rhythm of the gaps between frames |
| `GET /v1/net/wifi/paths` | The path from one router to the antenna, read from its 802.11b beacons in the `wifi_paths` mode: how much it is changing now, how far it is from a picture kept earlier, and each second of the last five minutes with the difference at each of 42 tones. It follows the router it hears most; `path_router` picks another and `path_picture` keeps a new picture. `?since=N` sends only the seconds after second `N` |
| `POST /v1/recording` | Start a SigMF recording, answered like a command; `{"seconds": 30, "gigabytes": 2}` in place of the config's limits if you like |
| `POST /v1/recording/stop` | Stop it, keeping every block already captured |
| `GET /v1/recordings` | The recordings in the recordings folder, and which one is being written |
| `GET /v1/recordings/{name}` | One recording's `.sigmf-meta`: what it holds, where samples are missing and why, how it ended |
| `POST /v1/export` | Write the CSV export of what the current mode computes into the same folder: the six 2.4 GHz files in a NET mode, the path's seconds in `wifi_paths`, the FT8 decodes in `radio_ft8`. Answered with each file's name and its rows |

How much of what is heard gets shown is yours to say, the same switches the
terminal has: addresses in full, by registrant or masked, and pager text or
only its kind and length. Out of the box both show everything, as sdrtop
does; on a box other people can reach, say otherwise in the config, so it
holds from the first request and survives a restart:

```toml
[monasd]
addresses = "masked"     # full, oui or masked
pager_masked = true
pager_mine = 1234567     # only this pager address, if you like
```

or at run time, with the `addresses` and `pager` commands below.
| `GET /v1/provenance` | Which radio, tuned where, in which mode, against what frequency reference, for how long: the same fields an export's header carries |
| `POST /v1/command` | One command, answered |
| `GET /v1/events` | A WebSocket, one JSON message per event |

**Commands** are JSON with a `command` field:

```sh
curl -X POST -H 'Content-Type: application/json' \
     -d '{"command":"tune","hz":433920000}' http://127.0.0.1:7373/v1/command
```

The answer is `200` with `{"reply":"applied","detail":"..."}` when it was done,
or `422` with `{"reply":"refused","reason":"..."}` when it wasn't, and then
nothing was changed. The commands are `tune` (`hz`), `sample_rate` (`hz`),
`gain` (`stage`, `db`), `gains` (`values`, front to back), `agc` (`on`),
`boost` (`on`), `reset`, `set_mode` (`section`, `view`), `stream` (`on`),
`dc_block` (`on`), `device_option` (`id`, `choice`), `addresses` (`show`:
`full`, `oui` or `masked`) and `pager` (`masked`, and `mine`, one address or
`null` for all). A frequency the radio
doesn't tune, a rate outside its range or a stage it doesn't have is refused
with the reason. A gain between two of a stage's steps lands on the nearest
one, and the reply's `detail` says so, because a number that changed on its
way to the radio should never change silently.

**Events** arrive as `{"event": {...}, "lost_before": 0}`. The inner `event`
says what happened: `applied` (a command and its reply, whichever client sent
it), `log` (a log line), `gap` (samples went missing, with how many were the driver's and how
many the engine's own, `monas`) and `stale` (the radio stopped delivering, or started again). A
client that falls behind loses events rather than slowing the radio down, and
`lost_before` says how many it missed just before this one.

```sh
websocat ws://127.0.0.1:7373/v1/events
```

## Recording

The same SigMF recorder sdrtop has, started and stopped over the API:

```sh
curl -X POST -H 'Content-Type: application/json' \
     -d '{"seconds": 30}' http://127.0.0.1:7373/v1/recording
curl -s http://127.0.0.1:7373/v1/recordings
curl -s http://127.0.0.1:7373/v1/recordings/iq-20261121-153000
```

It writes a `.sigmf-data` and a `.sigmf-meta` into the recordings folder,
`recordings_dir` in the `[monasd]` block, or without it the folder sdrtop
records to (`~/.local/share/sdrtop`, [the recording page](../recording.md) has
the rest). The limits are the `[record]` block's, unless a request names its
own. The metadata says `monasd` as its recorder, every loss and why it
ended, and it is rewritten every second, so a box that loses power still
leaves a pair that opens.

Two things it won't do, on purpose. It won't take a file name or a path
from the network: a recording is named by the time it started, and the
metadata route only reads a name the folder's own listing holds, so
`../../etc` finds nothing. And it won't send the samples: IQ over the
network is what rtl_tcp is for, and fetching a recording is what scp is for.

## Exports

The same CSV files sdrtop writes with `o`, written over the API into the
folder the recordings go to:

```sh
curl -X POST http://127.0.0.1:7373/v1/export
```

In a 2.4 GHz mode that's the band, the census, the BLE and LE Coded packets,
the classic hits and the frame error curve; in `radio_ft8`, the decodes. In
any other mode there's nothing to export, and the answer says so. Every file
opens with [the same header](../net-export.md#what-every-file-says-about-itself),
whose first line says `monasd` wrote it. The figures in them are the same
records the `/v1/net/...` and `/v1/ft8` routes serve as JSON, so a script that
wants them now can just ask; the files are for keeping.

## Logging the band

Left alone for a week, monasd can keep a diary of the 2.4 GHz band. One line
in the `[monasd]` block:

```toml
[monasd]
job = "occupancy"
```

and it surveys the band (a job with no `mode` brings `net_survey` with it; a
different mode is refused at start, since it couldn't measure anything) and
writes one JSON line per megahertz per minute into the folder the recordings
go to, `occupancy-2026-11-25.jsonl`, a new file every UTC day. About 25
megabytes a day (I measured an hour: 1.05 MB), so the disk will outlive my patience for reading it.

Three kinds of line:

```json
{"provenance": {"writer": "monasd 0.8.2", "exported": "...", "device": "...", ...}}
{"cell": {"from_unix_ms": 1795608000000, "to_unix_ms": 1795608060000, "mhz": 2412.5,
          "observed": true, "duty_pct": 31.42, "duty_sigma_pct": 0.21,
          "coverage_pct": 16.7, "mean_dbfs": -61.3, "peak_dbfs": -28.0, "windows": 1563000}}
{"gap": {"from_unix_ms": 1795608012000, "to_unix_ms": 1795608020000,
         "why": "the radio stopped delivering"}}
```

The `provenance` line is [the export header](../net-export.md#what-every-file-says-about-itself)
as JSON, first in every file and again each time monasd starts. A `cell` is
one megahertz over one minute, the band CSV's columns as fields, made of
every dwell the survey spent there in that minute. `coverage_pct` is how much
of the minute anybody was looking: the survey visits each part of the band in
turn, so about a sixth is normal, and the duty cycle isn't scaled by it (a
channel busy all the time is busy all the time, however rarely I check).

Two rules make the file worth keeping. A megahertz nobody looked at in a
minute is `null` in every figure, never `0`, because zero is a quiet channel
and null is me not looking. And every stretch when monasd was blind, or half
blind, is a `gap` with its reason: the stream losing samples, the 2.4 GHz
feed dropping blocks, the radio stopping or gone, the survey not running,
dwells measured against a noise floor that failed its own checks. A duty
cycle the screen would dash is `null` here too, with its spread kept. If the
disk fills, the log stops, says so once in monasd's log, and the rest of
monasd carries on.

## When the radio goes away

Cables get knocked, hubs lose power, a driver gives up. When the stream stops
by itself, monasd lets the radio go and looks for the same one again, the same
kind with the same serial: after 1, 2, 4, 8 and 16 seconds, then every half
minute, for as long as it takes. When it's back, it's told what it was set to
(rate, frequency, gains, boost, its own options), streams again, and the log
says how long it was gone and why.

The time it was gone is also one `outage` event, with when it started, when
it ended and the reason, so a script logging the band reads an hour without
the radio as exactly that, not as a quiet hour. A recording that was running
when the radio went ends there, and its metadata says so; it is not started
again by itself.

## Running it as a service

monasd is happy under systemd, and there's a unit for it,
[`packaging/monasd.service`](../../packaging/monasd.service), also in every
release tarball. It's an example to adapt rather than something the installer
puts in place, and the comment at its top says how: a `monasd` user in the
group your radio's udev rules use, the unit copied to `/etc/systemd/system/`,
`systemctl enable --now monasd`. Everything monasd keeps goes under
`/var/lib/monasd`: the config, the recordings and the exports. The rest of the
system is read-only to it, except the radio.

Two things to know. It writes the radio's settings back to that config when
it stops, so the config has to stay writable, which is why it lives in the
state directory and not in `/etc`. And `SIGTERM`, which is how systemd stops
things, is handled: a recording is closed, the stream is stopped and the
settings are saved before it exits. A radio that goes away is monasd's own
business ([above](#when-the-radio-goes-away)); systemd's restart is only for
monasd itself going away. The log lands in the journal (`journalctl -u
monasd`).

The config is the same file sdrtop uses, and the two share it politely:
monasd writes only the radio's blocks, never your layouts or your theme, and
nobody writes `[monasd]` but you. Who writes what is in
[Configuration](../config.md#who-writes-what).

---

← [Monas](../../monas/README.md)
