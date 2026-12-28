# Sweep · *Band sweep (`Sweep 1`)*

← [The Lab presets](../lab.md)

---

Your radio sees only as much spectrum at once as the sample rate covers, ±10 MHz
at 20 Msps on a HackRF and rather less on an RTL-SDR. **Band sweep** maps a wider
band by retuning across it: at each step it measures briefly, records the peak and
mean level, then moves on, stitching the results into one curve with frequency on
the x-axis. Known bands are labelled from the band plan, and the cursor reads out
the level and band at any point.

Because a full cycle takes a couple of seconds, sweep is for *finding* a signal,
not watching it. Once you spot one, focus the panel with `g` and press `Enter` to
tune straight to the cursor frequency in normal RX.

While focused, `S` and `E` set the start and end frequency live, `+` and `-`
adjust the dwell, and `M` switches the curve between peak and mean. Peak finds
brief transmissions that a mean would average away; mean gives a stabler picture
of what is continuously present. The band and dwell also live in the config, see
[Configuration](../config.md#sweep-scanner).

**Signal Metrics** *(focus `n`)* sits alongside with a compact read-out for
wherever the radio is actually parked: peak-to-noise, channel power, noise floor
and occupied bandwidth. `C` logs a snapshot. It's the same family of numbers as
the signal bench, sized to fit next to a scan.

`micro_sweep` (`Sweep 2`) gives the same scan as a compact field list.

---

← [The Lab presets](../lab.md)
