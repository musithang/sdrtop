# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

# Records what the quartz page reads, once a second, for MINUTES: monasd's
# census of Bluetooth LE transmitters, and the reference its offsets are
# measured against. The output is raw (addresses as monasd shows them): run
# anonymize.py on it before it goes anywhere.
#
#   python3 -I capture.py OUT.json MINUTES [PORT]      (PORT 7373 when left out)
#
# What was captured is written however the capture ends: at its time, at
# Ctrl-C, or at an error, so a long capture is never lost at its last minute.
import argparse, json, re, sys, time, urllib.request

# What follows a radio's name and names one unit.
SERIAL = re.compile(r"\s+serial\s")


def ask(api, route):
    with urllib.request.urlopen(api + route, timeout=5) as r:
        return json.loads(r.read())


def arguments():
    ap = argparse.ArgumentParser(description="Record monasd's census for the quartz page.")
    ap.add_argument("out", metavar="OUT.json")
    ap.add_argument("minutes", type=float, metavar="MINUTES")
    ap.add_argument("port", nargs="?", type=int, default=7373, help="where monasd answers (default 7373)")
    return ap.parse_args()


def addresses(polls):
    return len({d.get("address") for p in polls for d in p["census"].get("devices", [])})


def record(api, minutes, polls):
    """Polls the census once a second into `polls` until the time is up. An
    answer that is missing or not a census is skipped, not fatal."""
    start = time.monotonic()
    while time.monotonic() - start < minutes * 60:
        t = time.monotonic()
        try:
            polls.append({"t": round(t - start, 3), "census": ask(api, "/v1/net/census")})
            if len(polls) % 60 == 0:
                print(f"{len(polls)} polls, {addresses(polls)} addresses so far", file=sys.stderr)
        except (OSError, ValueError) as e:
            print("skipped a poll:", e, file=sys.stderr)
        time.sleep(max(0.0, 1.0 - (time.monotonic() - t)))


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
    reference = provenance.get("reference") or "not said"
    # The radio by its name only: its serial number names one unit.
    device = SERIAL.split(provenance.get("device") or "")[0].strip() or None
    polls = []
    try:
        record(api, args.minutes, polls)
    except KeyboardInterrupt:
        print("stopped early", file=sys.stderr)
    finally:
        with open(args.out, "w") as f:
            json.dump({"reference": reference, "device": device, "polls": polls}, f)
        print(f"{len(polls)} polls written to {args.out}; anonymize it before sharing")


if __name__ == "__main__":
    main()
