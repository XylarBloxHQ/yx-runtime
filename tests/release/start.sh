#!/bin/bash
set -eu
cd "$(dirname "$0")/../.."

compiler=llvm-mingw-20261215-ucrt-ubuntu-22.04-aarch64
files=$(realpath "$1")
work=$(mktemp -d)
bad=0

fail() {
    echo "FAIL: $*"
    bad=1
}

prepare() {
    sudo apt-get update
    sudo apt-get install -y --no-install-recommends curl grim imagemagick libwayland-egl1 \
        mesa-vulkan-drivers sway vulkan-tools xwayland
    mkdir -p "$YX_TOOLS"
    curl -fsSL "https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/$compiler.tar.xz" |
        tar -xJ -C "$YX_TOOLS"
    mv "$YX_TOOLS/$compiler" "$YX_TOOLS/llvm-mingw"
    rustup target add aarch64-apple-darwin
}

page_is_there() {
    local part=60x30+1060+450
    grim "$work/page.png"
    white=$(convert "$work/page.png" -crop $part -format '%[fx:mean]' info:)
    around=$(convert "$work/page.png" -resize 1x1 -format '%[fx:mean]' info:)
    awk "BEGIN { exit !($white > 0.9 && $around < 0.5) }"
}

open_roblox() {
    . tests/mac/env.sh
    export WLR_RENDERER=pixman YX_AUDIO=null YX_VK_SOFT=1 DBUS_SESSION_BUS_ADDRESS=$NO_SESSION_BUS
    start_screen
    trap stop_screen EXIT
    local begun=$SECONDS
    "$yx" play > "$work/launcher.log" 2>&1 || fail "the launcher ended with $?"
    echo "Roblox opened its window after $((SECONDS - begun)) seconds, the download included"
    for _ in $(seq 60); do
        ! page_is_there || break
        sleep 2
    done
    page_is_there || fail "the sign-in page is not there"
    echo "The button is $white bright, the page $around, after $((SECONDS - begun)) seconds"
    grep -a "^yx: " "$work/launcher.log" | head -n 5 || true
    "$yx" report
    [ -z "${PICTURE:-}" ] || cp "$work/page.png" "$PICTURE"
    stop_screen
}

export YX_TOOLS=$HOME/.cache/yx-tools
prepare
lscpu | grep -E "Model name|Flags|^CPU\(s\)"
YX_SCRIPTS=file://$PWD YX_FROM=file://$files sh install-arm.sh
yx=$HOME/.local/bin/yx
"$yx" --version

export PROCESSOR=arm64 MAC_SYSROOT=$(rustc --print sysroot) YX=$yx
sh tests/mac/build.sh
sh tests/run.sh || fail "tests/run.sh"
sh tests/old_kernel.sh || fail "tests/old_kernel.sh"

open_roblox
[ $bad = 0 ] && echo "arm ok"
exit $bad
