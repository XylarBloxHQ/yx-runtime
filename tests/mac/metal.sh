#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

name=${1:-metal}
yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
trap 'stop_screen; rm -rf "$work"' EXIT

python3 metal_lib.py "$work/lib"
compile_objc "$name.m" "$work/$name"

export DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS"
export __GL_SHADER_DISK_CACHE=0
export METAL_LIB="$work/lib"
export YX_METAL=1
export YX_CACHE="${CACHE:-$work/cache}"
export YX_VK_CHECK="${CHECK:-1}"

if [ "$name" = metalwin ]; then
    export WLR_RENDERER="${WLR_RENDERER:-vulkan}"
    start_screen
    export GO="swaymsg -q -s $(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock) workspace"
fi

run() {
    local limit=$1
    shift
    nice -n 19 timeout "$limit" "$yx" "$work/$name" "$@"
}

if [ "$name" = tape ]; then
    run 60 "${SECONDS_EACH:-6}"
    for moment in 4 25 60 110 180 260; do
        status=0
        run 20 9 $moment > "$work/log" 2>&1 || status=$?
        if [ $status != 7 ]; then
            cat "$work/log"
            echo "FAIL: leaving after $moment ms ended with $status"
            exit 1
        fi
    done
    [ -z "${BLIND:-}" ] || exit 0
    export WLR_RENDERER="${WLR_RENDERER:-vulkan}"
    start_screen
    WINDOWS=1 run 60 "${SECONDS_EACH:-6}"
    exit
fi

if [ "$name" = metalwin ]; then
    status=0
    YX_STATS=30 run "${LIMIT:-50}" > "$work/log" 2>&1 || status=$?
    cat "$work/log"
    if ! tail -n 3 "$work/log" | grep -q "pictures a second"; then
        echo "FAIL: the log does not end with how the program ran"
        status=1
    fi
    exit $status
fi

run "${LIMIT:-50}"
if [ "$name" = metal ] && [ -z "${ONLY:-}" ]; then
    ONLY=4096 SWAP=1 YX_VK_CHECK=0 run 20
fi
