# Troubleshooting: the Radio

← [Troubleshooting](../troubleshooting.md)

---

## The radio isn't found

### "No SDR device found"

sdrtop prints this and exits before the TUI starts. Whatever the radio libraries
said while it looked is in [the log](../troubleshooting.md#start-here-the-log-file), and the last line
of the message names the file.

1. **Check the cable and the port.** A surprising share of "dead" radios are dead
   cables. Try a different, short one, straight into the machine rather than
   through a hub.
2. **Check the kernel sees it at all:**
   ```sh
   lsusb
   ```
   You want a line naming your device: `Great Scott Gadgets HackRF One`, or for a
   dongle something like `Realtek Semiconductor Corp. RTL2838 DVB-T`. If nothing
   appears, the problem is below sdrtop, and no amount of software configuration
   will help.
3. **Check the runtime library.** Select `--device hackrf` or `--device rtlsdr`
   for a diagnostic naming the unavailable library. See below.
4. **Check device permissions.** See [Permission denied](#permission-denied).
5. **If something else already has it**, sdrtop enters observer mode rather than
   failing. See [Advanced Features](../advanced.md#observer-mode-when-another-app-owns-the-radio).

### A native backend's library is unavailable

```sh
sdrtop --device hackrf
sdrtop --device rtlsdr
```

Explicit selection reports the library and candidate filename that failed.
A missing-symbol error names the symbol too.
Errors include runtime package names.
HackRF errors also state the libhackrf 2023.01.1+ requirement.
Automatic discovery skips unavailable backends quietly.
An empty automatic device list reports cached native failures in its error hint.
Explicit native selection reports failures for that backend only.
Explicit tinySA or SoapySDR selection produces no native-library diagnostics.

1. **Install the selected runtime.** Use `sh install.sh --deps-only --hackrf`,
   `--rtlsdr`, `--airspy` or `--airspyhf`. Distribution package names are in
   [Installing sdrtop](../install.md#what-you-need).
2. **Check the filename and search path.** HackRF tries `libhackrf.so.0` and
   `libhackrf.so`. RTL-SDR tries `librtlsdr.so.0`, `librtlsdr.so.2` and
   `librtlsdr.so`. The Airspy R2 tries `libairspy.so.0` and `libairspy.so`. The HF+ Discovery
   tries `libairspyhf.so.0`, `libairspyhf.so.1` and `libairspyhf.so`.
   Custom installations need a loader search path such as
   `LD_LIBRARY_PATH`. Installing headers alone does not make a runtime loadable.
3. **Upgrade an incompatible library.** HackRF needs libhackrf 2023.01.1+
   with `hackrf_board_rev_read`, `hackrf_usb_api_version_read` and the other
   required symbols. Firmware metadata read errors remain optional.
4. **Restart sdrtop.** Load results are cached for the process.
   Loaded handles remain open until process exit.

### A SoapySDR device doesn't appear

Everything else on this page assumes a radio sdrtop drives itself (a HackRF, an
RTL-SDR, an Airspy R2 or an HF+ Discovery). If you are here for an Airspy Mini, an RSP, a
Pluto or anything else reached through
[SoapySDR](../soapysdr.md), the ladder is different and
it is short.

1. **Ask SoapySDR first.**
   ```sh
   SoapySDRUtil --find
   ```
   If your radio is not in that list, sdrtop has no chance and the problem is not
   in sdrtop. You are missing the driver module: `soapysdr-module-airspy`,
   `soapysdr-module-sdrplay`, and so on, or `soapysdr-module-all` if you would
   rather not think about it. On a Mac they are Homebrew formulae of their
   own: `brew install soapyrtlsdr`, `brew install soapyhackrf`.
2. **Check sdrtop loaded the library at all.** In
   `~/.config/sdrtop/sdrtop.log`, a line starting `SoapySDR:` means it tried and
   declined, and it says why. The likely one is an ABI mismatch: sdrtop reads
   SoapySDR **0.8** and **0.9** (whose C functions are 0.8's, checked against
   both releases' headers), and it refuses anything else rather than calling
   into a library whose functions have a different shape. That refusal is
   not caution, it is the difference between "no devices" and a crash.
3. **On a Mac, `symbol not found in flat namespace`.** If the log or the
   screen after quitting shows that for `_rtlsdr_...` or `_hackrf_...` while
   `SoapySDRUtil --find` sees the radio fine, your build is older than the fix:
   it opened librtlsdr and libhackrf in a way Homebrew's SoapyRTLSDR and
   SoapyHackRF modules could not see, so those modules never loaded. Update,
   and check [which build you are running](install.md#which-build-am-i-actually-running).
4. **Your sound card is not a bug.** If `SoapySDRUtil --find` lists
   `driver = audio`, that is `soapysdr-module-audio` doing its job. sdrtop skips
   it by default. If you actually want it, `--device soapy=driver=audio`.
5. **Your HackRF, RTL-SDR, Airspy R2 or HF+ Discovery appears once, not
   twice.** Deliberate: the native backend wins. `--device soapy` forces the
   other path (an HF+ is refused there, its driver delivers `CF32`). An Airspy
   Mini stays on the SoapySDR path; see [Airspy R2](../airspy-r2.md).
6. **Is the radio on another machine?** That is SoapyRemote, and it has its own
   short checklist in
   [Supported hardware](../soapysdr.md#a-radio-on-another-machine-soapyremote).
7. **Still nothing?** Please [open an issue](https://github.com/musithang/sdrtop/issues) with the full
   `SoapySDRUtil --find` output and anything in the log starting `SoapySDR:`.
   That backend was written from the API rather than from owning the hardware, so
   your report is not a nuisance, it is the test.

### Permission denied

Almost always missing udev rules. The easy fix is to install your distribution's
package for the device, which ships the rules:

```sh
sudo pacman -S hackrf rtl-sdr        # Arch
sudo apt install hackrf rtl-sdr      # Debian / Ubuntu
sudo dnf install hackrf rtl-sdr      # Fedora
```

If you need to write a rule by hand, take the vendor and product IDs from your own
`lsusb` output rather than from a web page, since they vary by revision and clone.
For a line reading `Bus 001 Device 005: ID 0bda:2838 …`, the rule is:

```sh
# /etc/udev/rules.d/99-sdr.rules
SUBSYSTEM=="usb", ATTRS{idVendor}=="0bda", ATTRS{idProduct}=="2838", MODE="0666", GROUP="plugdev"
```

Then reload and replug:

```sh
sudo udevadm control --reload-rules
sudo udevadm trigger
```

Check you're in the group the rule names:

```sh
groups $USER | grep -q plugdev || sudo usermod -aG plugdev $USER
```

A group change needs a full logout to take effect, not just a new shell.

---

## RTL-SDR specifics

### The kernel stole your dongle

This is the most common RTL-SDR problem on Linux, and it looks exactly like a
broken device. An RTL2832-based dongle is, as far as Linux is concerned, a DVB-T
television tuner, so the kernel loads its TV driver and claims the hardware before
any SDR software gets a chance.

Symptom: the dongle shows up in `lsusb`, and `rtl_test` says "usb_claim_interface
error -6" or "Failed to open rtlsdr device".

Not this one: in observer mode the log can carry librtlsdr's "Kernel driver is
active, or device is claimed by second instance of librtlsdr" with this same
advice, on a Mac too. That is SoapySDR asking for a dongle another app is
holding while sdrtop looks for radios, and the other app is the answer, not the
kernel.

Fix: tell the kernel not to load that driver.

```sh
# /etc/modprobe.d/blacklist-rtl.conf
blacklist dvb_usb_rtl28xxu
blacklist rtl2832
blacklist rtl2830
blacklist rtl8xxxu
```

Then unload it for this session and replug the dongle:

```sh
sudo modprobe -r dvb_usb_rtl28xxu
```

If `modprobe -r` complains the module is in use, unplug the dongle first.

### Confirm the dongle works at all

Before blaming sdrtop, check the dongle against the reference tool:

```sh
rtl_test -t
```

That prints the tuner type (R820T, R828D, E4000) and the supported gain values. If
`rtl_test` can't open it either, the problem isn't sdrtop.

### Clones behave differently

The RTL clone market is a zoo, and no single person owns all of it. Different
tuners have different gain tables, different frequency ranges and different
quirks. If yours behaves oddly in a way `rtl_test` doesn't explain,
[open an issue](https://github.com/musithang/sdrtop/issues) with the tuner type and what you saw.

---

← [Troubleshooting](../troubleshooting.md)
