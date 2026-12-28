# Keys: Spectrum and Waterfall

← [Keyboard shortcuts](../keys.md)

---

Three panels, each with keys of its own once it has the
[focus](../keys.md#focus-modes).

## Spectrum focus mode

Press `e`.

| Key | What it does |
|-----|-------------|
| `←` / `→` | Tune the center frequency by one step |
| `[` / `]` | Change the tuning step size (1 kHz, 5, 10, 25, 100, 500 kHz, 1, 5, 10 MHz) |
| `↑` / `↓` | Zoom the dBFS axis (expand or compress the signal range shown) |
| `+` / `-` | Frequency zoom, magnifying the centre of the band (`=` also zooms in) |
| `j` / `k` | Move the cursor left or right across the spectrum |
| `m` | Place a named marker at the cursor position |
| `b` | Cycle channel bandwidth on the nearest marker |
| `d` | Cycle the trace style: braille → fill → scatter |
| `h` | Hold / unhold the spectrum frame (freeze a ghost behind the live signal) |
| `Esc` | Exit focus mode |

**Channel bandwidths** on `b`: 6.25, 12.5, 25, 50, 100, 200, 500 kHz, then none.
The cursor has to be near a marker (within four tuning steps) for it to land.

**Frequency zoom is shared.** In the presets where the spectrum and waterfall are
bonded into one instrument, `+` / `-` narrow both together, because they are
drawn against a single frequency ruler. Zooming only one half would be lying about
the other.

The trace style on `d` is saved to your config, so the look you pick is the look
you get next launch.

---

## Waterfall focus mode

Press `l`.

| Key | What it does |
|-----|-------------|
| `↑` / `↓` | Adjust the color scale (show faint or strong signals in more detail) |
| `[` / `]` | Frame averaging: combine multiple frames per row for a longer time window |
| `+` / `-` | Frequency zoom, magnifying the centre of the band (`=` also zooms in) |
| `p` | Cycle the color palette: classic → amber → ice → phosphor |
| `m` | Place or remove a frequency cursor |
| `←` / `→` | Move the cursor frequency when one is placed |
| `j` / `k` | Scroll back and forth through waterfall history |
| `Esc` | Exit focus mode |

`classic` follows whatever [theme](../themes.md) you're running; the other three are
fixed gradients that ignore it. Like the spectrum's trace style, your choice is
saved to the config.

---

## Command Rail focus mode

Press `c` to drive the Command Rail, the instrument rail in the default
`Spectrum 1` layout.

| Key | What it does |
|-----|-------------|
| `←` / `→` | Tune the center frequency by one step (auto-switches the mode strip to Hunt) |
| `1` / `2` / `3` | Jump to recall slot 1, 2 or 3 |
| `M` | Save the current tuning to the next recall slot |
| `Tab` | Cycle the HUNT · MONITOR · BENCH mode manually (otherwise it auto-follows your actions) |
| `L` | Toggle the full-log overlay |
| `Esc` | Close the log overlay if open, otherwise exit focus mode |

**While the rail is focused, `1` `2` `3` are recall slots and not layouts.** A
focused panel is offered every key first, and the rail claims those three. The
rest of the digits fall through as usual, so `4` and `5` still switch layout from
inside rail focus. `Esc` gives the digits back.

---

← [Keyboard shortcuts](../keys.md)
