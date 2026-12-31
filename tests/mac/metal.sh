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
    nice -n 19 timeout "$1" "$yx" "$work/$name"
}

if [ "$name" = metalwin ]; then
    status=0
    YX_STATS=30 run "${LIMIT:-50}" > "$work/log" 2>&1 || status=$?
    cat "$work/log"
    if ! tail -n 1 "$work/log" | grep -q "pictures a second"; then
        echo "FAIL: the log does not end with how the program ran"
        status=1
    fi
    exit $status
fi

run "${LIMIT:-50}"
if [ "$name" = metal ] && [ -z "${ONLY:-}" ]; then
    ONLY=4096 SWAP=1 YX_VK_CHECK=0 run 20
fi
