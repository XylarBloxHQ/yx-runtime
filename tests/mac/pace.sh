#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

python3 metal_lib.py "$work/lib"
compile_objc pace.m "$work/pace"
export METAL_LIB="$work/lib"
export YX_CACHE="$work/cache"
export YX_METAL=1
export YX_STATS=1.2
export WLR_RENDERER="${WLR_RENDERER:-vulkan}"

draw() {
    local log=$work/$1.$2
    export YX_PACE="$2"
    shift 2
    if ! timeout 20 ./screen.sh "$yx" "$work/pace" "$@" > "$log" 2>&1; then
        cat "$log"
        exit 1
    fi
}

draw_and_move_the_mouse() {
    timeout 30 ./screen.sh python3 -I pace.py move-mouse "$yx" "$work/pace" 3.6 3 10 > "$work/$1" 2>&1
}

for pace in off on; do
    draw card $pace 1.6 3 10
    LINE=3 draw line $pace 1.6 2 6 0.6
    draw cpu $pace 1.6 7 2
done
unset YX_PACE

ORDER=1 draw_and_move_the_mouse order &
draw_and_move_the_mouse mouse
wait
python3 -I pace.py check "$work"
