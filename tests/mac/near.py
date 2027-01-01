import json
import re
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from far import LOCATION_PORT, start_server

STANDARD = "joinGamePostStandard"
FOUND = "Closer server found"
FAR = "This server is far away"
LOCATIONS = {20: 1, 90: 2, 150: 3}
UNKNOWN_LOCATION = 9

SITUATIONS = {
    "found": {
        "servers": {"start": 90, "b": 150, "c": 20},
        "links": ["b", "c"],
        "within": 2000,
        "notes": [FOUND],
        "words": "first one took 9",
    },
    "signal": {
        "servers": {"start": 90, "b": 90, "c": 150, "d": 20},
        "signals": {"b": "Low", "c": "Medium", "d": "High"},
        "links": ["d"],
        "within": 1300,
        "notes": [FOUND],
    },
    "remembered": {
        "servers": {"start": 90, "b": 150, "c": 90, "d": 20},
        "known": {"b": 150, "c": 90, "d": 20},
        "links": ["d"],
        "within": 1300,
        "notes": [FOUND],
    },
    "none": {
        "servers": {"start": 90, "b": 150, "c": 90, "d": 150},
        "links": ["b", "c", "d", "start"],
        "within": 3500,
        "notes": [FAR],
        "words": "closest of the 4 servers",
    },
    "close": {
        "servers": {"start": 20, "b": 20},
        "links": [],
        "notes": [],
    },
    "unmeasured": {
        "servers": {"start": 97, "b": 25},
        "links": ["b"],
        "notes": [FOUND],
    },
    "private": {
        "how": "joinGamePostPrivateServer",
        "servers": {"start": 90, "b": 20},
        "links": [],
        "notes": [],
    },
    "follow": {
        "how": "joinGamePostSpecificUser",
        "servers": {"start": 90, "b": 20},
        "links": [],
        "notes": [],
    },
    "party": {
        "how": "joinGamePostParty",
        "servers": {"start": 90, "b": 20},
        "links": [],
        "notes": [],
    },
    "friends": {
        "servers": {"start": 90, "b": 20},
        "friends": ["start"],
        "links": [],
        "notes": [],
    },
    "unsure": {
        "servers": {"start": 90, "b": 20},
        "friends": None,
        "links": [],
        "notes": [FAR],
    },
    "deaf": {
        "servers": {"start": 90, "b": 20},
        "seconds": 13,
        "links": ["b"],
        "notes": [FAR],
    },
    "off": {
        "servers": {"start": 90, "b": 20},
        "links": [],
        "notes": [FAR],
    },
}


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        place, kind = re.match(r"/v1/games/(\d+)/servers/(\w+)", self.path).groups()
        situation = list(SITUATIONS.values())[int(place)]
        names = situation["servers"] if kind == "Public" else situation.get("friends", [])
        if names is None:
            self.send_error(500)
            return
        signals = situation.get("signals", {})
        servers = [
            {
                "id": name,
                "maxPlayers": 30,
                "playing": 9,
                "ping": 10 * index,
                "pingSignalLevel": signals.get(name),
            }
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
    for delay, location in LOCATIONS.items():
        start_server(LOCATION_PORT, delay / 1000, location)
    for place, (name, situation) in enumerate(SITUATIONS.items()):
        ports = []
        for server, delay in situation["servers"].items():
            location = LOCATIONS.get(delay, UNKNOWN_LOCATION)
            port = start_server(0, delay / 1000, location)
            ports.append(f"{server}={port}@{location}")
        known = [f"{server}:{ms}" for server, ms in situation.get("known", {}).items()]
        seconds = situation.get("seconds", 6)
        how = situation.get("how", STANDARD)
        print(name, place, ",".join(known) or "-", seconds, how, *ports)
    print("site", f"http://127.0.0.1:{site.server_port}", flush=True)
    time.sleep(40)


def check(folder):
    bad = False
    for name, situation in SITUATIONS.items():
        log = open(f"{folder}/{name}.log").read()
        asked = re.findall(r"^after (\d+) ms link .*gameInstanceId=(\w+)", log, re.M)
        links = [server for _, server in asked]
        notes = re.findall(rf"service got .*?({FOUND}|{FAR})", log)
        good = links == situation["links"] and notes == situation["notes"]
        quick = not asked or int(asked[-1][0]) <= situation.get("within", 9000)
        if not good or not quick or situation.get("words", "") not in log:
            bad = True
            print(f"FAIL near, {name}: links {asked}, notes {notes}\n{log}")
        elif asked:
            print(f"{name}: at the right server after {asked[-1][0]} ms")
    print("near failed" if bad else "near ok")
    sys.exit(bad)


if sys.argv[1] == "serve":
    serve()
else:
    check(sys.argv[2])
