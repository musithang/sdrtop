# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

# Makes a census recording safe to share: per device, only what the page
# draws and the method counts; every address replaced by d001, d002, ... in
# the order it first appears; the reference cut to its first clause; the
# radio by its name, without its serial number; no wall-clock time.
#
#   python3 -I anonymize.py [--every SECONDS] IN.json OUT.json
#
# --every keeps one poll each SECONDS (the first at or after each step), for
# a recording small enough to share; numbers are rounded to 5 decimals,
# finer than any sigma the census gives. The vendor a masked or
# registrant-form address names ("GREE ... #13", "Apple ..ee:ff") is kept as
# `vendor`: a company, not a person; the session number and the bytes are not.
#
# What is kept is listed, never what is dropped: a field monasd adds later
# stays out of a shared file until it is named here.
#
# The tokens are not a function of the address. A hash would be: a 48-bit
# address with a known vendor prefix can be found from its hash by trying
# them all. The mapping lives in this process and is never written.
import argparse, json, re

DEVICE_FIELDS = ("kind", "company", "company_id", "tx_power_dbm", "packets", "crc_failed",
                 "crc_pass_pct", "best_snr_db", "mean_snr_db", "crystal_offset_ppm",
                 "modulation_index", "first_seen_s", "last_seen_s")
TESTIMONY_FIELDS = ("stale", "feed_loss", "absent")

# A masked or registrant-form address: its vendor, then the session number
# or the last two bytes.
VENDOR = re.compile(r"^(.*?)(·\w+)?\s+(#\d+|#-|\.\.[0-9a-f]{2}:[0-9a-f]{2})$", re.I)
# Not vendors: an address kind, a run of address bytes, or an unlisted prefix
# shown as its bytes ("1C-2B-3D #12").
NOT_A_VENDOR = (re.compile(r"RPA|NRPA|static|public", re.I),
                re.compile(r".*([0-9a-f]{2}:){2}.*", re.I),
                re.compile(r"[0-9a-f]{2}(-[0-9a-f]{2}){2}", re.I))
# What follows a radio's name and names one unit.
SERIAL = re.compile(r"\s+serial\s")


def vendor_of(address):
    m = VENDOR.match(address or "")
    if not m or any(p.fullmatch(m.group(1)) for p in NOT_A_VENDOR):
        return None
    return m.group(1)


def rounded(v):
    if isinstance(v, float):
        return round(v, 5)
    if isinstance(v, dict):
        return {k: rounded(x) for k, x in v.items()}
    if isinstance(v, list):
        return [rounded(x) for x in v]
    return v


class Tokens:
    """d001, d002, ... in the order addresses first appear."""

    def __init__(self):
        self.seen = {}

    def __call__(self, address):
        return self.seen.setdefault(address, "d%03d" % (len(self.seen) + 1))


def sampled(polls, every):
    """The polls to keep, with their time from the first: all of them, or the
    first at or after each step of `every` seconds."""
    t0 = (polls[0].get("t") or 0) if polls else 0
    step = None
    for p in polls:
        t = (p.get("t") or 0) - t0
        if every:
            k = int(t // every)
            if k == step:
                continue
            step = k
        yield t, p


def device(d, token):
    kept = {"address": token(d.get("address"))}
    vendor = vendor_of(d.get("address"))
    if vendor:
        kept["vendor"] = vendor
    kept.update({k: rounded(d[k]) for k in DEVICE_FIELDS if k in d})
    return kept


def census(c, token):
    testimony = c.get("testimony") or {}
    return {"testimony": {k: testimony[k] for k in TESTIMONY_FIELDS if k in testimony},
            "devices": [device(d, token) for d in c.get("devices") or []]}


def anonymize(rec, every=0.0):
    token = Tokens()
    polls = [{"t": round(t, 3), "census": census(p.get("census") or {}, token)}
             for t, p in sampled(rec.get("polls") or [], every)]
    return {"reference": (rec.get("reference") or "not said").split(",")[0],
            "device": SERIAL.split(rec.get("device") or "")[0].strip() or None,
            "polls": polls}


def main():
    ap = argparse.ArgumentParser(description="Make a census recording safe to share.")
    ap.add_argument("--every", type=float, default=0.0, metavar="SECONDS",
                    help="keep one poll each SECONDS (default: every poll)")
    ap.add_argument("input", metavar="IN.json")
    ap.add_argument("output", metavar="OUT.json")
    args = ap.parse_args()
    if args.every < 0:
        ap.error("--every takes a number of seconds, 0 or more")
    with open(args.input) as f:
        out = anonymize(json.load(f), args.every)
    with open(args.output, "w") as f:
        json.dump(out, f, separators=(",", ":"))
    n = len({d["address"] for p in out["polls"] for d in p["census"]["devices"]})
    print(f"{len(out['polls'])} polls, {n} devices, written to {args.output}")


if __name__ == "__main__":
    main()
