#!/bin/sh

# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

# Refresh the embedded NOAA Weather Radio transmitters.
#
#   packaging/update-noaa.sh
#
# Downloads CCL.js, the file behind the National Weather Service's station
# listing, records its checksum and today's date, and hands it to the
# generator in crates/monas/src/sked/nwr.rs, which rewrites
# crates/monas/src/sked/noaa.tsv. The snapshot is only ever this script's
# output (POLICY rule 7). Transmitters move and change channel a few times a
# year; run this when a release wants a fresh list. The same shape as
# update-ourairports.sh.
#
# The terms, from weather.gov/disclaimer: the information on the service's
# pages is "in the public domain, unless specifically noted otherwise", and
# may be used for any lawful purpose without claiming it as one's own or
# implying an endorsement.
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
URL="https://www.weather.gov/source/nwr/JS/CCL.js"

DIR=$(mktemp -d)
trap 'rm -rf "$DIR"' EXIT

curl --fail --silent --show-error --location --output "$DIR/CCL.js" "$URL"
grep -q '^CALLSIGN\[0\] = "' "$DIR/CCL.js" || {
    echo "update-noaa.sh: CCL.js has no CALLSIGN rows" >&2
    exit 1
}

(cd "$DIR" && sha256sum CCL.js > SHA256SUMS)
date -u +%Y-%m-%d > "$DIR/FETCHED"

# In the engine's crate, and asserted to have run: with a name that matches
# nothing, cargo reports success for zero tests and the snapshot is never
# rewritten, while this script says it was.
SDRTOP_NOAA_DIR="$DIR" cargo test -p monas --locked --manifest-path "$ROOT/Cargo.toml" \
    -- --ignored --exact sked::nwr::tests::regenerate_the_noaa_snapshot \
    > "$DIR/test.log" 2>&1 || { cat "$DIR/test.log" >&2; exit 1; }
grep -q 'test result: ok. 1 passed' "$DIR/test.log" || {
    cat "$DIR/test.log" >&2
    echo "update-noaa.sh: the generator did not run; nothing was rewritten" >&2
    exit 1
}

echo "update-noaa.sh: crates/monas/src/sked/noaa.tsv rewritten from the listing of $(cat "$DIR/FETCHED")"
