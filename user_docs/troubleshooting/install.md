# Troubleshooting: Installing and Building

← [Troubleshooting](../troubleshooting.md)

---

## Installing

### "the prebuilt binary does not run on this system"

Not a failure. That's the installer doing its job.

The prebuilt tarball needs x86_64 Linux with glibc 2.36+. Raspberry Pi,
musl-based systems and older glibc systems need a source build. Ubuntu's
`librtlsdr.so.2` is supported through runtime loading. Neither libhackrf nor
librtlsdr is needed for startup.

The installer runs the binary to check compatibility. A failed check prints
`ldd` diagnostics and triggers a source build with `cargo install`.

### "checksum mismatch" or "could not download SHA256SUMS"

The installer refuses to unpack a download it can't verify, and that's on
purpose: an earlier version quietly skipped this check when the network hiccuped,
which is not a check at all.

Usually it's a transient network problem, so try again. If it keeps happening,
download the tarball and `SHA256SUMS` from the
[releases page](https://github.com/musithang/sdrtop/releases) by hand and compare them yourself. If they
genuinely disagree, please [open an issue](https://github.com/musithang/sdrtop/issues), because that should
never happen.

`--no-verify` exists and skips the check. Have a reason.

### "sha256sum is needed to verify the download"

Your system has no `sha256sum`. It's in `coreutils` on most distributions, and
in `busybox` on Alpine. Install it, or use `cargo install sdrtop --locked`,
which doesn't need it.

### `cargo install sdrtop` fails on libhackrf

Current source builds require no native SDR libraries or headers. Check the
version being installed. Older releases linked both libraries at build time.
See [The build fails looking for libhackrf](#the-build-fails-looking-for-libhackrf).

### Which build am I actually running?

```sh
sdrtop --version
```

From 0.4.2 onward that prints the commit too, like `sdrtop 0.4.2 (a1b2c3d)`. A
`-dirty` suffix means it was built from a tree with uncommitted changes. Worth
pasting into any issue you open, because "0.4.2" alone doesn't distinguish a
release from an `install.sh --git` build off `main`.

---

## Building

### The build fails with "lock file version 4"

Your `cargo` is too old. The lockfile needs cargo 1.78 or newer, and distribution
Rust packages are frequently behind. Install rustup:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Note that 1.78 only gets you past the *lockfile*. The code itself needs **1.88 or
newer**, so a toolchain in between clears this error and then fails on the source
with something like `no method named as_chunks found for slice`. If you see that,
the fix is the same command above: `rustup update stable`.

### The build fails looking for libhackrf

Current source builds need Rust 1.88+ and a C compiler/linker. They need no
libhackrf, librtlsdr, SDR development headers or pkg-config.

Older releases may still require both development libraries.
The installer recognizes sdrtop's missing-libhackrf `build.rs` panic and native
linker errors for missing `-lhackrf` or `-lrtlsdr`.
It installs the distribution's development packages and retries the same
release once. Unrelated build failures receive no retry.
On Debian or Ubuntu, the packages are `libhackrf-dev librtlsdr-dev pkg-config`.
Install these by hand if automatic package installation fails.

The installer from `main` may also select an older version through the latest
release URL. It checks downloaded binaries before installation. An old binary
with missing libraries triggers a source build of that same release.
Use `sh install.sh --git` to select `main` explicitly.
Git builds receive no legacy dependency retry.
A failed build or startup check leaves an existing installation unchanged.

For a runtime loading error, follow
[A native backend's library is unavailable](radio.md#a-native-backends-library-is-unavailable).

---

← [Troubleshooting](../troubleshooting.md)
