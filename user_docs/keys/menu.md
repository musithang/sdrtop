# Keys: the Menu

← [Keyboard shortcuts](../keys.md)

---

`Esc` opens the menu. It is also the first thing you see when sdrtop starts.

A row of tiles along the top (Resume, Radio, Lab, Options, Keys, Quit) and,
under Radio and Lab, a tree opened a column at a time. What each part shows is
in [What You See on Screen](../screens.md#the-menu).

| Where | Key | Does |
|-------|-----|------|
| tiles | `←` `→` | Choose a tile; what is under it follows at once |
| tiles | `↓` `Enter` | Into the tree. On Resume, `Enter` goes back to the view you left |
| anywhere | `R` `L` `O` `K` `Q` | That tile: Radio, Lab, Options, Keys, Quit (`Enter` on Quit quits) |
| tree | `↑` `↓` | Move in the column, skipping its headings |
| tree | `→` `Enter` | Open: the next column, or the view |
| tree | `←` | Back a column; from the first, up to the tiles |
| tree | `1` to `9` | Open the view with that number in the group the cursor is in |
| anywhere | `Tab` | Between the tiles and what is under them |
| anywhere | `Esc` | Close the menu and go back to what you were looking at |
| anywhere | `q` | Quit and save |

A view your radio cannot open is listed greyed, with the reason on the card,
and `Enter` and its number do nothing there.

After the first run the menu opens with **Resume** in front, standing on the
view you quit from, so the first `Enter` of a session puts you straight back.

In **Options**, `Up` / `Down` selects a device setting, and `Up` from the
first one goes back to the tiles.
`Left` / `Right` cycles all advertised choices, including `auto` when available.
`Enter` cycles discrete settings or opens number entry when the footer shows `Enter number`.
Type an integer within the displayed range.
Some devices advertise only specific integers within that range.
An unavailable value shows the closest advertised integer without applying it.
`Backspace` removes a character.
`Enter` applies an advertised value.
`Esc` cancels entry without changing the device.
The accepted value stays visible until the device finishes applying the change.

Below the radio's settings sit yours, under **Station**: latitude, longitude
and callsign. `Down` carries on into them, `Enter` opens the value for
typing, `Enter` again keeps it, and `Esc` leaves it as it was. A latitude of
95, or a longitude that is not a number, is refused on the spot with the
reason, and the old value stays. An empty value clears the setting. The
locator is worked out from the two coordinates; there is nothing to type
there, and nothing to get wrong. They are saved with the rest of the config
when you quit ([`[station]`](../config.md#the-whole-file)).

Under that is **Display**, with one row so far: **Pictures**, `off`, `sixel` or
`kitty`, which draws the plots, maps and waterfalls [in pixels](../advanced.md#pictures-in-pixels).
`Left`, `Right` and `Enter` go round the ones your terminal can draw. Where it
can draw none, the row is dim and says why.

**Numbers belong to a group.** `2` is Gain & noise inside Receiver and Full
spectrum inside Spectrum, and each group starts again at `1`. This is what keeps
the keyboard small: nine keys a group, instead of one long row of numbers you
have to memorise.

Because a bare number is ambiguous on its own, this guide writes them as
**group then number**:

| Written | Means |
|---------|-------|
| `Receiver 2` | Gain & noise, the RF bench: `2` while you are in Receiver |
| `Sweep 1` | Band sweep |
| `Compact 3` | Gain chain, the gain field view |

On screen you never have to do that translation: the menu shows the number beside
each view, and the footer shows the numbers for the group you are in.

---

## Typing: frequency, sample rate, marker names

Three keys put sdrtop into a text-entry mode: `f` (frequency in MHz), `s` (sample
rate in MHz) and `m` in spectrum focus (marker name). While you're typing, keys
are letters rather than commands, and **this is the one place capitals mean what
they say**. `Enter` confirms, `Esc` cancels. On a radio that offers only a list
of rates, `s` shows the list, and `←` `→` (or `↑` `↓`) step through it.

A marker name left empty gets an automatic label like `[1]`. Input formats and
examples are in [Advanced Features](../advanced.md).

---

← [Keyboard shortcuts](../keys.md)
