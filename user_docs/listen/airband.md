# Airband: the Tower and Its Neighbours

← [Listen](../listen.md)

---

The airband screen (Radio, then Aviation) watches an airport's frequencies
all at once: tower, ground, clearance, approach, the ATIS, and 121.500 for
when it goes wrong. The frequencies come from
[OurAirports](https://ourairports.com/), the airport is the nearest to
your position (`[station]`) that has a controller on the radio, unless you
pick another, and the sound follows whoever talks, then waits 5 s for the
reply, because a call without its answer is half a sentence. The ATIS is a
recorded loop on its own frequency; it is kept but never followed, or the
screen would read you the weather every time the tower went quiet.

DESK offers the airports within 250 km in a sensible order rather than a
strictly geographic one: those with a tower, approach or area control
first, then those with only a flight information service, then the grass
strips with a common frequency, each group nearest first. Closed fields
are not offered at all; OurAirports keeps them, and I can confirm that
nobody answers on them. DESK's title says how many airports lie in the
circle. Without this, my own list was eight grass strips long and Budapest
Approach never made it.

| Key | What it does |
|-----|-------------|
| `←` `→` | The airport's next frequency down or up the desk, locked there |
| `↑` `↓` | The next or previous airport in DESK's order |
| `Shift+R` | Play the last over back; again for the one before it |
| `Esc` | During a playback, back to live; otherwise the menu, as ever |
| `Shift+F` | Follow: the sound goes to whoever talks |
| `l` | Lock: the sound stays on this frequency |
| `Shift+X` | Never follow the frequency you listen to, or follow it again |
| `z` | TALK's span: 2, 10 or 30 minutes |
| `Enter` | Watch the airport again, with the radio moved back over its frequencies |
| `f` | Type a frequency of your own (`122.975`): added to the airport's, listened to, locked |
| `Shift+Del` | Take your own frequency off again |
| `+` `-` | Volume |
| `0` | Mute, or not |
| `n` | Noise reduction on or off; on to begin with, `[NR]` in the title while it works |

Every over of the session is kept, so the "say again" you missed is one
`Shift+R` away. They are kept in memory only, at most 512 MB of them (some
seventy hours of a busy tower, which is more air traffic than anyone
should listen to in one sitting), the oldest going first, and none of it
is ever written to disk: quit, and they are gone. While one plays, live
goes on underneath; NOW says what you missed meanwhile, and `Esc` takes
you back. `Shift+R` and `Shift+X` are shifted because a plain `r` still
resets everything, and I would rather not find out what that does to a
landing.

OurAirports is kept by volunteers, and it is sometimes behind the real
world: it still had Budapest Approach on 129.700 when the Hungarian AIP had
long moved it to 122.975. So `f` here does not tune the radio away from
the airport, as it does elsewhere; the frequency you type joins the
airport's as your own. It gets a lane in TALK, a tile in DESK and its
overs are kept like any other; NOW says `own frequency` in its title and
`CUSTOM` where the role would be, so you never mistake your guess for
OurAirports' list. The radio is placed to hold it first and as many of the
airport's frequencies around it as fit. There is one own frequency at a
time: a second `f` replaces it, `Shift+Del` takes it off, and choosing
another airport drops it. It is not saved; the fix belongs in OurAirports,
where everyone gets it. A frequency off the airband (118 to 137 MHz) is
refused, with the reason in the log. The 8.33 kHz names work as you would
type them: `118.035` is the channel on 118.0333 MHz.

The radio can only hear so wide. When an airport's frequencies spread
further than its window, sdrtop places the window over the most important
ones and names the rest on a row of their own (`not watched, outside the
radio's window`), never drawing them as quiet. If the radio is moved off
the desk, `Enter` brings it back.

The mouse: click a frequency's tile in DESK or its lane in TALK to listen
there, locked; right-click a lane to skip it; click an over in TALK or a
row in OVERS to hear it again; click an airport in DESK to watch it; click
FOLLOW or LOCK in NOW. The airport you picked is kept in the config for
next time (`[airband]`, see [config](../config.md#the-whole-file)).

A word before you start: in many countries it is legal to own the radio
and not legal to listen to air traffic, let alone keep or pass on what you
heard. Find out where you are. sdrtop keeps nothing past the session, and
you shouldn't either.

---

← [Listen](../listen.md)
