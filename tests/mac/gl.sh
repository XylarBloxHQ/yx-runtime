#!/bin/sh
set -u
cd "$(dirname "$0")" || exit
. ./env.sh

yx=$(realpath "${YX:-../../target/release/yx}")
shaders=$HOME/.local/share/yx/roblox/official/Roblox.app/Contents/Resources/shaders
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
unset WAYLAND_DISPLAY DISPLAY
bad=0

run() {
    local name=$1
    shift
    output=$(nice -n 19 timeout 300 "$yx" "$work/$name" "$@" 2>&1)
    status=$?
    if [ $status = 0 ]; then
        echo "ok   $name: $(echo "$output" | tail -n 1)"
    else
        echo "FAIL $name (exit $status)"
        echo "$output"
        bad=1
    fi
}

test_gl() {
    compile_objc gl.m "$work/gl" && run gl || bad=1
    if [ -f "$shaders/shaders_glsl3.pack" ]; then
        compile_objc glpack.m "$work/glpack" && run glpack "$shaders/shaders_glsl3.pack" || bad=1
    fi
}

test_audio() {
    compile_objc audio.m "$work/audio" || bad=1
    YX_AUDIO=null run audio
}

test_pad() {
    compile_objc pad.m "$work/pad" -fno-objc-arc || bad=1
    ./pad.sh "$work/pads"
    YX_INPUT="$work/pads/empty" run pad
    YX_INPUT="$work/pads" run pad
}

for name in ${*:-gl audio pad}; do
    "test_$name"
done
exit $bad
