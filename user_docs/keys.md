# Keyboard Shortcuts

← [Back](README.md)

These pages are the complete key reference. Every key sdrtop responds to is in
one of them, and nowhere else, so there is only ever one version to be wrong.
This one has the keys that work everywhere. They used to all be on this page,
which was complete, correct, and about as pleasant to search as a phone book.

| You are... | Go to |
|---|---|
| anywhere at all | [General](#general), further down this page |
| in the menu, in Options, or typing a number | [The menu](keys/menu.md) |
| setting the gain | [Gain](keys/gain.md) |
| on the spectrum, the waterfall or the Command Rail | [Spectrum and waterfall](keys/spectrum.md) |
| at a lab bench | [Lab panels](keys/lab.md) |
| under Bluetooth or Wi-Fi | [NET](keys/net.md) |
| on the pager, FT8, the ADS-B sky or Castaway | [Pager, FT8, ADS-B and Castaway](keys/radio.md) |
| listening to something | [Listen](listen.md), where each screen has its keys on its own page |

---

**Capitals work everywhere.** Every key below is listed the way the footer shows
it, and `C` and `c` do the same thing. You never have to think about whether Shift
is down. The one place case still matters is when you are *typing* something, like
a marker name, where what you press is what you get.

---

## General

| Key | What it does |
|-----|-------------|
| `Space` | Start or stop receiving |
| `f` | Type a new center frequency (in MHz) |
| `s` | Type a new sample rate (HackRF 2–20 MHz · RTL-SDR 0.9–3.2 MHz); on a radio with a fixed list of rates (the Airspys) `←` `→` step through it |
| `r` | Reset all settings to defaults |
| `a` | Toggle the front end boost: RF amplifier (HackRF) / tuner AGC (RTL-SDR). Absent on a device that reports neither |
| `w` | Pause or resume the waterfall |
| `h` | Freeze the spectrum (hold the current frame behind the live one) |
| a letter | Focus the panel whose title highlights it. `e` `l` `c` `i` `d` `t` `v` `x` `m` `n` `g` `b`, under Bluetooth `k` `j` `z` `u` `e` `v` `b` `c`, and on FT8 `m` (the map), all listed [below](#focus-modes) |
| `y` | On a standard station (WWV at 2.5, 5, 10, 15 or 20 MHz): measure our own oscillator's error and take it out of every offset in the app. See [what an offset is worth](net-trust.md#what-an-offset-is-worth) |
| `1` to `9` | The nth view **of the group you are in** |
| `p` | Next view in the same group, wrapping at the end |
| `Esc` | Leave panel focus, or open the menu when nothing is focused |
| `Tab` | Show or hide the footer bar |
| `q` | Quit and save settings |
| `Ctrl+R` | Record the raw IQ stream to a SigMF file pair, or stop ([recording](recording.md)) |
| `Ctrl+O` | On a screen that takes the mouse, let it go so you can select text, and take it back ([the mouse](#the-mouse)) |

`q` **saves**. Quitting is how your frequency, gains, markers and sweep band
persist to the [config file](config.md); `Ctrl+C` exits without saving anything.
Closing the terminal counts as `Ctrl+C`: the radio is stopped, nothing is saved.

`p` stays inside the group. It used to walk every preset in the app in
alphabetical order, which meant leaving the benches for a compact view halfway
through and no way to predict what came next. Cycling through the Receiver
benches is a thing you might actually want to do.

`Esc` steps out one level at a time: out of a focused panel first, and only then
into the menu. So a focused panel is never one keystroke away from a full screen
you did not ask for.

If something goes wrong and the screen tells you nothing, look in
`~/.config/sdrtop/sdrtop.log`. sdrtop redirects its own error output there for the
whole session, because the alternate screen has no room for a stack trace. See
[Troubleshooting](troubleshooting.md).

---

## Focus modes

A **focus mode** hands one panel the keyboard. Most panels have measurements to
show and nothing to press, but the ones that do have their own controls announce
it with a **highlighted letter in the panel title**: the **I** in "**I**Q
Diagnostics", the **D** in "RF **D**iagnostics". Press that letter to enter.

While a panel is focused its border lights up, the footer lists exactly the keys
that panel adds, and `Esc` leaves.

Leaving puts the panel back the way it was before the first key: a cursor, a
selection, a history scrolled back or a time scrubbed away all go, so nothing
is left hanging on a panel you have stopped steering. What you *chose* stays: a
filter, a hold, a sort, a zoom. The one selection that survives is the
Census's, and only long enough to travel: switch to the Advertising view and the list
arrives filtered to the device you had picked. Switching to a layout that does
not show the focused panel leaves its focus the same way. Anything the focused panel does not claim falls
straight through to the general keys above, so you can still change gain, retune,
or switch presets without leaving focus first.

The focus key only works when the panel is actually on screen. If you press one
and nothing happens, the panel it belongs to isn't in the current preset.

---

## The mouse

The Tuning desk (`1` in its group) takes the mouse. Click the spectrum or the
waterfall and the radio tunes to the frequency under the pointer, snapped to
the step, so you land on 145.500 MHz and not on 145.49731. The wheel over
either one steps the tuning, exactly as `←` and `→` do in their focus modes.
Everything else on that screen ignores the mouse for now.

The [ADS-B sky](radio-adsb.md) takes it too: click an aircraft on the sky
or the map, or its lane under the sky, and it is the chosen one.

A screen with nothing to click leaves the mouse to your terminal, so selecting
text works the way it always did. On a screen that takes it, `Ctrl+O` lets it
go for the same reason, and `Ctrl+O` again takes it back. Most terminals also let you select
with `Shift` held down while an app has the mouse, if you'd rather not let go
at all.

---

## Tips

- If you forget a key, `Esc` and then `Tab` to **Keys** shows the whole general
  list without leaving the app. It is generated from the same table the app
  dispatches on, so it cannot drift out of date the way the old `?` overlay did.
- Gain settings, frequency, markers, sweep band, trace style and waterfall palette
  are all saved when you quit with `q`. You can also edit them directly in the
  [config file](config.md).
- No key does anything irreversible. The worst outcome of pressing an unfamiliar
  one is that you learn something.
