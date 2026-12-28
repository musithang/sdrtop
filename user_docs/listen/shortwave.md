# Shortwave: the Broadcasters

← [Listen](../listen.md)

---

The shortwave screen (Radio, then Shortwave) runs on the arrows alone. I
first gave the bands Page Up and Page Down, then remembered that the laptop
I listen on has neither, so the arrows got the job:

| Key | What it does |
|-----|-------------|
| `←` `→` | The next station down or up the band, heard or on the schedule, at the same width and mode |
| `↑` `↓` | The next band up or down, of those your ITU region has, in frequency order |
| `Shift+W` | The width: 9, 6 or 4 kHz |
| `Shift+S` | AM, or sync AM, which locks to the carrier and says how far off it is |
| `+` `-` | Volume |
| `0` | Mute, or not |
| `n` | Noise reduction on or off; on to begin with, `[NR]` in the title while it works |

Since the arrows walk the bands here, `↑` `↓` don't set the gain until you
pick a stage with `,` or `.`; then they set that stage, as everywhere else,
and the footer says which way they go at the moment. `Shift+W` and `Shift+S`
are shifted because a plain `w` still pauses the waterfall and a plain `s`
still asks for a sample rate. A new band starts on its strongest carrier,
or on a broadcast aimed at where you are when nothing is heard yet, and the
band you were on is kept in the config for next time
(`[shortwave]`, see [config](../config.md#the-whole-file)).

The mouse does the same without the keyboard: click a band's tile in BANDS
to go there, a row in STATIONS to listen on it, AM or SYNC in NOW, or one of
NOW's widths.

Sync AM also listens to both sidebands separately. They carry the same
programme in mirror image, so wherever one of them has more in it than the
other, that extra is a neighbour spilling over, and that side is left out
at that pitch. A station 5 kHz up, as loud as the one you want, goes from 6
dB under the programme to more than 30 under it; with nobody next door you
hear exactly what plain sync AM gave you, and in plain hiss very slightly
better. NOW says `lower side` or `upper side` when it is leaning on one. It
is the knob I used to turn by hand on a real receiver, except this one turns
for every pitch at once and does not get bored.

---

← [Listen](../listen.md)
