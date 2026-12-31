#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

here=$PWD
yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
program=
clipboard=
bad=0

finish() {
    [ -z "$program" ] || kill "$program" 2> /dev/null || true
    [ -z "$clipboard" ] || kill "$clipboard" 2> /dev/null || true
    stop_screen
    rm -rf "${work:?}"
}
trap finish EXIT INT TERM

compile_objc x11.m "$work/x11"
cc -O1 -w x11_clip.c -o "$work/clip" -lX11

export DESK=x11 FLOAT=1 DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS"
start_screen

"$yx" "$work/x11" > "$work/log" 2>&1 &
program=$!

said() {
    grep -aqxF -- "$1" "$work/log"
}

expect() {
    if ! wait_until 40 said "$1"; then
        echo "FAIL: \"$1\" is missing"
        bad=1
    fi
}

input() {
    python3 "$here/input.py" "$1"
}

expect focus
input "sleep 0.1"
name=$(xprop -root _NET_ACTIVE_WINDOW | grep -o '0x[0-9a-f]*')
property() {
    xprop -id "$name" "$1"
}
property _NET_WM_NAME | grep -q 'Fenster ü' || { echo "FAIL: title"; bad=1; }
property WM_CLASS | grep -q '"yx", "yx"' || { echo "FAIL: class"; bad=1; }
property _NET_WM_ICON | grep -q 'Icon (128 x 128)' || { echo "FAIL: icon"; bad=1; }

input "move 660 340; sleep 0.1; move 700 400; sleep 0.1; down 1; up 1; down 3; up 3; down 2; up 2;
    wheel 1; wheel -1; hwheel 1; sleep 0.1"
expect "moved 140 440"
expect "left down 140 440"
expect "left up 140 440"
expect "right down 140 440"
expect "right up 140 440"
expect "middle down 140 440"
expect "wheel 0 -1"
expect "wheel 0 1"
expect "wheel -1 0"

input "keyup 30; sleep 0.2"
input "key 30; keydown 42; key 30; keyup 42; sleep 0.1"
expect "key a"
expect "flags 2"
expect "key A"
expect "flags 0"
input "layout de; key 39; sleep 0.1"
expect "key ö"
input "layout us; keydown 30; sleep 0.8; keyup 30"
expect "key a again"

input "key 35; sleep 0.2; rel 30 0; rel 30 -7; rel 30 0; rel 2000 0; rel -2000 0; sleep 0.1; key 36"
expect "turned 90 -7"
input "rel 5 5; sleep 0.1"
expect "moved 145 435"

input "key 46; sleep 0.1"
expect copied
[ "$("$work/clip" take UTF8_STRING)" = "took copied in yx: ü€" ] || { echo "FAIL: copy"; bad=1; }
[ "$("$work/clip" take TARGETS)" = "took 6 kinds" ] || { echo "FAIL: kinds"; bad=1; }
input "key 47; sleep 0.1"
expect "pasted 16 copied in yx: ü€"
"$work/clip" offer 170000 &
clipboard=$!
sleep 0.2
input "key 47; sleep 0.3"
expect "pasted 170000 (long)"

input "key 33; sleep 0.4"
expect "size 1920x1080"
property _NET_WM_STATE | grep -q FULLSCREEN || { echo "FAIL: full screen"; bad=1; }
input "key 33; sleep 0.4"
expect "size 800x600"

input 'sway [class="yx"] kill'
expect "asked to close"
if wait_until 40 [ ! -e "/proc/$program" ]; then
    program=
fi
if [ $bad = 0 ]; then
    echo "x11 ok"
else
    cut -c1-200 "$work/log" | tail -n 60
fi
exit $bad
