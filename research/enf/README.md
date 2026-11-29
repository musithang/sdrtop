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
