# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

# The page's server. It serves this folder and fetches a day of the grid's
# frequency from Energy-Charts when the page asks for one, so the page needs
# no download. It passes on only a date and a region: nothing about the
# recording leaves the browser, and nothing else is fetched.
#
#   python3 -I server.py [PORT]
import argparse, datetime, http.server, json, os, re, signal, sys, threading
import urllib.error, urllib.parse, urllib.request

# Where Energy-Charts answers. Only the tests move it.
UPSTREAM = os.environ.get("ENF_GRID_API", "https://api.energy-charts.info")
HERE = os.path.dirname(os.path.abspath(__file__))
# A region is a country code and perhaps a place: DE-Freiburg.
REGION = re.compile(r"^[A-Za-z]{2}(-[A-Za-z]{2,30})?$")
FIRST_DAY = datetime.date(2010, 1, 1)


def say(*lines):
    print("\n".join(lines), flush=True)


class Days:
    """Days already fetched, kept for as long as the server runs. A day that
    has not ended yet is fetched again every time, because it is still growing."""

    def __init__(self):
        self._lock = threading.Lock()
        self._days = {}

    def get(self, day, region):
        key = (day, region)
        with self._lock:
            if key in self._days:
                return 200, self._days[key]
        start = datetime.datetime.combine(day, datetime.time(), datetime.timezone.utc)
        end = start + datetime.timedelta(days=1)
        query = urllib.parse.urlencode({"region": region, "start": start.strftime("%Y-%m-%dT%H:%MZ"),
                                        "end": end.strftime("%Y-%m-%dT%H:%MZ")})
        request = urllib.request.Request(f"{UPSTREAM}/frequency?{query}", headers={"User-Agent": "monas-enf-research"})
        try:
            with urllib.request.urlopen(request, timeout=60) as r:
                body = r.read()
        except urllib.error.HTTPError as e:
            return 502, json.dumps({"error": f"Energy-Charts answered {e.code} for {region} on {day}"}).encode()
        except OSError as e:
            return 502, json.dumps({"error": f"Energy-Charts could not be reached: {e}"}).encode()
        try:
            data = json.loads(body)
            if not data.get("unix_seconds"):
                return 404, json.dumps({"error": f"Energy-Charts has no frequency for {region} on {day}"}).encode()
        except (ValueError, AttributeError):
            return 502, json.dumps({"error": "Energy-Charts answered with something that is not its frequency"}).encode()
        if end <= datetime.datetime.now(datetime.timezone.utc):
            with self._lock:
                self._days[key] = body
        return 200, body


def asked(path):
    """The day and region a /grid request names, or why it cannot be answered."""
    query = urllib.parse.parse_qs(urllib.parse.urlsplit(path).query)
    try:
        day = datetime.date.fromisoformat((query.get("day") or [""])[0])
    except ValueError:
        return None, "give the day as YYYY-MM-DD"
    region = (query.get("region") or ["DE-Freiburg"])[0]
    if not REGION.match(region):
        return None, "give the region as a country code and perhaps a place, such as DE-Freiburg"
    if not FIRST_DAY <= day <= datetime.datetime.now(datetime.timezone.utc).date():
        return None, f"give a day from {FIRST_DAY} to today"
    return (day, region), None


def handler(days):
    class Handler(http.server.SimpleHTTPRequestHandler):
        def do_GET(self):
            if urllib.parse.urlsplit(self.path).path == "/grid":
                what, why = asked(self.path)
                if why:
                    self.reply(400, json.dumps({"error": why}).encode())
                else:
                    say(f"  Fetching the grid for {what[1]} on {what[0]}.")
                    self.reply(*days.get(*what))
            else:
                super().do_GET()

        def do_POST(self):
            self.reply(405, json.dumps({"error": "the page writes nothing"}).encode())

        def reply(self, code, body):
            self.send_response(code)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(body)

        def end_headers(self):
            self.send_header("Cache-Control", "no-store")
            super().end_headers()

        def log_message(self, *a):
            pass

    return Handler


def interrupted(*_):
    raise KeyboardInterrupt


def main():
    ap = argparse.ArgumentParser(description="Serve the hum-as-a-clock page, and fetch the grid's frequency for it.")
    ap.add_argument("port", nargs="?", type=int, default=7380, help="where to serve the page (default 7380)")
    args = ap.parse_args()
    os.chdir(HERE)
    signal.signal(signal.SIGTERM, interrupted)
    try:
        server = http.server.ThreadingHTTPServer(("127.0.0.1", args.port), handler(Days()))
    except OSError as e:
        sys.exit(f"Port {args.port} is taken ({e.strerror}): another server.py is probably running."
                 f" Stop it, or give another port: python3 -I server.py {args.port + 1}")
    page = f"http://127.0.0.1:{args.port}"
    say("The hum as a clock", "",
        f"  Open:      {page}/",
        f"  The demo:  {page}/?demo", "",
        "The page fetches a day of the grid from Energy-Charts when you ask it to.",
        "Ctrl-C stops it.")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
