# Credits

This project was developed with humans and AI working together.

## Contributors

- **[@gorkemgun](https://github.com/gorkemgun)**: the RTL-SDR backend (R820T /
  R828D / E4000), written against the `SdrDevice` abstraction and confirmed on
  real hardware in both normal RX and observer mode. It is the single change
  that took sdrtop from a one-device app to a two-device one.
- **[@AlCalzone](https://github.com/AlCalzone)**: the tinySA / tinySA Ultra
  backend, staged as a sequence of reviewable PRs - calibrated power-trace
  acquisition, native band sweeps, and the device-options framework with
  numeric entry that both the spectrum analyzer and tinySA controls now share.
  Verified on a tinySA Ultra ZS405. Thank you for the care put into structuring
  it this way.
- **[@kajoty](https://github.com/kajoty)**: the SoapyRemote fixes (a remote
  host asked directly, the AMP as a switch, the whole-chain gain fallback) and
  `soapy_probe`, and the first ADS-B receiver for sdrtop (#22), for RTL-SDR
  and HackRF. The receiver that shipped was written again from the standards,
  but it starts where that one did: its reference frame
  `8D4BB463003D10000000001B5BEC`, its idea of testing the slicer on a known
  frame modulated in software, and its DC-leakage case, offset and block
  size, are all in the new receiver's tests.

Found a bug, tested a clone nobody else owns, or sent a patch? Open an issue or
a pull request and your name belongs here too.

## Packaging

- **Ateles ([@4goettma](https://github.com/4goettma))**: the Arch Linux
  packages on the AUR, `sdrtop`, `sdrtop-git` and `sdrtop-bin`, kept current:
  the optional radio libraries and a build that matches the release profile.

## Hardware

- **[Airspy](https://airspy.com/)**: an Airspy R2 and an Airspy HF+ Discovery,
  engineering samples, sent to the project in October 2026.
- **[SDRplay](https://www.sdrplay.com/)**: an RSP1B, sent to the project in
  October 2026.

## Data

- **The Bluetooth SIG's assigned numbers**
  ([bitbucket.org/bluetooth-SIG/public](https://bitbucket.org/bluetooth-SIG/public)):
  company identifiers, 16-bit service UUIDs and Core versions, read from
  `company_identifiers.yaml`, `service_uuids.yaml` and `core_version.yaml`
  into the dated snapshot `crates/monas-bt/src/sig_numbers.tsv` by
  `packaging/update-sig.sh`. They name a BLE advertiser's company and a
  classic link manager's company and Core version, rather than leaving two
  numbers. The names remain the SIG's.
- **[Natural Earth](https://www.naturalearthdata.com/)** (public domain):
  the land polygons at 1:110m, `packaging/data/ne_110m_land.geojson` from the
  `natural-earth-vector` repository (5.2.0-pre), packed into
  `crates/monas/src/geo/land.bin` by the converter in `crates/monas/src/geo/land.rs`, whose test
  rebuilds it on every run. They are the coastlines on the FT8 map.
- **The FT4 and FT8 protocols' reference files**: S. Franke, B. Somerville
  and J. Taylor, "The FT4 and FT8 Communication Protocols", QEX July/August
  2020, and its public-domain reference programs and tables (the ARRL QEX
  files page). The LDPC code's generator and parity-check tables are
  `crates/monas-ft8/src/ldpc_generator.dat` and `ldpc_parity.dat`, unaltered.
- **[EiBi](http://www.eibispace.de/)**, Eike Bierwirth's shortwave
  schedules: who is on which frequency, when, in what language, aimed where
  and from which site, read from a season's `sked-<season>.csv` and the
  README's code tables into the dated snapshot
  `crates/monas/src/sked/eibi.tsv` by `packaging/update-eibi.sh`, once a
  season. They name the stations on the shortwave screen, always as the
  schedule's word and never as something heard. EiBi's terms, from its
  README: "All my frequency lists are free of cost, and any person is
  absolutely free to download, use, copy, or distribute these files or to
  use them within third-party software."
- **[OurAirports](https://ourairports.com/)**, David Megginson's open data
  on the world's airports, kept by its volunteers: every airport with a
  frequency between 118 and 137 MHz, its position and those frequencies,
  read from `airports.csv` and `airport-frequencies.csv` into the dated
  snapshot `crates/monas/src/sked/airports.tsv` by
  `packaging/update-ourairports.sh`. They name the frequencies on the
  Airband screen, always as OurAirports' word and never as something heard.
  OurAirports' terms: "All data is released to the Public Domain, and comes
  with no guarantee of accuracy or fitness for use." Credit is asked for,
  not required, and given here gladly.
- **[The National Weather Service](https://www.weather.gov/nwr/)**'s listing
  of its NOAA Weather Radio transmitters: where each is, its channel, its
  power and the counties it serves, read from the file behind the listing
  into the dated snapshot `crates/monas/src/sked/noaa.tsv` by
  `packaging/update-noaa.sh`. It names the nearest transmitter listed on a
  channel, always as the listing's word and never as something heard. The
  service's pages are "in the public domain, unless specifically noted
  otherwise"; it has no part in sdrtop and does not endorse it.
- **The ITU Radio Regulations**, Article 5: the three Regions, the Tropical
  Zone and the broadcasting bands each Region allocates, in
  `crates/monas/src/geo/itu.rs` and `crates/monas/src/signal/listen/bands.rs`.
- **The IARU band plans** of Region 1 (HF, effective 1 June 2016; VHF and
  UHF, effective December 2020), Region 2 (September 2020) and Region 3
  (R3-004 Rev. 2, November 2024): where amateurs talk in single sideband on
  each band, and the frequencies the plans name, in
  `crates/monas/src/geo/bandplan.rs`. A band plan is the amateurs'
  recommendation to themselves; the Ham voice screen shows it as the plan's
  word.
- **The NCDXF/IARU International Beacon Project** (the Northern California
  DX Foundation and the IARU): the eighteen beacons, their rotation over
  14.100, 18.110, 21.150, 24.930 and 28.200 MHz and the four dashes of each
  turn, in `crates/monas/src/sked/ncdxf.rs` and
  `crates/monas-demod/src/watch/beacon.rs`.
- **NOAA's General Solar Position Calculations** (Global Monitoring
  Division): the declination and equation-of-time series behind the map's
  day, twilight and night, in `crates/monas/src/geo/sun.rs`.
- **G. Oligeri and S. Sciancalepore, ["Physical layer data acquisition of
  IRIDIUM satellites broadcast
  messages"](https://doi.org/10.17632/xcxspv8c2r.2)** (CC BY 4.0): two months
  of Iridium ring calls received in Doha, Qatar. Castaway was tried on them,
  and the pictures in its guide page are drawn from them. The data itself is
  not in this repository.

## Development approach
- **Core code**: Written and reviewed by humans
- **AI assistance**: Used Claude Code for implementation, architecture discussion, and problem-solving
- **Quality gate**: All changes reviewed and tested by humans before merge

## Tools
- [Claude Code](https://claude.com): development environment
- Rust ecosystem (Cargo, rustc, etc.)

## The reality
We use AI tools as part of our workflow because they make us faster and smarter. That's normal in 2026. What matters is that humans stay in control and code gets reviewed properly. This project does both.
