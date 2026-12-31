import subprocess
import sys
from pathlib import Path

import numpy
from PIL import Image

WIDE, HIGH, STEP = 1600, 520, 8
ART_TOP = 14
SOLID_UNTIL, CLEAR_FROM = 0.40, 0.62
BLACK = 0.027
MILLISECONDS = 50


def pictures(folder, name):
    return sorted(Path(folder).glob(f"{name}-*.ppm"))


def cells():
    y, x = numpy.mgrid[0:HIGH, 0:WIDE]
    column, row = x // STEP, y // STEP
    away = numpy.hypot(x + 0.5 - (column + 0.5) * STEP, y + 0.5 - (row + 0.5) * STEP)
    return column, row, away


def dots(away, radius):
    return numpy.clip(radius + 0.5 - away, 0, 1)


def cover(frames, art, out):
    drawing = Image.open(art).convert("L")
    drawing = drawing.resize((WIDE, round(drawing.height * WIDE / drawing.width)), Image.LANCZOS)
    drawing = numpy.asarray(drawing.crop((0, ART_TOP, WIDE, ART_TOP + HIGH)), dtype=float) / 255

    column, row, away = cells()
    slant = (column * STEP + STEP / 2) / WIDE + (row * STEP / HIGH - 0.5) * 0.10
    dark = numpy.clip((CLEAR_FROM - slant) / (CLEAR_FROM - SOLID_UNTIL), 0, 1)
    cover = dots(away, STEP * 0.76 * numpy.sqrt(dark)) * (dark > 0)
    base = numpy.maximum(drawing, BLACK) * (1 - cover) + BLACK * cover
    share = numpy.clip(dark * 1.3 - 0.3, 0, 1)

    shown = []
    for i, frame in enumerate(pictures(frames, "wall")):
        lamps = numpy.asarray(Image.open(frame).convert("L"), dtype=float) / 255
        wall = numpy.zeros((HIGH // STEP, WIDE // STEP))
        wall[: lamps.shape[0], : lamps.shape[1]] = lamps
        power = numpy.round(wall[row, column] * share * 32) / 32
        light = 0.13 * share + 0.87 * power**0.58
        radius = (0.15 + 0.34 * numpy.sqrt(power)) * STEP
        ink = dots(away, radius) * (share > 0)
        picture = base * (1 - ink) + numpy.maximum(light, BLACK) * ink
        file = Path(out) / f"cover-{i:03}.png"
        Image.fromarray(numpy.uint8(numpy.round(picture * 255))).convert("RGB").save(file)
        shown.append(file)
    return shown


def animated(files, target, quality):
    options = ["-loop", "0", "-min_size", "-d", str(MILLISECONDS), "-lossy", "-q", str(quality)]
    command = ["img2webp", *options, "-m", "4", *map(str, files), "-o", str(target)]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    print(target, round(Path(target).stat().st_size / 1e6, 2), "MB")


frames, art, out = sys.argv[1:4]
animated(cover(frames, art, frames), Path(out) / "cover.webp", 75)
launcher = []
for file in pictures(frames, "launcher"):
    launcher.append(file.with_suffix(".png"))
    Image.open(file).save(launcher[-1])
animated(launcher, Path(out) / "launcher.webp", 55)
