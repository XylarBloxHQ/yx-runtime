#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh
. ./controls.sh

yx=$(realpath "${YX:-../../target/release/yx}")
OUT=${OUT:-$(mktemp -d)}
prepare_output
compile_objc sharp.m "$OUT/sharp"

try() (
    local name=$1 scale=$2
    shift 2
    trap stop_screen EXIT INT TERM
    open_controls "$OUT/$name.input"
    start_screen
    export SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock)
    swaymsg -q -- output HEADLESS-1 mode --custom 1000x700@60Hz scale "$scale"
    env YX_TEST_INPUT="$OUT/$name.input" YX_VK_CHECK=1 "$@" "$yx" "$OUT/sharp" 5 > "$OUT/$name.log" 2>&1 &
    local program=$!
    wait_until 100 grep -q draws "$OUT/$name.log" || true
    sleep 1.2
    grim -t ppm "$OUT/$name.ppm"
    if [ "$name" = moved ]; then
        say scale 60
        sleep 1
        grim -t ppm "$OUT/smaller.ppm"
        say scale 100
        sleep 1
        grim -t ppm "$OUT/whole-again.ppm"
    fi
    wait "$program" || echo "FAIL: $name ended badly"
)

try whole 1 &
try laptop 1.25 &
try three-quarters 1 YX_SCALE=75 YX_COUNTER=on &
try half 1.25 YX_SCALE=50 &
try moved 1 YX_SCALE=auto YX_GOAL=30 &
wait
python3 -I sharp.py "$OUT"
