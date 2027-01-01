import subprocess
import sys
from pathlib import Path
from typing import NamedTuple

import numpy
from PIL import Image

STEP = 8
BLACK = 0.027
MILLISECONDS = 50
SINGLE_TABS = ("graphics", "speed")


class Layout(NamedTuple):
    wide: int
    high: int
    lamps_from_row: int
    art_wide: int
    art_left: int
    art_top: int
    solid_until: float
    clear_from: float


COVER = Layout(1600, 520, 0, 1600, 0, 14, 0.40, 0.62)
PREVIEW = Layout(1280, 640, 7, 1760, 160, 0, 0.50, 0.73)


def pictures(folder, name):
    return sorted(Path(folder).glob(f"{name}-*.ppm"))


def dots(away, radius):
    return numpy.clip(radius + 0.5 - away, 0, 1)


class Scene:
    def __init__(self, layout, art):
        self.layout = layout
        y, x = numpy.mgrid[0 : layout.high, 0 : layout.wide]
        self.column, self.row = x // STEP, y // STEP
        self.away = numpy.hypot(
            x + 0.5 - (self.column + 0.5) * STEP, y + 0.5 - (self.row + 0.5) * STEP
        )
        slant = (self.column * STEP + STEP / 2) / layout.wide
        slant = slant + (self.row * STEP / layout.high - 0.5) * 0.10
        fade = layout.clear_from - layout.solid_until
        dark = numpy.clip((layout.clear_from - slant) / fade, 0, 1)
        cover = dots(self.away, STEP * 0.76 * numpy.sqrt(dark)) * (dark > 0)
        self.base = numpy.maximum(self.drawing(art), BLACK) * (1 - cover) + BLACK * cover
        self.share = numpy.clip(dark * 1.3 - 0.3, 0, 1)

    def drawing(self, art):
        wide, high, left, top = (
            self.layout.wide,
            self.layout.high,
            self.layout.art_left,
            self.layout.art_top,
        )
        drawing = Image.open(art).convert("L")
        size = self.layout.art_wide, round(drawing.height * self.layout.art_wide / drawing.width)
        drawing = drawing.resize(size, Image.LANCZOS)
        drawing = drawing.crop((left, top, left + wide, top + high))
        return numpy.asarray(drawing, dtype=float) / 255

    def with_lamps(self, frame):
        lamps = numpy.asarray(Image.open(frame).convert("L"), dtype=float) / 255
        first = self.layout.lamps_from_row
        wall = numpy.zeros((self.layout.high // STEP, self.layout.wide // STEP))
        wall[first : first + lamps.shape[0], : lamps.shape[1]] = lamps
        power = numpy.round(wall[self.row, self.column] * self.share * 32) / 32
        light = 0.13 * self.share + 0.87 * power**0.58
        radius = (0.15 + 0.34 * numpy.sqrt(power)) * STEP
        ink = dots(self.away, radius) * (self.share > 0)
        picture = self.base * (1 - ink) + numpy.maximum(light, BLACK) * ink
        return Image.fromarray(numpy.uint8(numpy.round(picture * 255)))


def animated(files, target, quality, durations=None):
    options = ["-loop", "0", "-min_size", "-lossy", "-q", str(quality), "-m", "4"]
    shown = []
    for file, milliseconds in zip(files, durations or [MILLISECONDS] * len(files)):
        shown += ["-d", str(milliseconds), str(file)]
    command = ["img2webp", *options, *shown, "-o", str(target)]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)


def as_png(picture, frame):
    file = frame.with_suffix(".png")
    picture.convert("RGB").save(file)
    return file


def cover(frames, art, out):
    scene = Scene(COVER, art)
    shown = [as_png(scene.with_lamps(frame), frame) for frame in pictures(frames, "wall")]
    animated(shown, out / "cover.webp", 75)


def launcher(frames, _, out):
    files = pictures(frames, "launcher")
    durations = [int(file.stem.split("-")[2]) for file in files]
    shown = [as_png(Image.open(file), file) for file in files]
    animated(shown, out / "launcher.webp", 30, durations)
    for file in pictures(frames, "tab"):
        name = file.stem.removeprefix("tab-")
        if name in SINGLE_TABS:
            Image.open(file).save(out / f"tab-{name}.webp", quality=80, method=6)


def preview(frames, art, out):
    first = pictures(frames, "wall")[0]
    Scene(PREVIEW, art).with_lamps(first).save(out / "preview.png", optimize=True)


makers = {"cover": cover, "launcher": launcher, "preview": preview}
frames, art, out = map(Path, sys.argv[1:4])
without_the_drawing = ["launcher"] if str(art) == "-" else makers
for name in sys.argv[4:] or without_the_drawing:
    makers[name](frames, art, out)
