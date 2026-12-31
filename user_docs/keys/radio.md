# Keys: Pager, FT8, ADS-B and Castaway

← [Keyboard shortcuts](../keys.md)

---

## The pager

**On the pager** (Radio › Pagers › POCSAG) its buttons work the moment the
view is on screen, no focus needed, as a pager's do in the hand. On every
other view these keys go on doing what they do there:

| Key | On the pager |
|-----|--------|
| `←` `→` | The previous or next page; back on the newest, the display follows new pages again |
| `Enter` | Read on: the next screen of a long page, and the page counts as read |
| `m` | Text shown as its kind and length only, on the display, the list and the card at once |
| `u` | The shown page's address is your pager: only its pages, the NEW lamp for its unread. Again for every address |
| `b` | The display by day or by night |
| `l` | The display's colour: the theme's own, then green, amber, blue, grey and red, and round again |
| `c` | Empty the inbox. The session's count of pages received stays |

The display's light and colour are kept in the config's `[pager]` block.

---

## FT8

**On [FT8](../radio-ft8.md)** (Radio › Digital modes › FT8, and the [FT8
Lab](../radio-ft8-lab.md) under Lab) its keys work the moment the view
is on screen, no focus needed. Here `↑` `↓` choose a station rather than
step the gain; pick a gain stage with `,` `.` and they move that stage again
until you let it go (back to `chain`), which is how the first stage (the
HF+'s attenuator) is reached here. On every other view these keys go on
doing what they do there:

| Key | On FT8 |
|-----|--------|
| `↑` `↓` | Choose a station, down the list as it reads: the map rings it, the river and the list light it, the card shows it |
| `←` `→` | The next FT8 band down or up that this radio reaches: the one key here that tunes. Opening the view tunes nothing |
| `L` | World to the FT8 Lab and back, each to the view last left there, the chosen station kept |
| `z` | The map's range: the whole world on a logarithmic scale, then 1 500, 3 000 and 9 000 km to the edge. World only, as is `m` |
| `u` | Only the messages that name your call, or every one again. Needs your call under Options, Station |
| `c` | Forget what was heard: the decodes, the stations, the map |
| `m` | Focus the map: what it draws, [below](#ft8-map-focus-mode) |
| `o` | Write every decode the view still holds (the newest 500) to `ft8-YYYYMMDD-HHMMSS.csv`, beside the NET exports: what each said and what it measured, its place and distance where the sender said where it is, and the clock verdict its cycle was read with. Anything not heard is left blank |

---

## FT8 map focus mode

`m` on the FT8 view hands the map the keyboard. The arrows then move over
the map instead of down the list and across the bands, and the rest is about
what the map draws; the view's `z` `u` `c` keep working while it is focused,
and `Esc` leaves (and ends a zoom). The switches are kept in the config's
`[ft8]` block, so the map looks the same tomorrow.

Whatever a switch hides, the map's title says (`rays off`, `15 min`,
`40 m only`), so a sparse map is never mistaken for a quiet band. And the
station you chose is always drawn and named, whatever the switches say: a
choice you cannot see is not much of one. Off the edge of the map, it is an
arrow at the edge pointing its way, with its call and how far
(`→ VK3FTX 15 543 km`).

| Key | What it does |
|-----|--------------|
| `↑↓←→` | Choose the nearest station that way on the map, from the chosen one (or from you). Nothing that way, nothing moves, and the log says so. A station on the very spot of the chosen one is reached with the list's arrows, out of focus |
| `Enter` | Zoom on the chosen station: the map centred between you and it, just wide enough for both, the title saying on whom. Again, or `Esc`, or `z`, and you are home |
| `R` | The rays from you to this cycle's stations, on or off |
| `G` | The locator grid and the field names (on the 1 500 and 3 000 km ranges), on or off |
| `K` | The range rings and their distances, on or off |
| `L` | The sun: day, night and the grey line on the land, on or off |
| `N` | Names beside the dots: every station's, this cycle's only, or none |
| `T` | How far back the map reaches: this cycle, 15 minutes, an hour (the default), or the whole session |
| `B` | Only the stations last heard on the band you are on, or every band's. Useful after `←` `→`: the 20 m crowd otherwise stays on the map beside the 40 m one |
| `W` | The long way round to the chosen station, dashed: out from you the other way, across the rim (on the log scale the rim is the far side of the Earth), and in again from the opposite side. The card gives its bearing and length either way. The short path is not always the one that is open |

The title also names the **best DX**: the farthest station inside the time
window, and how far (`best DX VK3FTX 15 543 km`). Its name stays on the map
whatever `N` says, since bragging rights should be legible.

---

## The ADS-B sky

**On [the ADS-B sky](../radio-adsb.md)** (Radio › Aircraft › ADS-B) its keys work
the moment the view is on screen, no focus needed. As on FT8, `↑` `↓` choose
an aircraft rather than step the gain; pick a gain stage with `,` `.` and
they move that stage again until you let it go. On every other view these
keys go on doing what they do there:

| Key | On the ADS-B sky |
|-----|--------|
| `↑` `↓` | Choose an aircraft, down the passes' order: the sky and the map light it, the card shows it. The choice stays on the aircraft when the order changes |
| `←` `→` | Turn the sky 45° west or east; the panel's title says which way its middle faces |
| `z` | The map's range: 25, 50, 100, 150, 250 and 400 km to the edge, and round again. The footer shows the one in use |

---

## Castaway

**On [Castaway](../radio-castaway.md)** (Radio › Satellites › Iridium), on
any of its screens, no focus needed. `↑` `↓` choose a satellite rather than
step the gain; pick a gain stage with `,` `.` and they move that stage again
until you let it go. On every other view these keys go on doing what they do
there:

| Key | On Castaway |
|-----|--------|
| `↑` `↓` | Choose a satellite, down OVERHEAD's order: the sky lights it and dashes the way it will go. The choice stays on the satellite when the order changes |
| `Enter` | Follow that satellite on a screen of its own; `Enter` again goes back to the sky you came from. With none chosen, the highest one that is heard |
| `v` | The dome or the panorama: the same sky, two ways of laying it flat. Not on the satellite's screen, nor is `c` |
| `k` | Keep this sky in `castaway-sky-YYYYMMDD-HHMMSS.csv`, beside the NET exports. Your place is not in it |
| `c` | Compare with the sky you kept last. Again, the one before that, and after the oldest none. The footer says whether it is on |
| `u` | Make the place your station (Options, Station). It asks first, and only `y` is a yes |
| `0` | Forget everything heard and begin again, for when the radio has moved. It asks first too |

---

← [Keyboard shortcuts](../keys.md)
