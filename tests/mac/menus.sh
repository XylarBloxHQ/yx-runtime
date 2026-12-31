#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
server=
trap 'stop_screen; kill $server 2> /dev/null || true; rm -rf "$work"' EXIT

python3 metal_lib.py "$work/lib"
compile_objc menus.m "$work/menus"
python3 -I echo.py > "$work/port" &
server=$!
wait_until 100 test -s "$work/port"

export METAL_LIB="$work/lib" YX_CACHE="$work/cache" YX_METAL=1 YX_STATS=30 YX_MENUS=calm
export WLR_RENDERER="${WLR_RENDERER:-vulkan}"
start_screen

play() {
    nice -n 10 timeout 40 "$yx" "$work/menus" "$(cat "$work/port")" "$1" > "$work/log.$1" 2>&1
}

play 0 &
first=$!
bad=0
play 1 || bad=1
wait $first || bad=1
for log in "$work"/log.*; do
    cat "$log"
    counted=$(sed -n 's/^yx: [0-9.]* minutes: \([0-9]*\) pictures a second.*/\1/p' "$log")
    if [ "${counted:-0}" -lt 600 ]; then
        echo "FAIL: the log counts menus as part of the game (${counted:-nothing})"
        bad=1
    fi
done
exit $bad
