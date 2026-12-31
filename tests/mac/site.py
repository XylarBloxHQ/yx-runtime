import json
import struct
import sys
import threading
import time
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

import games

ME = 5
PEOPLE = {
    5: ("builder", "The Builder"),
    6: ("guest", "Guest"),
    7: ("friend", "A Friend"),
    8: ("asker", "Wants To Be A Friend"),
    9: ("other", "Someone Else"),
}
TOKEN = "token-1"
friends = {7}
requests = [8, 9]
followed = set()
groups = {31}
site = ""


def user(identifier):
    name, shown = PEOPLE[identifier]
    return {"id": identifier, "name": name, "displayName": shown,
            "created": "2015-04-01T10:00:00Z", "isBanned": False,
            "description": f"Hello, I am {shown} \U0001f384.\n\nSecond part."}


def people(identifiers):
    return {"data": [{"id": identifier} for identifier in identifiers], "nextPageCursor": None}


def game(identifier, name):
    return {"id": identifier, "name": name, "rootPlace": {"id": 4242}, "placeVisits": 1234567}


def group(identifier):
    return {"id": identifier, "name": f"Community {identifier}", "description": "All about blocks.",
            "owner": {"userId": 6, "username": "guest", "displayName": "Guest"}, "memberCount": 81234}


def pictures(query, name):
    identifiers = next(iter(query.values()))[0].split(",")
    return [{name: int(identifier), "state": "Completed",
             "imageUrl": f"{site}/picture/{identifier}"} for identifier in identifiers]


def picture(number):
    shade = 60 + number * 37 % 160
    row = b"\0" + bytes([shade, 255 - shade, 128]) * 64
    parts = [(b"IHDR", struct.pack(">IIBBBBB", 64, 64, 8, 2, 0, 0, 0)),
             (b"IDAT", zlib.compress(row * 64)), (b"IEND", b"")]
    return b"\x89PNG\r\n\x1a\n" + b"".join(
        struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
        for kind, data in parts)


def status_of(identifier):
    if identifier in friends:
        return "Friends"
    return "RequestReceived" if identifier in requests else "NotFriends"


def answer_get(host, steps, query):
    match host, steps:
        case "users", ["v1", "users", "authenticated"]:
            return user(ME)
        case "users", ["v1", "users", "search"]:
            word = query["keyword"][0]
            return {"data": [user(i) for i in PEOPLE if word in PEOPLE[i][0]]}
        case "users", ["v1", "users", identifier]:
            return user(int(identifier))
        case "friends", ["v1", "users", _, "friends", "count"]:
            return {"count": len(friends)}
        case "friends", ["v1", "users", _, _, "count"]:
            return {"count": 1200}
        case "friends", ["v1", "users", _, "friends", "statuses"]:
            identifier = int(query["userIds"][0])
            return {"data": [{"id": identifier, "status": status_of(identifier)}]}
        case "friends", ["v1", "users", _, "friends"]:
            return people(sorted(friends))
        case "friends", ["v1", "users", _, "followers" | "followings"]:
            return people([6, 9])
        case "friends", ["v1", "my", "friends", "requests"]:
            return people(requests)
        case "groups", ["v1", "users", _, "groups", "roles"]:
            role = {"name": "Member", "rank": 1}
            return {"data": [{"group": group(i), "role": role} for i in sorted(groups)]}
        case "groups", ["v1", "groups", identifier]:
            return group(int(identifier))
        case "groups", ["v1", "groups", _, "roles"]:
            return {"roles": [{"id": 1, "name": "Member", "rank": 1, "memberCount": 81233},
                              {"id": 2, "name": "Owner", "rank": 255, "memberCount": 1}]}
        case "games", ["v1", "games"]:
            return {"data": [{"id": 77, "rootPlaceId": 4242, "name": "Test game",
                              "description": "Build and play.",
                              "creator": {"id": 6, "name": "guest", "type": "User"},
                              "playing": 4321, "visits": 98765432, "maxPlayers": 12,
                              "updated": "2026-12-30T00:00:00Z"}]}
        case "games", ["v1", "games", "votes"]:
            return {"data": [{"id": 77, "upVotes": 90, "downVotes": 10}]}
        case "games", ["v2", "users" | "groups", *_]:
            return {"data": [game(77, "Test game"), game(78, "Second game")]}
        case "apis", ["universes", "v1", "places", _, "universe"]:
            return {"universeId": 77}
        case "apis", ["game-passes", "v1", *_]:
            return {"gamePasses": [{"id": 1, "name": "Fast car", "displayName": "Fast car",
                                    "price": 99, "isOwned": True, "isForSale": True}]}
        case "badges", _:
            return {"data": [{"id": 3, "name": "Welcome", "statistics": {"awardedCount": 5400},
                              "awardingUniverse": {"id": 77, "rootPlaceId": 4242}}]}
        case "inventory", ["v1", "users", _, "can-view-inventory"]:
            return {"canView": True}
        case "inventory", ["v1", "users", _, "categories"]:
            items = [{"displayName": "Hats", "type": "AssetType", "id": 8}]
            return {"categories": [{"name": "Accessories", "displayName": "Accessories",
                                    "items": items}]}
        case "inventory", ["v2", "users", _, "inventory", _]:
            return {"data": [{"assetId": 900 + i, "assetName": f"Hat {i}"} for i in range(9)],
                    "nextPageCursor": None}
        case "thumbnails", ["v1", "games", "multiget", "thumbnails"]:
            thumbnails = pictures(query, "targetId")
            return {"data": [{"universeId": entry["targetId"], "thumbnails": [entry]}
                             for entry in thumbnails]}
        case "thumbnails", _:
            return {"data": pictures(query, "targetId")}
    return None


def answer_change(method, host, steps, body):
    match host, steps:
        case "users", ["v1", "users"]:
            return {"data": [user(identifier) for identifier in body["userIds"]]}
        case "presence", ["v1", "presence", "users"]:
            return {"userPresences": [presence(identifier) for identifier in body["userIds"]]}
        case "friends", ["v1", "user", "following-exists"]:
            return {"followings": [{"isFollowing": identifier in followed, "userId": identifier}
                                   for identifier in body["targetUserIds"]]}
        case "friends", ["v1", "users", identifier, deed]:
            return do(deed, int(identifier))
        case "groups", ["v1", "groups", identifier, "users"] if method == "POST":
            groups.add(int(identifier))
            return {}
        case "groups", ["v1", "groups", identifier, "users", member] if int(member) == ME:
            groups.discard(int(identifier))
            return {}
    return None


def presence(identifier):
    if identifier != 7:
        return {"userId": identifier, "userPresenceType": 0, "lastLocation": ""}
    return {"userId": 7, "userPresenceType": 2, "lastLocation": "Test game",
            "placeId": 4242, "gameId": "friend-server"}


def do(deed, identifier):
    match deed:
        case "request-friendship" | "accept-friend-request":
            friends.add(identifier)
        case "unfriend":
            friends.discard(identifier)
        case "follow":
            followed.add(identifier)
        case "unfollow":
            followed.discard(identifier)
        case "decline-friend-request":
            pass
        case _:
            return None
    if identifier in requests:
        requests.remove(identifier)
    return {}


class Handler(BaseHTTPRequestHandler):
    def answer(self, status, body, kind="application/json", headers=()):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        for name, value in headers:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(body)

    def report(self, status):
        print(self.command, self.path, status, file=sys.stderr, flush=True)

    def finish_with(self, body):
        status = 200 if body is not None else 404
        self.report(status)
        self.answer(status, json.dumps(body or {}).encode())

    def do_GET(self):
        address = urlsplit(self.path)
        host, *steps = address.path.strip("/").split("/")
        if host == "picture":
            return self.answer(200, picture(int(steps[0])), "image/png")
        if "test-login=yes" not in self.headers.get("Cookie", ""):
            self.report(401)
            return self.answer(401, b"{}")
        query = parse_qs(address.query)
        listed = games.ANSWERS.get("/" + "/".join(steps)) if "servers" in address.path else None
        if listed:
            return self.finish_with(listed(query, self.headers)[1])
        return self.finish_with(answer_get(host, steps, query))

    def change(self):
        host, *steps = urlsplit(self.path).path.strip("/").split("/")
        text = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if self.headers.get("X-CSRF-TOKEN") != TOKEN:
            self.report(403)
            return self.answer(403, b"{}", headers=[("x-csrf-token", TOKEN)])
        body = json.loads(text) if text else {}
        return self.finish_with(answer_change(self.command, host, steps, body))

    do_POST = change
    do_DELETE = change

    def log_message(self, *arguments):
        pass


def serve(seconds):
    global site
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    site = f"http://127.0.0.1:{server.server_port}"
    threading.Thread(target=server.serve_forever, daemon=True).start()
    print(site, flush=True)
    time.sleep(seconds)


if __name__ == "__main__":
    serve(float(sys.argv[1]))
