// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

// The command line. Kept in its own file because two things read it: `main.rs`
// parses with it, and `build.rs` `include!`s this file to render the man page
// from the same `Parser` derive.
//
// So this file stays self-contained - no `crate::` paths, no imports beyond what
// a build script can also satisfy, and no `//!` module docs, which are invalid
// through an `include!`. The module's documentation lives on `mod cli;` in
// `main.rs` instead.

// ASCII ranges (`0-40`, not an en dash) on purpose: these strings become the
// man page, and a bare `groff -man` pipeline without preconv renders a
// non-ASCII dash as mojibake. `man(1)` itself gets it right; not everything
// that reads a man page is `man(1)`.
use clap::Parser;
use std::path::PathBuf;

// `version` is not decoration: it is the first thing anyone pastes into a bug
// report, and a packaged binary that cannot say which build it is makes every
// report ambiguous. The crate version alone stopped being enough once
// install.sh could install from `main` as readily as from a release, so
// `build.rs` folds the commit in and this prints `0.4.1 (2ec9491)`.
//
// `option_env!` rather than `env!`, and that is forced: `build.rs` `include!`s
// this file, and a build script is compiled before it runs, so before any
// `cargo:rustc-env` it emits exists. `env!` would refuse to compile there.
// Inside the build script this is therefore always the fallback arm, which is
// correct: the man page carries the plain version and no commit.
pub(crate) const VERSION: &str = match option_env!("MONASD_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

/// The Monas mark beside its name, as `--help` opens and as monasd greets a
/// terminal: the moon over the sun and its two waves.
///
/// Not ASCII, and the one exception to the rule above: it never reaches the
/// man page, because clap_mangen does not render `before_help`.
pub const LOGO: [&str; 2] = ["  \u{2570}\u{2500}\u{256f}", " ((\u{b7}))  monas"];

/// [`LOGO`], with the dot in the mark's amber and the outer wave in its grey
/// when `colour`, the rest in the terminal's own colour so it reads on a
/// light background as on a dark one.
///
/// clap prints `--help` through a stream that drops the colours where the
/// output is not a terminal or `NO_COLOR` is set, so `--help` can always be
/// given the coloured one.
pub fn logo(colour: bool) -> String {
    if !colour {
        return LOGO.join("\n");
    }
    const AMBER: &str = "\x1b[38;2;255;181;71m";
    const ASH: &str = "\x1b[38;2;107;112;104m";
    const RESET: &str = "\x1b[0m";
    format!(
        "{}\n {ASH}({RESET}({AMBER}\u{b7}{RESET}){ASH}){RESET}  monas",
        LOGO[0]
    )
}

/// The sections `--help` adds after the flags, and the man page after its
/// OPTIONS: a heading and its text, the same words in both.
///
/// Laid out for an 80-column terminal by hand, because the tables are tables:
/// the body's lines are kept as written, indented by two in `--help`, set
/// without filling in the man page. ASCII only, for the reason above.
///
/// Every list here is the code's list written out, and the tests in `main.rs`
/// hold each one to its source in both directions: the modes to the engine's
/// table, the routes to the server's router, the kinds of radio to the
/// parser of `--device`, the port to the default, and the config block to
/// what the config reads.
pub const SECTIONS: &[(&str, &str)] = &[
    (
        "Modes",
        "\
Each mode is named after the sdrtop view that shows its work, so a script
and the person at the terminal mean the same thing by net_survey:

  Spectrum           spectrum
  NET, 2.4 GHz       net, net_survey
  Bluetooth LE       net_ble, net_census, net_connection
  LE Coded PHY       net_coded
  Classic Bluetooth  net_bt, net_piconet, net_bench
  Wi-Fi              wifi_survey, wifi_frames, wifi_airtime, wifi_paths
  Pagers             radio_pocsag
  Aircraft           radio_adsb
  Iridium            radio_castaway
  FT8                radio_ft8
  FT8 Lab            lab_ft8_signal, lab_ft8_band, lab_ft8_receiver
  Demodulator        lab_signal
  Doppler            lab_doppler
  Noise floor        lab_floor

spectrum is the default. The other Lab benches and the compact views read
nothing beyond the spectrum, so they need no mode of their own. lab_doppler
has no sdrtop view yet: it watches the carriers the doppler command chose.
Nor has lab_floor: it exposes the band's floor for as long as it runs.",
    ),
    (
        "API",
        "\
Everything is under http://ADDR/v1, JSON in and out:

  GET  /v1/health      the radio, streaming or not, stale or not, samples lost
  GET  /v1/radios      the radios found, and which one is open
  GET  /v1/config      the engine's settings, as they would be saved now
  GET  /v1/snapshot    every reading, or why it has none, and when it was read
  GET  /v1/spectrum    the latest spectrum frame, its bins and their RBW
  GET  /v1/pager       the pages, as the pager shows them (?since=N: newer)
  GET  /v1/adsb        the aircraft heard, each field dated, where to look,
                       and when each comes closest if it holds its course
  GET  /v1/castaway    where Iridium's calls say this radio is, its frequency
                       error, which way its aerial sees, or why not yet
  GET  /v1/castaway/satellites/{number}  one of them: its pass, what was
                       foretold of it, its beams and when it comes again
  GET  /v1/ft8         the FT8 decodes and their physics (?since=N: newer)
  GET  /v1/doppler     each carrier's spectrogram rows, its line and the
                       differential our oscillator cancels from (?since=N)
  GET  /v1/floor       the floor exposed in fine bins: its depth, the lines
                       chance does not explain, their grids, steady or fading
  GET  /v1/listen      the channel listened to: its level over its noise,
                       the squelch and why, the sound's latency and clock
  GET  /v1/listen/watch  a band watched whole: each channel's level, the
                         conversations, and whom the listener follows
  GET  /v1/listen/shortwave  the broadcasting bands where you are, each
                             carrier heard and what the schedule has on it
  GET  /v1/listen/ham  the amateur bands, the voices found in the watched
                       segment, the last two minutes and the beacons
  GET  /v1/listen/airband  the airports near you, the watched desk's
                           frequencies, every over kept and the one playing
  GET  /v1/listen/noaa  NOAA Weather Radio's seven channels, and every alert
                        read on them
  POST /v1/listen/recording       record the sound to a WAV, with a journal
                                  of every tuning and loss in it
  POST /v1/listen/recording/stop  stop it, keeping what was taken
  GET  /v1/net/band    2.4 GHz occupancy by MHz, duty with its uncertainty
  GET  /v1/net/census  the transmitters heard, each with its readings
  GET  /v1/net/ble     BLE packets and their physics (?since=N: newer)
  GET  /v1/net/coded   LE Coded packets, the same way (?since=N: newer)
  GET  /v1/net/bt      classic Bluetooth hits, slot timing and headers
  GET  /v1/net/fer     the frame error rate against SNR
  GET  /v1/net/wifi/survey   Wi-Fi channels 1 to 13: busy, airtime, quietest
  GET  /v1/net/wifi/frames   Wi-Fi frames on this channel (?since=N: newer)
  GET  /v1/net/wifi/airtime  this channel's airtime: share, spenders, gaps
  GET  /v1/net/wifi/paths    the path from one router (?since=N: newer)
  POST /v1/recording        start a SigMF recording (seconds, gigabytes)
  POST /v1/recording/stop    stop it, keeping what was already captured
  GET  /v1/recordings        the recordings in the recordings folder
  GET  /v1/recordings/{name} one recording's .sigmf-meta; the data stays here
  POST /v1/export            write this mode's CSV files into the data folder
  GET  /v1/provenance  which radio, tuned where, against what reference
  POST /v1/command     one command, answered with what was done or why not
  GET  /v1/events      a WebSocket: commands applied, log lines, gaps, stalls

On loopback anyone on this machine may use it. Anywhere else every request
carries the token from the config, and monasd will not start without one:

  Authorization: Bearer TOKEN

There is no TLS: across a network you do not trust, use an SSH tunnel.
Every field of every answer, every command and every event:
https://github.com/musithang/sdrtop/blob/main/user_docs/api.md",
    ),
    (
        "Config",
        "\
The radio's settings are shared with sdrtop, from the same file. monasd's
own are one block, and a flag wins over the line it matches:

  [monasd]
  listen    = \"0.0.0.0:7373\"
  token     = \"a long random string, not this one\"
  mode      = \"net_survey\"
  addresses = \"masked\"
  pager_masked = true

addresses (full, oui or masked) and pager_masked decide how much of what
is heard is shown, on every route, from the first request; pager_mine
shows one pager address alone. recordings_dir is where recordings and
exports go (by default sdrtop's folder), and the [record] block sets the
recordings' limits. job = \"occupancy\" logs the 2.4 GHz band there, one
JSON line per megahertz per minute, a file per UTC day, every blind stretch
a gap line; it runs on net_survey. On exit monasd writes back the radio's
settings and nothing else.",
    ),
    (
        "Examples",
        "  monasd
      the one radio plugged in, the spectrum, on 127.0.0.1:7373
  monasd --device rtlsdr --frequency 433920000 --gain 30
  monasd --mode net_survey --listen 0.0.0.0:7373
  curl -s http://127.0.0.1:7373/v1/health
  curl -s -H 'Content-Type: application/json' \\
       -d '{\"command\":\"tune\",\"hz\":433920000}' http://127.0.0.1:7373/v1/command
  websocat ws://127.0.0.1:7373/v1/events",
    ),
    (
        "Exit status",
        "  0  stopped by SIGTERM or Ctrl-C, and the radio's settings saved
  1  could not start, or could not save: the reason is the last line on
     stderr (no radio, several and no --device, a mode it does not know,
     an address it cannot use, a token missing)
  2  a flag it does not understand",
    ),
];

/// [`SECTIONS`] as `--help` prints them after the flags: each heading as
/// clap prints its own, the text indented under it.
pub fn after_long_help() -> String {
    SECTIONS
        .iter()
        .map(|(heading, body)| {
            let body: Vec<String> = body
                .lines()
                .map(|l| {
                    if l.is_empty() {
                        String::new()
                    } else {
                        format!("  {l}")
                    }
                })
                .collect();
            format!("{heading}:\n{}", body.join("\n"))
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[derive(Parser)]
#[command(
    name = "monasd",
    version = VERSION,
    about = "Monas with no screen: one radio, its receivers, and an HTTP API",
    before_help = logo(true),
    long_about = "\
monasd runs Monas, the engine under sdrtop, with no screen. It opens one
radio, computes what one of sdrtop's views would compute, and serves the
radio's state over HTTP and a WebSocket until SIGTERM or Ctrl-C. Then it
stops the radio and saves the radio's settings.

It reads the same config file as sdrtop, so a radio set up in the terminal
is set up here too. The log goes to stderr, a line per line, for a terminal,
a pipe or the journal. A radio that goes away is looked for again until it
is back, and the time it was gone is said.",
    after_help = "The modes, the API, the config block and examples: monasd --help, or man monasd.",
    after_long_help = after_long_help(),
)]
pub struct Cli {
    /// The config file, shared with sdrtop (default ~/.config/sdrtop/config.toml)
    ///
    /// monasd reads the radio's settings and its own [monasd] block from it,
    /// and on exit writes back the radio's settings only. A file that does not
    /// exist yet is fine: the defaults are used, and it is written on exit.
    #[arg(long, value_name = "FILE")]
    pub config: Option<PathBuf>,

    /// Which kind of radio: hackrf, rtlsdr, airspy, airspyhf, sdrplay, plutosky, tinysa, soapy
    ///
    /// Without it monasd looks for every kind it can open. With one radio
    /// found it opens that one; with several it refuses and names them, since
    /// there is nobody at a terminal to ask. tinysa takes a serial port and an
    /// input (tinysa=/dev/ttyACM0?input=low), soapy takes SoapySDR's device
    /// arguments (soapy=driver=lime).
    #[arg(long, value_name = "KIND[=SELECTOR]")]
    pub device: Option<String>,

    /// Center frequency in Hz, e.g. 433920000; overrides the config
    #[arg(long, value_name = "HZ")]
    pub frequency: Option<u64>,

    /// Gain: a total in dB, or stages by name like LNA=28,VGA=12; overrides the config
    ///
    /// A total is spread over the stages the way sdrtop's gain knob spreads
    /// it. The stage names are the radio's own, as sdrtop's Gain panel shows
    /// them.
    #[arg(long, value_name = "DB")]
    pub gain: Option<String>,

    /// The first gain stage in dB, whatever the radio calls it (HackRF LNA, RTL-SDR tuner)
    #[arg(long, value_name = "DB")]
    pub lna: Option<u32>,

    /// The second gain stage in dB, on a radio that has one
    #[arg(long, value_name = "DB")]
    pub vga: Option<u32>,

    /// Where to serve the API, host:port (default 127.0.0.1:7373)
    ///
    /// Anywhere but loopback needs a token in the config's [monasd] block:
    /// the API retunes the radio, and monasd will not offer that to anyone
    /// who can reach the port. The block's listen line sets it too.
    #[arg(long, value_name = "ADDR")]
    pub listen: Option<String>,

    /// What to compute, by the name of the sdrtop view that shows it (default spectrum)
    ///
    /// The names are listed under Modes below; a name monasd does not know is
    /// refused with the list. The [monasd] block's mode line sets it too.
    #[arg(long, value_name = "MODE")]
    pub mode: Option<String>,
}
