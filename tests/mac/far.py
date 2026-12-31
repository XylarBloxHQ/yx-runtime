import re
import socket
import sys
import threading
import time

LOCATION_PORT = 3478
LOCATION_DELAY = 0.012
SERVER_DELAYS = [0.09, 0.025, 0.095]
STUN_REQUEST = b"\0\1"
STUN_ANSWER = b"\1\1"


def answer_late(server, delay, at_a_location):
    known = set()
    while True:
        data, sender = server.recvfrom(2000)
        if data.startswith(STUN_REQUEST):
            data = STUN_ANSWER + data[2:]
        if at_a_location:
            threading.Timer(delay, server.sendto, (data, sender)).start()
            continue
        if sender not in known:
            time.sleep(delay)
            known.add(sender)
        server.sendto(data, sender)


def start_server(port, delay, location=0):
    server = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    server.bind((f"127.0.{location}.1", port))
    arguments = (server, delay, port == LOCATION_PORT)
    threading.Thread(target=answer_late, args=arguments, daemon=True).start()
    return server.getsockname()[1]


def serve():
    start_server(LOCATION_PORT, LOCATION_DELAY)
    print(*[start_server(0, delay) for delay in SERVER_DELAYS], flush=True)
    time.sleep(40)


def near(value, wanted, tolerance):
    return abs(value - wanted) < tolerance


def check(path):
    log = open(path).read()
    line = (
        r"this game server answers after (\d+) ms, "
        r"the nearest of (\d+) Roblox locations after (\d+) ms"
    )
    measured = [tuple(map(int, numbers)) for numbers in re.findall(line, log)]
    notes = re.findall(r"service got .*", log)

    good = "far done" in log and len(measured) == 2 and len(notes) == 1
    if good:
        (far, _, _), (close, _, _) = measured
        good = near(far, 91, 6) and near(close, 26, 6)
        for _, count, nearest in measured:
            good = good and count == 1 and near(nearest, 13, 4)
        good = good and "far away" in notes[0] and f"{far} ms" in notes[0]

    print("far ok" if good else "FAIL far\n" + log)
    sys.exit(not good)


if __name__ == "__main__":
    if sys.argv[1] == "serve":
        serve()
    else:
        check(sys.argv[2])
