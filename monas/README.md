<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../user_docs/pics/monas/monas-mark-on-dark-512.png">
    <img src="../user_docs/pics/monas/monas-mark-on-light-512.png" alt="Monas logo" width="96">
  </picture>
</p>

<h1 align="center">Monas</h1>

<p align="center">
  <b>A measuring engine for software defined radios.</b><br>
  <sub>It listens, it measures, and when it doesn't know, it says so and why.</sub>
</p>

<p align="center">
  <a href="#try-it">Try it</a> ·
  <a href="#what-it-measures">What it measures</a> ·
  <a href="../user_docs/monas/monasd.md">Guide</a> ·
  <a href="../user_docs/api.md">API</a> ·
  <a href="../README.md">sdrtop, the terminal</a>
</p>

---

**Monas takes the samples from your radio and turns them into measurements.**
The FFT is borrowed. Every filter, demodulator and decoder around it is written
here, from scratch, in Rust. There were perfectly good libraries for most of
this. I wanted to know how it works, and it got out of hand.

You can use it in two ways today, and neither is the lesser one:

| | |
|---|---|
| **[sdrtop](../README.md)** | Monas with a face: the terminal, for people who like to look at things |
| **[monasd](../user_docs/monas/monasd.md)** | Monas with no screen: an HTTP API and a WebSocket, for programs, and for radios that live in the attic |

## Try it

You need a radio, and monasd, which the installer puts in beside sdrtop. This
is for a HackRF; [the other radios](../user_docs/install.md#every-flag-it-takes)
have a flag each:

```sh
curl -fsSL https://raw.githubusercontent.com/musithang/sdrtop/main/packaging/install.sh | sh -s -- --hackrf
monasd --frequency 100000000
```

Ask it how quiet it is around you, in dB under the loudest thing the radio can
say:

```sh
curl -s http://127.0.0.1:7373/v1/spectrum | jq .value.noise_floor_dbfs
```

```
-89.76129
```

Tell it where to go:

```sh
curl -s -H 'content-type: application/json' \
     -d '{"command":"tune","hz":433920000}' http://127.0.0.1:7373/v1/command
```

```json
{"reply":"applied","detail":"tuned to 433.920000 MHz"}
```

Tell it to go somewhere silly:

```json
{"reply":"refused","reason":"99000.000000 MHz is not a frequency this radio tunes (1 MHz to 6 GHz)"}
```

Those are the answers my HackRF gave, on my desk, one evening in December. That
last one is most of its personality. A reading it can't stand behind comes back
as `absent`, with the reason, and never as a zero that looks like an answer.
Your script will be slightly more annoying to write and a lot harder to fool.

## What it measures

| | |
|---|---|
| **Any signal** | Spectrum, noise floor, SNR, occupied bandwidth, I/Q balance, and every sample that got lost, with whose fault it was. Sometimes it's mine |
| **To listen to** | FM with RDS, AM, sideband, Morse, the airband, marine, PMR446, NOAA Weather Radio with its alerts |
| **To decode** | FT8, ADS-B, POCSAG |
| **At 2.4 GHz** | Bluetooth LE, classic Bluetooth and Wi-Fi, each packet measured and not only read |

It only listens. Nothing in it transmits.

## Made with it

- **[The flaw in the quartz](../research/quartz/)**: Bluetooth devices told apart by their crystal's error
- **[The ionosphere, live](../research/ionosphere/)**: the sun rising over a radio path, in thousandths of a hertz
- **[The hum as a clock](../research/enf/)**: when a recording was made, from the mains hum in it

If you build something on it, tell me. I'd like this list to stop being only me.
And if you'd rather build something *in* it, [here is where to
start](../CONTRIBUTING.md#where-to-start).

## What it isn't yet

**A Rust library you can build on.** The crates are on crates.io because `cargo
install` insists, and their insides move whenever I have a better idea, usually
around midnight. A steady library, with sources other than a radio, is where
this is going. Until then the API is the part I try not to break.

## Read more

| | |
|---|---|
| **[monasd](../user_docs/monas/monasd.md)** | Starting it, the token, logging a band for a week, running it as a service |
| **[The API](../user_docs/api.md)** | Every route, field, command and event, written from the code by a test, because I don't trust myself either |
| **[From the antenna to the screen](../user_docs/monas/signal-path.md)** | How a sample travels, and what happens when one gets lost |
| **[The demodulator](../user_docs/monas/demodulator.md)** | The arithmetic, left in |
| **[The ten rules](../POLICY.md)** | Why it would rather say nothing than guess |
