# Troubleshooting

← [Back](README.md)

---

## Start here: the log file

sdrtop owns the whole terminal while it runs, so there's nowhere on screen for an
error that arrives mid-session. Everything of that kind goes to:

```
~/.config/sdrtop/sdrtop.log
```

Config parse warnings, driver messages, and whatever the backend libraries feel
like saying (librtlsdr in particular is talkative: "Allocating zero-copy buffers",
"Found … tuner", "[R82XX] PLL not locked!"). If sdrtop did something strange and
told you nothing, read that file first. Ask me how I know. It's also the
single most useful thing to attach to a bug report.

The in-app log is a different thing: that's sdrtop talking to you about retunes,
gain changes and warnings, shown in the `log` panel and in the Command Rail's `L`
overlay.

---

## What went wrong?

**The radio**

| What you see | Go to |
|---|---|
| "No SDR device found" | [The radio isn't found](troubleshooting/radio.md#no-sdr-device-found) |
| A library is unavailable, or a symbol is missing | [A native backend's library](troubleshooting/radio.md#a-native-backends-library-is-unavailable) |
| An Airspy Mini, an RSP, a Pluto or a Lime isn't listed | [SoapySDR devices](troubleshooting/radio.md#a-soapysdr-device-doesnt-appear) |
| "Permission denied" | [Permissions](troubleshooting/radio.md#permission-denied) |
| The RTL-SDR is in `lsusb` and won't open | [The kernel has it](troubleshooting/radio.md#the-kernel-stole-your-dongle) |
| A clone behaves oddly | [Clones](troubleshooting/radio.md#clones-behave-differently) |

**While it runs**

| What you see | Go to |
|---|---|
| Nothing moves | [Frozen spectrum](troubleshooting/running.md#spectrum-and-waterfall-are-frozen) |
| "Started twice and sent no samples" | [The silent start](troubleshooting/running.md#the-header-says-it-started-twice-and-sent-no-samples) |
| A key does nothing | [Keys](troubleshooting/running.md#a-key-does-nothing) |
| Samples are dropping, or it stutters | [Drops](troubleshooting/running.md#samples-are-dropping), [stuttering](troubleshooting/running.md#stuttering-at-high-sample-rates) |
| USB errors | [USB](troubleshooting/running.md#usb-errors-zero-length-transfers) |
| Settings, or markers, are gone | [Settings](troubleshooting/running.md#my-settings-vanished-after-i-edited-the-config), [not saved](troubleshooting/running.md#settings-arent-saved-at-all), [markers](troubleshooting/running.md#markers-arent-persisting) |

**A number looks wrong**

| What you see | Go to |
|---|---|
| RDS shows nothing | [RDS](troubleshooting/measurements.md#rds-shows-nothing) |
| The demod says it dropped blocks | [Dropped blocks](troubleshooting/measurements.md#the-demod-says-blocks-were-dropped) |
| The bandwidth or the noise floor moved with the sample rate | [Bandwidth](troubleshooting/measurements.md#occupied-bandwidth-changed-when-i-changed-the-sample-rate), [noise floor](troubleshooting/measurements.md#the-noise-floor-jumped-when-i-changed-the-sample-rate) |
| A spike in the middle, or mirror images | [DC](troubleshooting/measurements.md#dc-offset-or-dc-spike-is-high), [IRR](troubleshooting/measurements.md#irr-is-low) |

**Installing and building**

| What you see | Go to |
|---|---|
| The prebuilt binary doesn't run here | [Prebuilt binary](troubleshooting/install.md#the-prebuilt-binary-does-not-run-on-this-system) |
| A checksum complaint | [Checksum mismatch](troubleshooting/install.md#checksum-mismatch-or-could-not-download-sha256sums), [no sha256sum](troubleshooting/install.md#sha256sum-is-needed-to-verify-the-download) |
| The build stops at the lock file, or at libhackrf | [Lock file](troubleshooting/install.md#the-build-fails-with-lock-file-version-4), [libhackrf](troubleshooting/install.md#the-build-fails-looking-for-libhackrf) |
| You aren't sure which build you have | [Which build](troubleshooting/install.md#which-build-am-i-actually-running) |

---

## Getting help

If none of this covered it:

1. **Check the [changelog](../CHANGELOG.md)** in case the behaviour changed recently.
2. **Collect the useful things:** `~/.config/sdrtop/sdrtop.log`, your device and
   tuner type, sample rate, host OS and CPU, and what you did to trigger it.
3. **[Open an issue](https://github.com/musithang/sdrtop/issues)** with all of that. A log file and a
   reproduction turn a guess into a fix.

← [Back](README.md)
