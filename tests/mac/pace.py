import os
import re
import subprocess
import sys
import time

MOVES = 60
problems = 0


def move_mouse(program):
    here = os.path.dirname(os.path.abspath(__file__))
    running = subprocess.Popen(program)
    mouse = subprocess.Popen(
        [sys.executable, os.path.join(here, "input.py")], stdin=subprocess.PIPE
    )
    time.sleep(1.2)
    for i in range(MOVES):
        x = 100 + i * 20
        now = time.clock_gettime(time.CLOCK_MONOTONIC)
        mouse.stdin.write(f"move {x} 500\n".encode())
        mouse.stdin.flush()
        print(f"M {x} {now:.6f}", flush=True)
        time.sleep(0.0313)
    mouse.stdin.close()
    running.wait()
    mouse.wait()


def expect(good, *what):
    global problems
    if not good:
        problems += 1
        print("FAIL", *what)


def read(path):
    pictures = []
    moves = []
    notes = []
    for line in open(path, errors="replace"):
        words = line.split()
        if len(words) == 4 and words[0] == "P":
            pictures.append((float(words[2]), float(words[3]), int(words[1])))
        elif len(words) == 3 and words[0] == "M":
            moves.append((int(words[1]), float(words[2])))
        elif line.startswith("yx: ") and (
            " pictures a second" in line or "one picture on the card" in line
        ):
            notes.append(line)
        elif not line.startswith(("trouble 0", "C ")):
            print(f"{os.path.basename(path)}: {line.rstrip()}")
            expect(not line.startswith("trouble"), "finished work was reported in the wrong order")
    return pictures, moves, " ".join(notes)


def speed_and_delay(pictures):
    pictures = pictures[len(pictures) // 3 :]
    ends = [end for _, end, _ in pictures]
    delays = sorted(end - start for start, end, _ in pictures)
    return (len(ends) - 1) / (ends[-1] - ends[0]), delays[len(delays) // 2] * 1000


def check_delay(folder, name, most):
    speed_off, delay_off = speed_and_delay(read(f"{folder}/{name}.off")[0])
    speed_on, delay_on = speed_and_delay(read(f"{folder}/{name}.on")[0])
    text = (
        f"{name:6} {speed_off:6.1f} -> {speed_on:6.1f} pictures a second, "
        f"{delay_off:5.1f} -> {delay_on:5.1f} ms from start to end"
    )
    print(text)
    expect(speed_on > speed_off * 0.96 and delay_on < delay_off * most, text)


def check_log(folder, name, least_share, most_share, milliseconds):
    notes = read(f"{folder}/{name}.on")[2]
    share = re.search(r"slow part for (\d+) %", notes)
    costs = re.search(
        r"one picture on the card, ([\d.]+) ms: 1920x1080 1c \d+ draws ([\d.]+)", notes
    )
    good = (
        share
        and costs
        and least_share <= int(share[1]) <= most_share
        and all(abs(float(cost) - milliseconds) < milliseconds * 0.15 for cost in costs.groups())
    )
    expect(good, "the log for", name, notes)


def calibration(folder, name):
    for line in open(f"{folder}/{name}", errors="replace"):
        if line.startswith("C "):
            return f"{line.split()[1]} draws are a millisecond of card time"
    return "no calibration"


def check_mouse(folder, name, what):
    pictures, moves, notes = read(f"{folder}/{name}")
    late = 0
    for x, moved in moves:
        next_picture = next((p for p in pictures if p[0] > moved + 0.004), None)
        if next_picture and next_picture[2] < x:
            late += 1
    print(f"mouse: {late} of {len(moves)} movements were not in the next {what}")
    good = len(moves) == MOVES and len(pictures) > MOVES and late <= 3
    expect(good, f"{name}: {len(pictures)} pictures, {calibration(folder, name)}, {notes}")


def check(folder):
    check_delay(folder, "card", 0.8)
    check_delay(folder, "line", 0.85)
    check_delay(folder, "cpu", 1.06)
    check_log(folder, "card", 95, 100, 10)
    check_log(folder, "cpu", 0, 5, 2)
    check_mouse(folder, "mouse", "picture")
    check_mouse(folder, "order", "block")
    print("pace ok" if not problems else f"pace: {problems} problems")
    sys.exit(problems > 0)


if sys.argv[1] == "move-mouse":
    move_mouse(sys.argv[2:])
else:
    check(sys.argv[2])
