# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

# Records what the ionosphere page reads, for MINUTES: monasd's doppler rows
# for every carrier and the differential, newer ones only, every 2 s. What
# it writes plays back as http://127.0.0.1:7380/?fixture=OUT.json.
#
#   python3 -I capture.py OUT.json MINUTES [--at JN97 [--city NAME]] [--port 7373]
#
# --at is the receiver's Maidenhead locator, kept to its first four
# characters (a square of about 150 by 110 km), so the page can draw the
# paths and the sun over them; --city is the name the page writes beside it.
# Each row keeps only the ±6 Hz the page draws, to a tenth of a dB. If the
# carriers are changed while it records, it stops there: a recording holds
# one set. What was captured is written however the capture ends: at its
# time, at Ctrl-C, or at an error.
import argparse, json, re, sys, time, urllib.request

# What follows a radio's name and names one unit.
SERIAL = re.compile(r"\s+serial\s")
LOCATOR = re.compile(r"^[A-R]{2}[0-9]{2}([A-X]{2})?$", re.I)
KEEP_HZ = 6.0


def ask(api, route):
    with urllib.request.urlopen(api + route, timeout=5) as r:
        return json.loads(r.read())


def arguments():
    ap = argparse.ArgumentParser(description="Record monasd's doppler rows for the ionosphere page.")
    ap.add_argument("out", metavar="OUT.json")
    ap.add_argument("minutes", type=float, metavar="MINUTES")
    ap.add_argument("--at", help="your Maidenhead locator, e.g. JN97 (kept to four characters)")
    ap.add_argument("--city", help="the name written beside it on the page")
    ap.add_argument("--port", type=int, default=7373, help="where monasd answers (default 7373)")
    args = ap.parse_args()
    if args.at and not LOCATOR.match(args.at):
        ap.error(f"{args.at} is not a Maidenhead locator (two letters A-R, two digits, like JN97)")
    return args


def trim(row):
    """The row with only the bins within ±KEEP_HZ, to a tenth of a dB."""
    start, step = row["start_hz"], row["bin_hz"]
    i0 = max(0, round((-KEEP_HZ - start) / step))
    i1 = min(len(row["bins_db"]), round((KEEP_HZ - start) / step))
    row = dict(row)
    row["bins_db"] = [None if v is None else round(v, 1) for v in row["bins_db"][i0:i1]]
    row["start_hz"] = round(start + i0 * step, 6)
    return row


def record(api, minutes, rec):
    """Asks for rows newer than the last every 2 s into `rec` until the time
    is up or the carriers change. An answer that is missing is skipped."""
    start, since, carriers = time.monotonic(), 0, None
    while time.monotonic() - start < minutes * 60:
        t = time.monotonic()
        try:
            d = ask(api, f"/v1/doppler?since={since}")
        except (OSError, ValueError) as e:
            print("skipped a poll:", e, file=sys.stderr)
            time.sleep(2)
            continue
        hzs = [c["hz"] for c in d["carriers"]]
        if carriers is None:
            carriers = hzs
            rec["carriers"] = [{k: c.get(k) for k in ("hz", "span_hz", "resolution_hz", "refused", "discarded")} for c in d["carriers"]]
        elif hzs != carriers:
            print("the carriers changed: the recording stops here", file=sys.stderr)
            return
        if since and d.get("missed"):
            rec["missed"] += d["missed"]
            print(f"monasd let {d['missed']} windows go before they were asked for", file=sys.stderr)
        for i, c in enumerate(d["carriers"]):
            for r in c["rows"]:
                rec["rows"].append({"carrier": i, **trim(r)})
                since = max(since, r["seq"])
        rec["differential"].extend(d.get("differential") or [])
        n = sum(1 for r in rec["rows"] if r["carrier"] == 0)
        if n and n % 120 == 0:
            print(f"{n} windows, {n * 5 / 60:.0f} min so far", file=sys.stderr)
        time.sleep(max(0.0, 2.0 - (time.monotonic() - t)))


def main():
    args = arguments()
    api = f"http://127.0.0.1:{args.port}"
    # Where it will write, tried before a minute is spent.
    try:
        open(args.out, "w").close()
    except OSError as e:
        sys.exit(f"cannot write {args.out}: {e.strerror}")
    try:
        provenance = ask(api, "/v1/provenance")
    except (OSError, ValueError):
        sys.exit(f"monasd is not answering at {api}. Start it first: python3 -I server.py --live, in this folder.")
    # The radio by its name only: its serial number names one unit.
    device = SERIAL.split(provenance.get("device") or "")[0].strip() or "a radio"
    rec = {"relative_to": None, "carriers": [], "rows": [], "differential": [], "missed": 0,
           "receiver": {"locator": args.at[:4].upper(), "city": args.city} if args.at else None, "kept_hz": KEEP_HZ}
    began = time.gmtime()
    try:
        record(api, args.minutes, rec)
    except KeyboardInterrupt:
        print("stopped early", file=sys.stderr)
    finally:
        rec["relative_to"] = ("each carrier's nominal frequency as received through our oscillator, "
                              "whose error is in every carrier's rows and cancels only in the differential")
        rec["recorded"] = (time.strftime("%Y-%m-%d %H:%M", began) + time.strftime("-%H:%M UTC", time.gmtime())
                           + f", {device}")
        with open(args.out, "w") as f:
            json.dump(rec, f, separators=(",", ":"))
        n = sum(1 for r in rec["rows"] if r["carrier"] == 0)
        print(f"{n} windows written to {args.out}: open http://127.0.0.1:7380/?fixture={args.out}")


if __name__ == "__main__":
    main()
