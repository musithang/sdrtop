# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

# The page's server. It serves this folder and passes /v1/* to monasd, so the
# page and the API share one origin (monasd sends no CORS headers). Of the
# writes, it passes only /v1/command: the page's station buttons tune the
# radio and choose the carriers with it.
#
#   python3 -I server.py [PORT]                     the recording, no radio
#   python3 -I server.py [PORT] --live [--device D] an Airspy HF+, live
#
# With --live it starts monasd itself (it must be installed), on a copy of
# this folder's config.toml in a folder of its own, for the Airspy HF+
# unless --device names another radio, in the doppler lab; Ctrl-C stops both
# and removes the copy. /ionosphere/status tells the page how that went, so
# it can say what to do.
import argparse, http.server, json, os, shutil, signal, subprocess, sys, tempfile, threading
import urllib.error, urllib.request

# Where monasd answers. Only the tests move it.
API = os.environ.get("IONOSPHERE_API", "http://127.0.0.1:7373")
HERE = os.path.dirname(os.path.abspath(__file__))
# Radios as people call them, for what is said about them.
RADIO_NAMES = {"airspyhf": "Airspy HF+", "hackrf": "HackRF", "rtlsdr": "RTL-SDR", "sdrplay": "SDRplay"}


def say(*lines):
    print("\n".join(lines), flush=True)


class Status:
    """What the page is told: live or not, how monasd is doing, and the last
    thing monasd said."""

    def __init__(self, live):
        self._lock = threading.Lock()
        self._s = {"live": live, "monasd": None, "last": ""}

    def set(self, **kw):
        with self._lock:
            self._s.update(kw)

    def get(self, key):
        with self._lock:
            return self._s[key]

    def json(self):
        with self._lock:
            return json.dumps(self._s).encode()


def answering():
    try:
        with urllib.request.urlopen(API + "/v1/health", timeout=1):
            return True
    except OSError:
        return False


class Monasd:
    """monasd, started on a copy of the config and stopped again, or the
    reason it was not started."""

    def __init__(self, status, device, port):
        self.status, self.device, self.port = status, device, port
        self.radio = RADIO_NAMES.get(device, device)
        self.proc = self.folder = None
        self.stopping = threading.Event()

    def start(self):
        if answering():
            self.status.set(monasd="running")
            say(f"monasd already answers at {API}; the page uses that one.")
            return
        exe = shutil.which("monasd")
        if not exe:
            self.status.set(monasd="not installed")
            say("monasd is not installed. Install it with",
                "    cargo install monasd --locked",
                "and libairspyhf with your distribution's packages (the README says more), then run this again.")
            return
        # monasd writes its settings back when it stops: a copy of its own.
        self.folder = tempfile.mkdtemp(prefix="ionosphere-")
        cfg = os.path.join(self.folder, "ionosphere.toml")
        shutil.copyfile(os.path.join(HERE, "config.toml"), cfg)
        self.proc = subprocess.Popen(
            [exe, "--config", cfg, "--device", self.device, "--mode", "lab_doppler"],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True,
            # Its own session: Ctrl-C reaches it once, from stop(), after the page has stopped.
            start_new_session=True)
        self.status.set(monasd="running")
        say(f"Starting monasd ({self.radio}, the doppler lab) on a copy of config.toml.")
        threading.Thread(target=self._watch, daemon=True).start()

    def _watch(self):
        for line in self.proc.stderr:
            line = line.rstrip()
            if line:
                self.status.set(last=line)
                say("  " + line)
        code = self.proc.wait()
        self.status.set(monasd="stopped")
        if self.stopping.is_set():
            return
        last = self.status.get("last")
        say("", f"monasd stopped (exit {code}): {last or 'it said nothing'}")
        if "no radio" in last.lower():
            say(f"Plug the {self.radio} in, and run python3 -I server.py --live again.")
        say(f"The recording still plays: http://127.0.0.1:{self.port}/?fixture")

    def stop(self):
        self.stopping.set()
        if self.proc and self.proc.poll() is None:
            self.proc.send_signal(signal.SIGINT)
            try:
                self.proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
        if self.folder:
            shutil.rmtree(self.folder, ignore_errors=True)


def handler(status):
    class Handler(http.server.SimpleHTTPRequestHandler):
        def do_GET(self):
            if self.path.startswith("/ionosphere/status"):
                self.reply(200, status.json())
            elif self.path.startswith("/v1/"):
                self.reply(*self.ask_monasd())
            else:
                super().do_GET()

        def do_POST(self):
            if self.path != "/v1/command":
                self.reply(405, json.dumps({"error": "only /v1/command is passed on"}).encode())
                return
            n = int(self.headers.get("Content-Length") or 0)
            if n > 4096:
                self.reply(413, json.dumps({"error": "a command is a few hundred bytes"}).encode())
                return
            body = self.rfile.read(n)
            self.reply(*self.ask_monasd(urllib.request.Request(
                API + self.path, data=body, method="POST", headers={"Content-Type": "application/json"})))

        def ask_monasd(self, request=None):
            """monasd's answer as it gave it, its errors included; 502 only
            when nothing answers. A command can wait on the radio's USB."""
            try:
                with urllib.request.urlopen(request or API + self.path, timeout=10 if request else 3) as r:
                    return r.status, r.read()
            except urllib.error.HTTPError as e:
                return e.code, e.read()
            except OSError as e:
                return 502, json.dumps({"error": str(e)}).encode()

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


def arguments():
    ap = argparse.ArgumentParser(description="Serve the ionosphere page: the recording, or a radio live.")
    ap.add_argument("port", nargs="?", type=int, default=7380, help="where to serve the page (default 7380)")
    ap.add_argument("--live", action="store_true", help="start monasd and show the radio live")
    ap.add_argument("--device", default="airspyhf", help="the radio monasd opens with --live (default airspyhf)")
    return ap.parse_args()


def interrupted(*_):
    raise KeyboardInterrupt


def main():
    args = arguments()
    os.chdir(HERE)
    signal.signal(signal.SIGTERM, interrupted)
    status = Status(args.live)
    try:
        server = http.server.ThreadingHTTPServer(("127.0.0.1", args.port), handler(status))
    except OSError as e:
        sys.exit(f"Port {args.port} is taken ({e.strerror}): another server.py is probably running."
                 f" Stop it, or give another port: python3 -I server.py {args.port + 1}"
                 + (" --live" if args.live else ""))
    page = f"http://127.0.0.1:{args.port}"
    monasd = Monasd(status, args.device, args.port)
    if args.live:
        say("The ionosphere, live", "",
            f"  Open:           {page}/?at=YOUR_LOCATOR",
            f"  The recording:  {page}/?fixture", "")
        monasd.start()
        say("Ctrl-C stops it all.")
    else:
        say("The ionosphere", "",
            f"  The recording:  {page}/?fixture",
            "  Live:           python3 -I server.py --live, with an Airspy HF+ plugged in", "",
            "Ctrl-C stops it.")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()
        monasd.stop()


if __name__ == "__main__":
    main()
