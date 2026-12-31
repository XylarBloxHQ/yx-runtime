#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

yx=$(realpath "${YX:-../../target/release/yx}")
headers=${OPENXR:-$YX_TOOLS/openxr/include}
work=$(mktemp -d)
trap 'stop_screen; rm -rf "$work"' EXIT

[ ! -d "$headers" ] || export CPATH="$headers"
cc -std=gnu11 -O1 -shared -fPIC -Wno-incompatible-pointer-types headset.c -o "$work/standin.so" -lm
python3 metal_lib.py "$work/lib"
compile_objc headset.m "$work/program"
cat > "$work/standin.json" <<END
{"file_format_version": "1.0.0", "runtime": {"name": "Stand-in", "library_path": "./standin.so"}}
END
: > "$work/notes"
export HEADSET_NOTES="$work/notes" HEADSET_ORDERS="$work/orders" XR_RUNTIME_JSON="$work/standin.json"
export METAL_LIB="$work/lib" YX_METAL=1 YX_VR=on YX_CACHE="$work/cache" YX_AUDIO=null
export YX_VK_CHECK="${CHECK:-1}" DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS"
export WLR_RENDERER="${WLR_RENDERER:-vulkan}"
start_screen

cat > "$work/wanted" <<END
instance for yx
state idle
state ready
chain 64x64 format 50
state synchronized
state visible
state focused
chain 640x480 format 50
picture 64x64 dark dark dark dark
screen at 0.25 0.50 -2.50 turned 0.00 size 2.53 1.90
picture 640x480 red green blue white
== controllers
shake /user/hand/left/output/haptic 0.80
still /user/hand/left/output/haptic
== another size
chain 800x450 format 50
screen at 0.25 0.50 -2.50 turned 0.00 size 3.20 1.80
picture 800x450 red green blue white
chain 1920x1080 format 50
picture 1920x1080 red green blue white
== another room
screen at -2.25 0.50 0.00 turned 1.57 size 3.20 1.80
== both sticks
screen at 0.25 0.50 -2.50 turned 0.00 size 3.20 1.80
== pause
state visible
state synchronized
state stopping
state idle
== back
state ready
state synchronized
state visible
state focused
== lost
session closed
END

run() {
    nice -n 19 timeout "${LIMIT:-60}" "$yx" "$work/program" > "$work/log" 2>&1 && return
    bad=1
    echo "FAIL: the program ended badly"
    cat "$work/log"
}

expect() {
    grep -q "$1" "$work/log" && return
    bad=1
    echo "FAIL: yx does not say \"$1\""
    cat "$work/log"
}

play() {
    : > "$work/notes"
    : > "$work/orders"
    run
    expect "yx: VR: Stand-in"
    expect "yx: VR: the headset is gone, so Roblox goes on without the headset"
    diff "$work/wanted" "$work/notes" || bad=1
    if grep "vulkan:" "$work/log"; then
        bad=1
    fi
}

bad=0
play
software=$YX_TOOLS/mesa/icd/lvp_icd.x86_64.json
if [ -f "$software" ]; then
    export VK_ADD_DRIVER_FILES="$software" LD_LIBRARY_PATH="$YX_TOOLS/mesa/lib" YX_VK_SOFT=1
    for card in 0 1; do
        HEADSET_CARD=$card play
        grep "the headset is at" "$work/log"
    done
    unset VK_ADD_DRIVER_FILES LD_LIBRARY_PATH YX_VK_SOFT
fi

export HEADSET_MISSING=1
run
expect "yx: VR: Stand-in finds no headset, so Roblox goes on without the headset"
export XR_RUNTIME_JSON="$work/nothing.json"
run
expect "yx: VR: no VR software is set up here"
[ $bad != 0 ] || echo "headset: all as expected"
exit $bad
