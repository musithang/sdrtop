# Keys: Gain

← [Keyboard shortcuts](../keys.md)

---

## Gain

| Key | What it does |
|-----|-------------|
| `↑` / `↓` | Gain up or down: HackRF LNA (±8 dB) / RTL-SDR tuner (next table step) / SoapySDR the whole chain |
| `[` / `]` | VGA gain up or down by 2 dB (HackRF only) |
| `,` / `.` | Pick one gain stage for `↑` / `↓`, or step past the ends for the whole chain. Any layout |

On a **HackRF**, LNA (Low Noise Amplifier) is the first gain stage, how much you
amplify before the signal reaches the chip, and VGA (Variable Gain Amplifier) is
the second stage, fine-tuning the level further in. A good starting point: LNA 24,
VGA 30.

On an **RTL-SDR** there's a single tuner gain that steps through a fixed table of
values (the `↑`/`↓` keys walk it), and no VGA, so `[`/`]` simply do nothing.
Instead of a VGA you have tuner **AGC**, toggled with `a`.

On a device reached through [SoapySDR](../soapysdr.md),
`↑`/`↓` move the **whole chain**, and sdrtop decides where the gain goes: it
fills the front stage first, up to its ceiling, then the next one. That is the
arrangement with the best noise figure, and it is not the one most drivers pick
for you. Whether `a` exists at all still depends on the driver: if it reports no
automatic gain mode, the key is not offered and the panels leave the row out
rather than showing you an `OFF` you cannot change.

### Setting one stage at a time

`,` and `.` walk the gain stages your device reports, in its order and by its
names, from any layout. `↑` and `↓` then move **that stage alone**, by its own
step: 8 dB on a HackRF LNA, 2 dB on its VGA, one table entry on an RTL-SDR
tuner, and whatever the driver says everywhere else. Nothing is redistributed.
That works on a radio with three gain elements as well as on a HackRF, and it
is the only way to reach the third one.

"The whole chain" is a real stop on the ring rather than a thing you have to
remember. Keep pressing `.` past the last stage and the selection comes back
off, and `↑`/`↓` go back to being the ordinary gain keys. Until then it stays
picked, across layouts, and the footer says so: `[↑↓] VGA` and `[, .] stage VGA`
while the VGA is picked, `stage chain` when nothing is. A radio with one stage
has nothing to pick, and is not offered the keys.

The names are the ones your driver reports, never a table sdrtop keeps: a
radio that calls its stages `LNA`, `TIA` and `PGA` shows those three, and one
with no second stage shows no VGA.

Either way: if the spectrum is maxed out (everything near 0 dBFS), turn it down.
If it's all noise at the bottom, try turning it up.

---

← [Keyboard shortcuts](../keys.md)
