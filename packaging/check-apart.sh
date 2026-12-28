#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

# Monas and monasd stand on their own, without the terminal.
#
# A workspace build cannot show it. Cargo builds a crate once with every
# feature anyone asked for, and sdrtop asks Monas for sound, so an engine that
# only compiles with sound, or a server that only compiles beside a terminal,
# looks healthy there. Here each is built alone, and the server's dependencies
# are read for the ones that would mean a screen or a sound card.
#
# The silent sdrtop is not here: CI lints it by itself already.
set -eu

die() { printf '%s\n' "$*" >&2; exit 1; }

# What PACKAGE is built from, a name to a line, on every platform it has
# dependencies for: macOS's sound is not in a Linux tree.
built_from() {
    cargo tree --package "$1" --locked --edges normal,build --target all \
        --prefix none --format '{p}' | cut -d ' ' -f 1 | sort -u
}

terminal=$(built_from sdrtop)
server=$(built_from monasd)
engine=$(built_from monas)

for crate in ratatui crossterm cpal; do
    # Asked of sdrtop first, which has all three: a name that changed, or a
    # tree that could not be read, must not pass for a clean server.
    printf '%s\n' "$terminal" | grep -qx "$crate" \
        || die "$crate is not in sdrtop either, so this check no longer sees what it looks for"
    for program in monasd:"$server" monas:"$engine"; do
        if printf '%s\n' "${program#*:}" | grep -qx "$crate"; then
            die "${program%%:*} is built from $crate, which is the terminal's"
        fi
    done
done
if printf '%s\n' "$server" | grep -qx sdrtop; then
    die "monasd is built from sdrtop; what they share belongs in monas"
fi

cargo check --package monas --lib --no-default-features --locked
cargo build --package monasd --locked
printf '%s\n' "monas and monasd stand on their own"
