# Keys: Bluetooth and Wi-Fi

← [Keyboard shortcuts](../keys.md)

---

## With nothing in focus

**Under Bluetooth and Wi-Fi** three letters and the side arrows mean
something of their own, and do nothing outside them, so they never get in
the way of the same key elsewhere:

| Key | Under Bluetooth and Wi-Fi |
|-----|--------|
| `m` | Survey the band, or lock where you are ([survey or lock](../net-reading.md#survey-or-lock-m)) |
| `i` | Show addresses in full, by vendor and kind, or masked ([addresses](../net-reading.md#addresses-i)) |
| `o` | Write the band, the census, the BLE packets, their error curve and the classic hits to files ([taking the data away](../net-export.md)); on FT8, the decodes |
| `←` `→` | Locked: the previous or next place this view listens. On Advertising and Census, advertising channel 37, 38, 39 and round again; under Wi-Fi, the next Wi-Fi channel, 1 to 13; elsewhere one block of the band along ([stepping](../net-reading.md#stepping-while-locked)) |

**On Paths** (Lab › Wi-Fi › 2.4 GHz › Room) two more, with no focus needed:

| Key | On Paths |
|-----|--------|
| `n` | Follow the next router that beacons in 802.11b here, and round again |
| `k` | Keep a new picture of the path to hold it against. It takes 5 seconds, and the map starts anew |

---

## NET panel focus modes

A focus letter belongs to its group: `v` is Hardware Vitals on USB & timing
and a packet list in Low Energy and Classic (BLE's, and one classic
piconet's),
and no layout shows two of them. The
alphabet has twenty-six letters and sdrtop has rather more panels than that,
so they share, carefully. What
each panel's numbers mean is on [the NET page](../net.md).

| Key | Panel | Where it lives | What it adds |
|-----|-------|----------------|--------------|
| `k` | Band Capability | `Overview 1` | `K` time the tuning call |
| `j` | Band Occupancy | `Overview 2` | `←→` move the cursor 1 MHz · `B` cursor to the busiest cell · `L` lock the receiver here |
| `z` | Coexistence | `Overview 2` | `↓` back in time: the profile shows that moment · `↑` forward in time · `N` back to now |
| `e` | Frames | `Channel 2` (Wi-Fi) | `↑↓` select a frame of the capture, stopping it · `H` stop the captures, or run them · `End` run, on the trigger frame · `z` the river's zoom: 1 ms, 40 µs or 4 µs a cell · `t` the trigger: any frame, a format, another channel's, unreadable · `+ -` the holdoff: 0.5, 1, 2 or 5 s · `d` the card: the selected frame, or the decode account · `Enter` the selected frame in place of the list, where the card has no room |
| `u` | Survey | `Channel 1` (Wi-Fi) | `←→` select a channel · `L` lock the radio on it · `C` start the survey again |
| `u` | Band Census | `Low Energy 1` | `↑↓` select · `S` sort by the next column · `R` reverse · `T` trust as frequency reference, or let it go |
| `e` | Connection | `Low Energy 3` | `↑↓` scroll the events · `End` back to the newest · `← →` the previous or next connection |
| `v` | BLE Advertising | `Low Energy 2` | `↑↓` select a packet · `Enter` only this address, or all again; on a CONNECT_IND, its connection, the radio locked there · `t` only CONNECT, SCAN or ADV, or every kind · `H` hold the list, or let it run |
| `v` | LE Coded Advertising | `Long range 1` | `↑↓` select a packet · `H` hold the list, or let it run |
| `b` | Classic Bluetooth Hops | `Classic 1` | `↑↓` select a piconet · `+ -` zoom in time · `← →` back and forward in time · `End` back to now |
| `c` | Piconets | `Classic 1` | `↑↓` select a piconet · `Enter` packet by packet, on Classic 2 · `S` sort by the next column · `R` reverse |
| `c` | Bench | `Classic 3` | `← →` the previous or next piconet |
| `v` | Packets | `Classic 2` | `↑↓` scroll, holding the list at its newest · `H` hold the list, or let it run · `End` back to live · `l` the LMP messages only, or every packet · `← →` the previous or next piconet |

`T` in the Census asks how far the trusted device's crystal can be off, in
ppm, as text you type; `Enter` confirms and `Esc` cancels. This table is
checked against the panels themselves by a test, so it cannot quietly fall
behind them; the menu's **Keys** pane lists the same thing for the group
you are in.

---

← [Keyboard shortcuts](../keys.md)
