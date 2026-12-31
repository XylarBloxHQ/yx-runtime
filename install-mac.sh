#!/bin/sh
set -eu

repo=XylarBloxHQ/yx-runtime
from=${YX_FROM:-https://github.com/$repo/releases/latest/download}
name=io.github.usbstarzz-ux.yx
archive=yx-macos.tar.gz

say() {
    printf '%s\n' "$*"
}

stop() {
    printf 'yx: %s\n' "$*" >&2
    exit 1
}

fetch() {
    curl -fsSL --retry 3 -o "$work/$1" "$from/$1" || stop "$from/$1 cannot be downloaded"
}

is_yx() {
    [ "$(defaults read "$1/Contents/Info" CFBundleIdentifier 2> /dev/null)" = $name ]
}

main() {
    [ "$(uname -s)" = Darwin ] || stop "this is the installer for Macs. The others are at https://github.com/$repo#install"
    [ "$(id -u)" != 0 ] || stop "start this without sudo"
    version=$(sw_vers -productVersion)
    [ "${version%%.*}" -ge 11 ] || stop "yx needs macOS 11 or newer, this is $version"

    apps=/Applications
    [ -w $apps ] || apps=$HOME/Applications
    mkdir -p "$apps"
    [ ! -e "$apps/yx.app" ] || is_yx "$apps/yx.app" || stop "$apps/yx.app is another app, so nothing was installed"

    work=$(mktemp -d "$apps/.yx.XXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    say "Downloading yx"
    fetch $archive
    fetch $archive.sha256
    (cd "$work" && shasum -a 256 -c $archive.sha256 > /dev/null 2>&1) ||
        stop "$archive was damaged on the way, nothing was installed"
    tar -xzf "$work/$archive" -C "$work"
    "$work/yx.app/Contents/MacOS/yx" --version > /dev/null ||
        stop "yx does not start on this Mac. Please report it: https://github.com/$repo/issues"

    rm -rf "${apps:?}/yx.app"
    mv "$work/yx.app" "$apps/yx.app"
    program=$apps/yx.app/Contents/MacOS/yx
    "$program" check || true
    "$program" setup

    say
    say "Done. Open yx from Spotlight or from $apps."
    say "yx updates itself. To install it again, run the same line."
}

main "$@"
