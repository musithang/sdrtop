# ENF audio fixtures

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

The example reads little-endian RIFF WAV with signed 16-bit PCM (format tag 1). Select the channel by its one-based index and choose harmonic `1` for 50 Hz or `2` for 100 Hz. Around that line it uses four-second Hann windows with a nominal two-second hop.

In the output, `elapsed_s` is the measurement window's center on the file's sample clock, with the filter timing accounted for. `frequency_hz` and `tone_sigma_hz` are scaled to the 50 Hz fundamental. The sigma describes the estimator's tone-in-noise model. Sample clock error and uncertainty in a later timestamp match require separate measurements. When the estimator refuses a line, the frequency and sigma fields are empty and `reason` gives the cause. Individual detections are candidate lines, including occasional peaks caused by noise.

## Search a reference interval

```sh
python3 -I research/enf/match.py "$work/drifting-trace.csv" "$work/fixtures/reference.csv" \
  --start 2026-11-09T19:00:00Z --end 2026-11-09T20:00:00Z
```

The optional bounds select inclusive start times to search. Use Unix seconds or ISO timestamps with an explicit time zone. For a reference with a known relative clock, supply `elapsed_s,frequency_hz` at one-second intervals and use relative seconds for the bounds. The result then reports offsets on that reference clock. Use a reference from the same synchronous grid as the recording.

The search applies a four-second discrete Hann smooth to the one-second reference and interpolates it at each reported audio window center. Gaps leave missing pairs. It ranks whole-second starts by Pearson correlation and reports up to five peaks at least 15 seconds apart. `centered_rms_hz` measures the residual after removing the average frequency offset.

The JSON result has an `estimate` when the best peak passes the experimental criteria. It needs at least 24 readings covering at least a quarter of the trace windows, 170 seconds between the first and last usable readings, and 80% reference overlap on usable readings. It also needs at least 2 mHz of variation in each series by standard deviation, correlation of at least 0.85, centered RMS error at most 2.5 mHz, a lead of at least 0.05 over any distinct runner-up, and scored neighbors on both sides. An `indeterminate` result has `estimate: null` and explains the reason. The scores measure agreement within the searched interval. Field accuracy still needs validation against real recordings with independently measured UTC start times.

Run the matching tests with `python3 -B -m unittest discover -s research/enf`.
