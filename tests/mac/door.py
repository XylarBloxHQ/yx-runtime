import contextlib
import os
import select
import socket
import struct
import sys
import time


def path_of(identifier):
    return f"{os.environ['XDG_RUNTIME_DIR']}/yx/{identifier}"


def connect(identifier):
    door = socket.socket(socket.AF_UNIX)
    door.settimeout(5)
    door.connect(path_of(identifier))
    return door


def process_behind(door):
    if sys.platform.startswith("freebsd"):
        return struct.unpack_from("i", door.getsockopt(0, 1, 88), 80)[0]
    return struct.unpack("3i", door.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))[0]


def answer_to(door, message):
    door.sendall(message)
    with contextlib.suppress(OSError):
        door.shutdown(socket.SHUT_WR)
    answer = b""
    while part := door.recv(9):
        answer += part
    return answer


def bind(identifier):
    path = path_of(identifier)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    door = socket.socket(socket.AF_UNIX)
    door.bind(path)
    return door


def knock(identifier):
    for message, wanted in [
        (b"\nyx-test:hello?a=1\n", b"k"),
        (b"some-token\n\n", b"k"),
        (b"\nfile:///etc/passwd\n", b"k"),
        (b"", b""),
    ]:
        answer = answer_to(connect(identifier), message)
        assert answer[:1] == wanted, (message, answer)


def give_link(identifier, link):
    answer = answer_to(connect(identifier), f"\n{link}\n".encode())
    assert answer[:1] == b"k", answer


def ask(identifier, word=None):
    try:
        door = connect(identifier)
    except OSError:
        print("gone")
        sys.exit(1)
    message = f"\n\n{word}\n" if word else ""
    print(process_behind(door), answer_to(door, message.encode()).decode())


def answer_like_an_old_version(identifier):
    door = bind(identifier)
    door.listen()
    while True:
        visitor, _ = door.accept()
        visitor.recv(999)
        visitor.send(b"k")
        visitor.close()


def end_without_an_answer(identifier):
    door = bind(identifier)
    door.listen()
    visitor, _ = door.accept()
    visitor.recv(999)
    visitor.send(b"kw")
    visitor.close()
    select.select([door], [], [])
    time.sleep(0.3)


commands = {
    "leave-dead-socket": bind,
    "knock": knock,
    "link": give_link,
    "ask": ask,
    "answer-like-an-old-version": answer_like_an_old_version,
    "end-without-an-answer": end_without_an_answer,
}
commands[sys.argv[1]](*sys.argv[2:])
