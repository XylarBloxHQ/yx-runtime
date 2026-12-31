#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/../.."

system=$(uname -s)
processor=$(uname -m)
release=20261215
compiler=llvm-mingw-$release-ucrt-ubuntu-22.04-$processor
files=$(realpath "$1")
work=$(mktemp -d)
bad=0

fail() {
    echo "FAIL: $*"
    bad=1
}

prepare_linux() {
    sudo apt-get update
    sudo apt-get install -y --no-install-recommends curl grim imagemagick libwayland-egl1 \
        mesa-vulkan-drivers sway vulkan-tools xwayland
    curl -fsSL "https://github.com/mstorsjo/llvm-mingw/releases/download/$release/$compiler.tar.xz" |
        tar -xJ -C "$YX_TOOLS"
    mv "$YX_TOOLS/$compiler" "$YX_TOOLS/llvm-mingw"
    rustup target add "$processor-apple-darwin"
    lscpu | grep -E "Model name|^CPU\(s\)"
    ldd --version | head -n 1
}

prepare_freebsd() {
    pkg install -y ImageMagick7-nox11 grim sway
    freebsd-version
    sysctl hw.model hw.ncpu
    export XDG_RUNTIME_DIR=$work LLD=none
}

test_the_runtime() {
    MAC_SYSROOT=$(rustc --print sysroot)
    PROCESSOR=${processor/aarch64/arm64}
    export MAC_SYSROOT PROCESSOR YX=$yx WINDOWS=no
    sh tests/mac/build.sh
    sh tests/run.sh || fail "tests/run.sh"
    sh tests/old_kernel.sh || fail "tests/old_kernel.sh"
}

page_is_there() {
    grim "$work/page.png"
    button=$(convert "$work/page.png" -crop 340x160+790+380 +repage -scale '1x32!' \
        -format '%[fx:maxima]' info: 2> /dev/null)
    around=$(convert "$work/page.png" -resize 1x1 -format '%[fx:mean]' info: 2> /dev/null)
    awk "BEGIN { exit !($button > 0.9 && $around < 0.5) }"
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
    echo "The button is $button bright, the page $around, after $((SECONDS - begun)) seconds"
    sleep 5
    grim "${PICTURE:-$work/page.png}"
    cat "$work/launcher.log"
    "$yx" report
}

export YX_TOOLS=$HOME/.cache/yx-tools YX_SCRIPTS=file://$PWD YX_FROM=file://$files
mkdir -p "$YX_TOOLS"
case "$system $processor" in
    FreeBSD*)
        prepare_freebsd
        sh install-bsd.sh
        ;;
    "Linux aarch64")
        prepare_linux
        sh install-arm.sh
        ;;
    Linux*)
        prepare_linux
        sh install.sh
        ;;
esac
yx=$HOME/.local/bin/yx
"$yx" --version

[ "$system" != Linux ] || test_the_runtime
open_roblox
[ $bad = 0 ] && echo "start ok"
exit $bad
