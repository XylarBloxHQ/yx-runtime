import json
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

UNIVERSE = "77"
PLACE = 4242
COOKIES = ["test-login=yes", "test-page=yes"]


def private_servers(query, headers):
    if any(cookie not in headers.get("Cookie", "") for cookie in COOKIES):
        return 401, {"errors": [{"code": 9002, "message": "Authentication token is missing"}]}
    owner = {"id": 5, "name": "builder", "displayName": "The Builder"}
    if query.get("exclusiveStartKeyCursor") == ["a+b="]:
        servers = [{"id": None, "maxPlayers": 12, "playing": 0, "players": [],
                    "name": "On the second page", "accessCode": "code-3", "owner": owner}]
        return 200, {"data": servers, "nextPageCursor": None}
    people = [{"id": 6, "name": "guest", "displayName": "Guest"}]
    servers = [
        {"id": "aa-1", "maxPlayers": 12, "playing": 1, "players": people, "ping": 40,
         "name": "Our \u2b50 server", "accessCode": "code-1", "owner": owner},
        {"id": None, "maxPlayers": 12, "playing": 0, "players": [],
         "name": "A name that goes on and on " * 8, "accessCode": "code-2", "owner": owner},
    ]
    return 200, {"data": servers, "nextPageCursor": "a+b="}


def servers_with_friends(query, headers):
    people = [{"id": 8, "name": "friend", "displayName": "A Friend"}]
    server = {"id": "ff-1", "maxPlayers": 30, "playing": 12, "players": people, "ping": 55}
    return 200, {"data": [server], "nextPageCursor": None}


def public_servers(query, headers):
    servers = [{"id": f"pp-{i}", "maxPlayers": 30, "playing": 29 - i % 5, "players": [],
                "ping": 300 - 7 * i, "fps": 59.9} for i in range(40)]
    return 200, {"data": servers, "nextPageCursor": "more"}


def game(query, headers):
    if query.get("universeIds") != [UNIVERSE]:
        return 200, {"data": []}
    return 200, {"data": [{"id": 77, "rootPlaceId": PLACE, "name": "Test game \U0001f384"}]}


ANSWERS = {
    "/v1/games": game,
    f"/v1/games/{PLACE}/private-servers": private_servers,
    f"/v1/games/{PLACE}/servers/Friend": servers_with_friends,
    f"/v1/games/{PLACE}/servers/Public": public_servers,
}


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        address = urlsplit(self.path)
        answer = ANSWERS.get(address.path)
        status, body = answer(parse_qs(address.query), self.headers) if answer else (404, {})
        print("asked", self.path, status, file=sys.stderr, flush=True)
        body = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *arguments):
        pass


def serve(seconds):
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    print(f"http://127.0.0.1:{server.server_port}", flush=True)
    time.sleep(seconds)


if __name__ == "__main__":
    serve(float(sys.argv[1]))
