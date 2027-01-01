import re
import sys
from pathlib import Path

GREEN, RED, BLUE = (0, 255, 0), (255, 0, 0), (0, 0, 255)
SCREEN = (1000, 700)
DRAWN = {
    "whole": SCREEN,
    "laptop": SCREEN,
    "three-quarters": (750, 525),
    "half": (500, 350),
    "smaller": (600, 420),
    "whole-again": SCREEN,
}
LOG = {"smaller": "moved", "whole-again": "moved"}
WITH_COUNTER = ["three-quarters"]
folder = Path(sys.argv[1])
problems = []


def picture_of(name):
    _, size, _, pixels = (folder / f"{name}.ppm").read_bytes().split(b"\n", 3)
    wide, high = map(int, size.split())
    return wide, high, lambda x, y: tuple(pixels[(y * wide + x) * 3 :][:3])


def check_colors(name, room):
    wide, high, pixel = picture_of(name)
    left, right, middle = wide // 4, wide * 3 // 4, high // 2
    places = {
        "left edge": (0, middle, GREEN),
        "right edge": (wide - 1, middle, GREEN),
        "top edge": (left, 0, GREEN),
        "bottom edge": (right, high - 1, GREEN),
        "left half": (left, middle, RED),
        "right half": (right, middle, BLUE),
        "left of the middle": (wide // 2 - 4, middle, RED),
        "right of the middle": (wide // 2 + 3, middle, BLUE),
    }
    for place, (x, y, color) in places.items():
        found = pixel(x, y)
        if any(abs(a - b) > room for a, b in zip(found, color)):
            problems.append(f"{name}: {place} is {found}")
    white = sum(min(pixel(x, y)) > 230 for y in range(8, 60) for x in range(8, 120))
    if (white > 100) != (name in WITH_COUNTER):
        problems.append(f"{name}: {white} white dots where the counter stands")


def check_log(name, size):
    log = (folder / f"{LOG.get(name, name)}.log").read_text(errors="replace")
    sizes = [tuple(map(int, pair)) for pair in re.findall(r"draws (\d+) x (\d+)", log)]
    if size not in sizes:
        problems.append(f"{name}: drew {sizes}, not {size}")
    for line in log.splitlines():
        if "vulkan:" in line or "panicked" in line or "yx: Metal" in line:
            problems.append(f"{name}: {line}")


for name, size in DRAWN.items():
    check_log(name, size)
    check_colors(name, 0 if size == SCREEN else 12)
for problem in problems:
    print("FAIL:", problem[:300])
print("sharp ok" if not problems else f"{len(problems)} problems")
sys.exit(bool(problems))
