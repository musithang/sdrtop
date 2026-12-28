# The radio, the spectrum and the recordings

<!-- Generated from the source by crates/monasd/src/api_doc.rs. Do not edit:
     MONAS_WRITE_API=1 cargo test -p monasd api_reference writes it anew. -->

← [The monasd API](../../api.md)

---

Whether the radio delivers, which one it is, the spectrum, and the files. The routes, and what *absent*, *group* and `?since` mean, are on [the first page](../../api.md).

## Health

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

## server::Radio

One radio found, as the API lists it.

| Field | Type | |
|---|---|---|
| `label` | string |  |
| `backend` | string | The backend, spelled as `--device` takes it. |
| `serial` | string or null |  |
| `verified` | boolean | Written with this radio on the bench, rather than reasoned from a library's headers (POLICY rule 1). |
| `open` | boolean | The one this engine runs. |

## spectrum::Frame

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

## Listing

The recordings in the folder, for their route.

| Field | Type | |
|---|---|---|
| `recordings` | list of [`Entry`](#entry) | Oldest first, by name, which is by time. |

## LostSamples

Samples lost this session: by the driver before the engine saw them, or by the engine's own intake.

| Field | Type | |
|---|---|---|
| `all` | integer |  |
| `driver` | integer |  |
| `monas` | integer |  |

## Feeds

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

## Process

What the process costs the machine.

| Field | Type | |
|---|---|---|
| `cpu_pct` | number |  |
| `rss_mb` | integer |  |

## Entry

One recording in the folder.

| Field | Type | |
|---|---|---|
| `name` | string | Its name, without the `.sigmf-meta` or `.sigmf-data`. |
| `data_bytes` | integer or null | The data file's size, where it is there. |
| `running` | boolean | Whether it is the one being written now. |

## server::Feed

One feed's refusals, lately and over the session.

| Field | Type | |
|---|---|---|
| `refused` | integer |  |
| `refused_session` | integer |  |

---

← [The monasd API](../../api.md)
