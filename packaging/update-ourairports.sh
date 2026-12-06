#!/bin/sh

# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

# Refresh the embedded airports and their airband frequencies.
#
#   packaging/update-ourairports.sh
#
# Downloads OurAirports' airports.csv and airport-frequencies.csv, records
# their checksums and today's date, and hands them to the generator in
# crates/monas/src/sked/ourairports.rs, which rewrites
# crates/monas/src/sked/airports.tsv with every airport that has a frequency
# between 118 and 137 MHz. The snapshot is only ever this script's output
# (POLICY rule 7). OurAirports updates its files every night; run this when
# a release wants fresher names. The same shape as update-eibi.sh.
#
# OurAirports' terms, from ourairports.com/data: "All data is released to
# the Public Domain, and comes with no guarantee of accuracy or fitness for
# use." Credit is asked, not required; CREDITS.md gives it.
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BASE="https://davidmegginson.github.io/ourairports-data"

DIR=$(mktemp -d)
trap 'rm -rf "$DIR"' EXIT

curl --fail --silent --show-error --location \
    --output "$DIR/airports.csv" "$BASE/airports.csv"
head -c 200 "$DIR/airports.csv" | grep -q '"ident"' || {
    echo "update-ourairports.sh: airports.csv has no ident column" >&2
    exit 1
}
# One request at a time, a second apart: this is someone else's server.
sleep 1
curl --fail --silent --show-error --location \
    --output "$DIR/airport-frequencies.csv" "$BASE/airport-frequencies.csv"
head -c 200 "$DIR/airport-frequencies.csv" | grep -q '"frequency_mhz"' || {
    echo "update-ourairports.sh: airport-frequencies.csv has no frequency_mhz column" >&2
    exit 1
}

(cd "$DIR" && sha256sum airports.csv airport-frequencies.csv > SHA256SUMS)
date -u +%Y-%m-%d > "$DIR/FETCHED"

# In the engine's crate, and asserted to have run: with a name that matches
# nothing, cargo reports success for zero tests and the snapshot is never
# rewritten, while this script says it was.
SDRTOP_OURAIRPORTS_DIR="$DIR" cargo test -p monas --locked --manifest-path "$ROOT/Cargo.toml" \
    -- --ignored --exact sked::ourairports::tests::regenerate_the_airports_snapshot \
    > "$DIR/test.log" 2>&1 || { cat "$DIR/test.log" >&2; exit 1; }
grep -q 'test result: ok. 1 passed' "$DIR/test.log" || {
    cat "$DIR/test.log" >&2
    echo "update-ourairports.sh: the generator did not run; nothing was rewritten" >&2
    exit 1
}

echo "update-ourairports.sh: crates/monas/src/sked/airports.tsv rewritten from OurAirports of $(cat "$DIR/FETCHED")"
