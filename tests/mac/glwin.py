import sys
from collections import Counter

RED = b"\xff\0\0"
GREEN = b"\0\xff\0"
BLUE = b"\0\0\xff"
BLUE_SQUARE = 10000


def colors(path):
    _, _, _, pixels = open(path, "rb").read().split(b"\n", 3)
    count = Counter(pixels[i : i + 3] for i in range(0, len(pixels), 3))
    return [count[color] for color in (RED, GREEN, BLUE)]


def wanted(width, height):
    half = (width * height - BLUE_SQUARE) // 2
    return [half, half, BLUE_SQUARE]


pictures = {
    "first": colors("one.ppm") == wanted(640, 480),
    "larger": colors("two.ppm") == wanted(800, 600),
    "shown again": colors("three.ppm") == wanted(800, 600),
}
wrong = [name for name, right in pictures.items() if not right]
print("glwin ok" if not wrong else "glwin wrong: " + ", ".join(wrong))
sys.exit(bool(wrong))
