import os
import socket
import struct
import subprocess
import sys
import tempfile
import time

WIDTH, HEIGHT = 1920, 1080
BUTTONS = {1: 0x110, 2: 0x112, 3: 0x111, 4: 0x113, 5: 0x114}
MODIFIERS = {42: 1, 54: 1, 29: 4, 97: 4, 56: 8, 100: 8, 125: 64}
WHEEL, FINGER = 0, 1
VERTICAL, HORIZONTAL = 0, 1
DISPLAY = 1

KEYMAP = """xkb_keymap {
    xkb_keycodes { include "evdev+aliases(qwerty)" };
    xkb_types { include "complete" };
    xkb_compat { include "complete" };
    xkb_symbols { include "pc+%s+inet(evdev)" };
};"""


def numbers(*values):
    return struct.pack(f"<{len(values)}I", *values)


def fixed(value):
    return struct.pack("<i", round(value * 256))


def string(text):
    data = text.encode() + b"\0"
    return struct.pack("<I", len(data)) + data + b"\0" * (-len(data) % 4)


def milliseconds():
    return time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1000000 & 0xFFFFFFFF


class Compositor:
    def __init__(self, path):
        self.socket = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.socket.connect(path)
        self.received = b""
        self.last_id = DISPLAY
        self.globals = {}
        self.registry = self.new_id()
        self.request(DISPLAY, 1, numbers(self.registry))
        self.sync()

    def new_id(self):
        self.last_id += 1
        return self.last_id

    def request(self, target, opcode, body=b"", descriptor=None):
        message = struct.pack("<II", target, (len(body) + 8) << 16 | opcode) + body
        if descriptor is None:
            self.socket.sendall(message)
        else:
            socket.send_fds(self.socket, [message], [descriptor])

    def events(self):
        while True:
            while len(self.received) >= 8:
                sender, info = struct.unpack_from("<II", self.received)
                size = info >> 16
                body = self.received[8:size]
                self.received = self.received[size:]
                yield sender, info & 0xFFFF, body
            data = self.socket.recv(65536)
            assert data, "the compositor closed the connection"
            self.received += data

    def sync(self):
        done = self.new_id()
        self.request(DISPLAY, 0, numbers(done))
        for sender, opcode, body in self.events():
            if sender == DISPLAY and opcode == 0:
                sys.exit(f"protocol error: {body!r}")
            if sender == self.registry and opcode == 0:
                name, length = struct.unpack_from("<II", body)
                interface = body[8 : 8 + length - 1].decode()
                version = struct.unpack_from("<I", body, 8 + (length + 3) // 4 * 4)[0]
                self.globals[interface] = (name, version)
            if sender == done:
                return

    def bind(self, interface, version):
        name, offered = self.globals[interface]
        new = self.new_id()
        body = numbers(name) + string(interface) + numbers(min(version, offered), new)
        self.request(self.registry, 0, body)
        return new

    def create(self, manager, *arguments):
        new = self.new_id()
        self.request(manager, 0, numbers(*arguments, new))
        return new


class Pointer:
    def __init__(self, compositor, seat):
        self.compositor = compositor
        manager = compositor.bind("zwlr_virtual_pointer_manager_v1", 2)
        self.id = compositor.create(manager, seat)

    def send(self, opcode, body=b""):
        self.compositor.request(self.id, opcode, body)

    def finish(self):
        self.send(4)

    def move_to(self, x, y):
        self.send(1, numbers(milliseconds(), int(x * 100), int(y * 100), WIDTH * 100, HEIGHT * 100))
        self.finish()

    def move_by(self, x, y):
        self.send(0, numbers(milliseconds()) + fixed(x) + fixed(y))
        self.finish()

    def shake(self, seconds, times_a_second, bundle):
        begin = time.monotonic()
        for number in range(int(seconds * times_a_second / bundle)):
            step = 3 if number % 10 < 5 else -3
            body = numbers(milliseconds()) + fixed(step) + fixed(0)
            move = struct.pack("<II", self.id, (len(body) + 8) << 16) + body
            done = struct.pack("<II", self.id, 8 << 16 | 4)
            self.compositor.socket.sendall((move + done) * bundle)
            due = begin + (number + 1) * bundle / times_a_second
            if due - time.monotonic() > 0.0005:
                time.sleep(due - time.monotonic() - 0.0002)
            while time.monotonic() < due:
                pass

    def button(self, number, pressed):
        self.send(2, numbers(milliseconds(), BUTTONS[number], pressed))
        self.finish()

    def turn_wheel(self, axis, notches):
        self.send(5, numbers(WHEEL))
        self.send(
            7,
            numbers(milliseconds(), axis) + fixed(15 * notches) + struct.pack("<i", int(notches)),
        )
        self.finish()

    def glide(self, distance):
        self.send(5, numbers(FINGER))
        self.send(3, numbers(milliseconds(), VERTICAL) + fixed(distance))
        self.finish()

    def stop_gliding(self):
        self.send(5, numbers(FINGER))
        self.send(6, numbers(milliseconds(), VERTICAL))
        self.finish()


class Keyboard:
    def __init__(self, compositor, seat):
        self.compositor = compositor
        manager = compositor.bind("zwp_virtual_keyboard_manager_v1", 1)
        self.id = compositor.create(manager, seat)
        self.modifiers = 0
        self.use_layout("us")

    def use_layout(self, name):
        keymap = (KEYMAP % name).encode() + b"\0"
        with tempfile.TemporaryFile() as file:
            file.write(keymap)
            file.flush()
            self.compositor.request(self.id, 0, numbers(1, len(keymap)), file.fileno())
            self.compositor.sync()

    def set_modifiers(self, modifiers):
        self.compositor.request(self.id, 2, numbers(modifiers, 0, 0, 0))

    def key(self, code, pressed):
        self.compositor.request(self.id, 1, numbers(milliseconds(), code, pressed))
        if code in MODIFIERS:
            if pressed:
                self.modifiers |= MODIFIERS[code]
            else:
                self.modifiers &= ~MODIFIERS[code]
            self.set_modifiers(self.modifiers)


def run_in_sway(arguments):
    folder = os.environ["XDG_RUNTIME_DIR"]
    control = next(name for name in os.listdir(folder) if name.startswith("sway-ipc"))
    environment = {**os.environ, "SWAYSOCK": os.path.join(folder, control)}
    subprocess.run(["swaymsg", "-q", "--", *arguments], check=True, env=environment)


def run(line, compositor, pointer, keyboard):
    if not line.strip():
        return
    command, *arguments = line.split()
    match command, arguments:
        case "move", [x, y]:
            pointer.move_to(float(x), float(y))
        case "rel", [x, y]:
            pointer.move_by(float(x), float(y))
        case "shake", [seconds, times, bundle]:
            pointer.shake(float(seconds), int(times), int(bundle))
        case "down", [number]:
            pointer.button(int(number), 1)
        case "up", [number]:
            pointer.button(int(number), 0)
        case "click", [number]:
            pointer.button(int(number), 1)
            pointer.button(int(number), 0)
        case "wheel", [notches]:
            pointer.turn_wheel(VERTICAL, float(notches))
        case "hwheel", [notches]:
            pointer.turn_wheel(HORIZONTAL, float(notches))
        case "glide", [distance]:
            pointer.glide(float(distance))
        case "glideend", []:
            pointer.stop_gliding()
        case "key", [code]:
            keyboard.key(int(code), 1)
            keyboard.key(int(code), 0)
        case "keydown", [code]:
            keyboard.key(int(code), 1)
        case "keyup", [code]:
            keyboard.key(int(code), 0)
        case "mods", [modifiers]:
            keyboard.set_modifiers(int(modifiers))
        case "layout", [name]:
            keyboard.use_layout(name)
        case "sleep", [seconds]:
            compositor.sync()
            time.sleep(float(seconds))
            return
        case "shot", [path]:
            compositor.sync()
            subprocess.run(["grim", path], check=True)
        case "sway", _:
            compositor.sync()
            run_in_sway(arguments)
        case _:
            sys.exit(f"unknown command: {line.strip()}")
    compositor.sync()


def main():
    folder = os.environ.get("XDG_RUNTIME_DIR", "")
    assert "yx-test" in folder, "only for the invisible test screen"

    compositor = Compositor(os.path.join(folder, os.environ["WAYLAND_DISPLAY"]))
    seat = compositor.bind("wl_seat", 5)
    pointer = Pointer(compositor, seat)
    keyboard = Keyboard(compositor, seat)

    lines = " ".join(sys.argv[1:]).split(";") if len(sys.argv) > 1 else sys.stdin
    for line in lines:
        run(line, compositor, pointer, keyboard)
    compositor.sync()


main()
