# The method

How the page and the command-line tools get from a recording to a time, and
what that time is worth. If you only want to run it, the [README](README.md)
is enough. Most of what follows are my notes from building it, numbers
included, because the numbers are where it went wrong in interesting ways.

## The page

The page decodes the sound at 8 kHz and then follows every harmonic of 50 Hz
(or 60 Hz), from the first to the eighth, on every channel. Each one gets
mixed down to zero, averaged to 320 samples a second, filtered with a
255-tap Blackman-windowed sinc and thinned to 32 a second. Every harmonic
goes through exactly the same chain, so their windows start and end at the
same moments, which is what lets the page average them later. Each window
is four seconds of Hann, two seconds after the last one, transformed with
four times zero padding. A line only counts if it sits within ±0.25 Hz of
the grid at that harmonic; the rest of the ±3.25 Hz span is there to
measure the noise. It refuses the same things `enf_trace` refuses: nothing
over the false-alarm threshold, two lines blended into one, something that
might just be the sidelobe of a louder line outside the band, or a refined
peak that wandered out of it. The strips you pick are averaged window by
window, each reading weighted by one over its sigma squared.

One thing the command line doesn't do yet. Plenty of files start with a
fraction of a second of digital silence while the encoder wakes up, and a
window that reaches into it (the filter looks about 0.4 s further back than
the window itself) hears the hum switch on out of nowhere. On my phone
video that one window was 85 mHz off. The page throws such windows away and
says why. `enf_trace` gets away with it only because its decimation happens
to start the first window a little later.

`server.py` serves the folder, and when the page asks for
`/grid?day=YYYY-MM-DD` (with an optional `&region=`) it fetches that UTC day
from Energy-Charts, one reading a second. The day and the region are all it
tells them. A day that is already over it keeps for as long as it runs, and
if Energy-Charts is down or has nothing for that day, the page hears so in
plain words. A recording that runs across midnight UTC needs two days and
the page only fetches one, so for those, drop a longer log on it yourself.

The search is `match.py` ported to JavaScript, number for number, and
`test/engine.mjs` checks that the two pick the same candidates with the same
correlations and gains. Only the ± comes out a little different, because
each rolls its bootstrap dice with its own random generator.

With a short trace it matters exactly where the windows fall. I shifted
every window of a two-minute phone video by 0.3 s at a time, and the
correlation at the right start went anywhere from 0.72 to 0.84 while the
start itself barely moved, half a second at most. So which of several
almost equally good candidates comes first can flip for no reason you could
point at, and that is what the 170-second rule is there for.

## Make the test material

Generate three five-minute mono PCM WAVs for offline Monas development. The files share a seeded noise sequence. `drifting.wav` adds a tone near 100 Hz whose frequency is twice the measured grid frequency. `steady.wav` adds a fixed 100 Hz tone. `noise.wav` contains the background alone.

Run from the repository root with Python 3.10 or newer.

```sh
work=$(mktemp -d)
curl -fsSL 'https://api.energy-charts.info/v2/frequency?region=DE-Freiburg&start=2026-11-09T19%3A00Z&end=2026-11-09T20%3A00Z' \
  -o "$work/freiburg.json"
python3 -I research/enf/fixtures.py "$work/freiburg.json" "$work/fixtures"
```

`reference.csv` contains the normalized grid readings. Its columns are `unix_s` for UTC Unix seconds and `frequency_hz` for grid frequency in Hz. Missing measurements appear as gaps in the timestamps. For this fixture the readings are one second apart, with both ends of the requested hour included. The generator linearly interpolates between successive measurements to create the tone and refuses a clip interval that crosses a gap. The source is Fraunhofer ISE in Freiburg, via Energy-Charts.info, under CC BY 4.0. The conversion retains reported timestamps and values, and changes their representation to CSV. [Source and attribution terms](https://api.energy-charts.info/) · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)

Use `--offset-s` to choose another start within the covered interval. The generated WAVs carry no date metadata. For a blind test, give the matcher only the WAV and reference CSV, then score it against `ground-truth.json`.

For a real recording, the [ENF-WHU dataset](https://github.com/ghua-ac/ENF-WHU-Dataset#about) provides [microphone sample 001](https://raw.githubusercontent.com/ghua-ac/ENF-WHU-Dataset/master/ENF-WHU-Dataset/H1/001.wav) and its [separate mains recording](https://raw.githubusercontent.com/ghua-ac/ENF-WHU-Dataset/master/ENF-WHU-Dataset/H1_ref/001_ref.wav). Use them as a pair. They are from Wuhan, with relative timing as described by the dataset authors.

## Extract the frequency trace

```sh
cargo run -p monas --locked --example enf_trace -- "$work/fixtures/drifting.wav" 1 2 \
  > "$work/drifting-trace.csv"
```

The example reads little-endian RIFF WAV with signed 16-bit PCM (format tag 1). Select a channel by its one-based index and a mains harmonic from `1` to `8`. Add `--nominal-hz 60` for a 60 Hz grid. Around that line it uses four-second Hann windows with a nominal two-second hop. The refined frequency has to fall within ±0.25 Hz of nominal in grid terms, which is ±1 Hz at the fourth harmonic. Another 1.25 Hz on each side sets the noise floor. A peak weak enough to be a Hann sidelobe of a stronger line in that margin is refused. A real input's mirrored image can fold back onto the line when the decimation lands on an exact multiple of it. A 60 Hz grid's first and fifth harmonics do this at every common rate. The example then widens the noise margin in 0.25 Hz steps, up to 0.75 Hz, and refuses only if every width folds.

A microphone often carries the grid most clearly at a higher harmonic. Compare the coverage of several harmonics before choosing one. In ENF-WHU `001.wav` the fundamental shows only a 48.71 Hz motor line, with its own harmonics at 97.4 and 146.1 Hz, while the fourth harmonic gives 137 readings in 238 windows.

Give several channels or harmonics as comma-separated lists, such as `1,2 2,4`, to read them together. All of them then share the widest span any of them needs, so their windows share one decimation, one filter and one time. The output gains a `sources` column with the number of channel and harmonic pairs that gave a line in each window. Their grid-Hz readings are averaged with weights of one over each sigma squared. A harmonic's error in grid Hz shrinks by its order, so equal weights would let a weaker harmonic spoil a stronger one. The combined sigma treats the sources as independent. Channels of one microphone are not, so it is a lower bound. A window where only one source gave a line carries that source's precision alone. Filter on `sources` to keep only the windows several sources read. With a single channel and harmonic the output keeps its four columns and stays byte-identical to reading that source alone.

In a phone video recorded in a room with a flickering LED, the two channels at 100 Hz alone put the leading candidate 0.003 ahead of the runner-up in a whole-day search. With both channels at 100 and 200 Hz the lead grew to 0.044. Both led at a start consistent with the file's metadata. At 120 seconds of usable trace the result remained `insufficient_duration`.

In the output, `elapsed_s` is the measurement window's center on the file's sample clock, with the filter timing accounted for. `frequency_hz` and `tone_sigma_hz` are scaled to the selected grid's fundamental. The sigma describes the estimator's tone-in-noise model. Sample clock error and uncertainty in a later timestamp match require separate measurements. When the estimator refuses a line, the frequency and sigma fields are empty and `reason` gives the cause. Individual detections are candidate lines, including occasional peaks caused by noise.

## Search a reference interval

```sh
python3 -I research/enf/match.py "$work/drifting-trace.csv" "$work/fixtures/reference.csv" \
  --start 2026-11-09T19:00:00Z --end 2026-11-09T20:00:00Z
```

The optional bounds select inclusive start times to search. Use Unix seconds or ISO timestamps with an explicit time zone. For a reference with a known relative clock, supply `elapsed_s,frequency_hz` at one-second intervals and use relative seconds for the bounds. The result then reports offsets on that reference clock. Use a reference from the same synchronous grid as the recording. The matcher uses the median frequency of each input to distinguish nominal 50 Hz and 60 Hz and returns `nominal_grid_mismatch` when they differ.

The extractors use four-second Hann windows. At each reading's own time, the search approximates the reference response with a four-second Hann average whose weights move with the reading's fraction of a second. A missing second leaves that reading unpaired. The search ranks whole-second peaks by Pearson correlation and rescores the five strongest at 0.05-second steps within one second. A parabola through the best step and its neighbors refines the start. Peaks that refine to the same start at the search resolution are merged. Nearby peaks that refine to separate starts can still make the result ambiguous. Candidates report this start to the millisecond and are ranked again by correlation. An `estimate` carries `start_sigma_s`, the standard deviation of its start. The matcher rebuilds 100 traces from the match, using the reference at the estimated start scaled by the fitted gain. It adds the match's own residuals, drawn again in blocks of five so the overlap of neighboring windows keeps its correlation. Each rebuilt trace is searched again within 5 seconds. `start_sigma_s` is `null` when a rebuilt trace's best start leaves that span. The figure covers the trace's noise and the shape of the reference near the match. A reference's timestamp convention and the recorder's clock require separate calibration.

On simulated traces from the Wuhan day reference, the error fell within one sigma in 66 to 69% of the estimates and within two sigma in 93 to 95%. That held for white noise of 0.3, 3 and 7 mHz and for resampled residuals of the real microphone trace, over 133 to 149 estimates each. The median sigma was 0.014, 0.15, 0.38 and 0.39 seconds. An earlier reference model smoothed the one-second reference once and interpolated between seconds. Readings between two seconds were smoothed half again as much as readings on one, so the match moved with the readings' phase. The Wuhan power trace landed 0.139 seconds late against its byte-identical truth, 5.2 sigma. With references cut from its own file at different phases, it moved between -0.12 and +0.22 seconds. With the moving Hann window the same trace lands 0.038 seconds late, 1.3 sigma. Across those phases it now stays between +0.004 and +0.042 seconds. `centered_rms_hz` measures the residual after removing the average frequency offset.

The JSON result has an `estimate` when the best peak passes the experimental criteria. It needs at least 24 readings covering at least a quarter of the trace windows, 170 seconds between the first and last usable readings, and 80% reference overlap on usable readings. It also needs at least 2 mHz of variation in each series by standard deviation, correlation of at least 0.85, a lead of at least 0.05 over any distinct runner-up, and scored neighbors on both sides. The trace's `gain`, its deviations regressed on the reference's, must lie between 0.8 and 1.25. A gain far from 1 means the trace follows something other than the grid at its scale, such as a motor's slip line or a wrong harmonic. The centered RMS error may reach 1.5 times `trace_noise_hz` and is never held below 2.5 mHz. An `indeterminate` result has `estimate: null` and explains the reason.

`trace_noise_hz` is the trace's own white noise, estimated without the reference. Each reading is compared with the line through neighbors no more than 2.5 seconds away, which the slow grid frequency follows closely. With fewer than eight such readings it is `null` and only the 2.5 mHz limit applies. A residual within the trace's own noise is evidence of the right alignment, and a much larger one means the reference does not explain the trace. On the Wuhan day reference, simulated traces with 3 or 7 mHz of white noise and resampled residuals from the real microphone trace gave no candidate when the true start was excluded from the search. With real microphone residuals, 52 of 60 included searches found the start within 1.5 seconds. One gave a candidate 1.6 seconds away at whole-second resolution. A noisy trace locates its start to about a second or two, not to the millisecond the output prints. The scores measure agreement within the searched interval. Field accuracy still needs validation against real recordings with independently measured UTC start times.

## Measure video flicker

The optical experiment uses FFmpeg and ffprobe. Generate the test clips from the same Freiburg fixture.

```sh
python3 -I research/enf/video_fixture.py "$work/fixtures" "$work/video"
python3 -I research/enf/optical.py "$work/video/stationary.nut" --readout-ms 20 --exposure-ms 2 \
  > "$work/video/optical-trace.csv"
python3 -I research/enf/match.py "$work/video/optical-trace.csv" "$work/fixtures/reference.csv"
```

The prototype expects a stationary, uniformly lit subject and the file's native top-to-bottom scan direction. Supply the fixed exposure duration and either the measured time between the first and last row (`--readout-ms`) or a range to search (`--readout-search-ms MIN MAX`). The search tries readouts 0.25 ms apart. For each one it measures the share of the row bands' varying brightness that the fitted flicker pattern explains, and a parabola places the maximum. The chosen readout and its share go to standard error. The search refuses a maximum at either end of the range, and a share under 5%, where the rows hold no flicker to time. On the Han iPhone sample it chose 7.54 ms, explaining 81% of the varying brightness. The synthetic clip gave 19.99 ms against its true 20 ms. A readout measured on the camera still beats one chosen from the video. Each frame timestamp stands for the start of the first row's exposure. By default the script replaces the stored frame timestamps with the regular frame clock behind them. It numbers the frames by the median interval, so a dropped frame keeps its place, and fits a straight line. A container rounds each timestamp to its time base. At 1/600 s, as in an iPhone MP4, that moves a frame by up to 0.83 ms, a fifth of a 120 Hz flicker cycle. The script refuses the fit when a timestamp departs from the line by more than 0.6 of a time-base tick, which rounding cannot explain. Use `--frame-clock pts` for a camera whose frame times really vary. The script then removes the static brightness of each row band, then follows the phase of the flicker near twice the nominal grid frequency. `--nominal-hz` selects a 50 Hz or 60 Hz grid. The output uses the same CSV fields as the audio extractor, with `tone_sigma_hz` empty until an optical uncertainty model has been validated. [Rolling-shutter timing method](https://www.mast.umd.edu/files/paper_ENF/conf_paper11_ICIP14.pdf)

The generated `daylight.nut` uses a changing overall brightness with no mains flicker. Use `--exposure-ms 2` for it and `--exposure-ms 10` for `long-exposure.nut`. The latter models a 100 Hz light whose flicker largely cancels during one exposure. Both controls should leave the frequency fields empty.

For a video with sound on a 50 Hz grid, extract its first audio track to WAV and use the same audio pipeline.

```sh
ffmpeg -nostdin -v error -n -i "$work/video/stationary.nut" -map 0:a:0 -c:a pcm_s16le "$work/video/audio.wav"
cargo run -p monas --locked --example enf_trace -- "$work/video/audio.wav" 1 2 \
  > "$work/video/audio-trace.csv"
```

Run the audio and image traces against the reference independently. Comparison against a camera recording requires camera timing and an independent reference for that recording.

Run the research tests with `python3 -B -m unittest discover -s research/enf`.
