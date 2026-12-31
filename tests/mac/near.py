import json
import re
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from far import LOCATION_DELAY, LOCATION_PORT, start_server

STANDARD = "joinGamePostStandard"
LOOKING = "Looking for a closer server"
FOUND = "Closer server found"
FAR = "This server is far away"

SITUATIONS = {
    "found": {
        "servers": {"start": 90, "b": 95, "c": 25},
        "links": ["b", "c"],
        "notes": [LOOKING, FOUND],
        "words": "first one took 9",
    },
    "none": {
        "servers": {"start": 90, "b": 140, "c": 120, "d": 130},
        "links": ["b", "c", "d", "start"],
        "notes": [LOOKING, FAR],
        "words": "closest of the 4 servers",
    },
    "private": {
        "how": "joinGamePostPrivateServer",
        "servers": {"start": 90, "b": 25},
        "links": [],
        "notes": [FAR],
    },
    "friends": {
        "servers": {"start": 90, "b": 25},
        "friends": ["start"],
        "links": [],
        "notes": [FAR],
    },
    "deaf": {
        "servers": {"start": 90, "b": 25},
        "seconds": 13,
        "links": ["b"],
        "notes": [LOOKING, FAR],
    },
    "off": {
        "servers": {"start": 90, "b": 25},
        "links": [],
        "notes": [FAR],
    },
}


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        place, kind = re.match(r"/v1/games/(\d+)/servers/(\w+)", self.path).groups()
        situation = list(SITUATIONS.values())[int(place)]
        names = situation["servers"] if kind == "Public" else situation.get("friends", [])
        servers = [
            {"id": name, "maxPlayers": 30, "playing": 9, "ping": 10 * index}
            for index, name in enumerate(names)
        ]
        servers.insert(0, {"id": "full", "maxPlayers": 30, "playing": 30, "ping": 1})
        body = json.dumps({"data": servers, "nextPageCursor": None}).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *arguments):
        pass


def serve():
    site = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=site.serve_forever, daemon=True).start()
    start_server(LOCATION_PORT, LOCATION_DELAY)
    for place, (name, situation) in enumerate(SITUATIONS.items()):
        ports = [
            f"{server}={start_server(0, delay / 1000)}"
            for server, delay in situation["servers"].items()
        ]
        seconds = situation.get("seconds", 6)
        print(name, place, seconds, situation.get("how", STANDARD), *ports)
    print("site", f"http://127.0.0.1:{site.server_port}", flush=True)
    time.sleep(40)


def check(folder):
    bad = False
    for name, situation in SITUATIONS.items():
        log = open(f"{folder}/{name}.log").read()
        links = re.findall(r"^link .*gameInstanceId=(\w+)", log, re.M)
        notes = re.findall(rf"service got .*?({LOOKING}|{FOUND}|{FAR})", log)
        good = links == situation["links"] and notes == situation["notes"]
        if not good or situation.get("words", "") not in log:
            bad = True
            print(f"FAIL near, {name}: links {links}, notes {notes}\n{log}")
    print("near failed" if bad else "near ok")
    sys.exit(bad)


if sys.argv[1] == "serve":
    serve()
else:
    check(sys.argv[2])
