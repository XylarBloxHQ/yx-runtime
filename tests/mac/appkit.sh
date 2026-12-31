#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

name=${1:-appkit}
yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

bundle=$work/T.app/Contents
mkdir -p "$bundle/MacOS" "$bundle/Resources"
compile_objc "$name.m" "$bundle/MacOS/$name"
python3 nib.py "$bundle/Resources/MainMenu.nib" "$bundle/Resources/Panel.nib"
write_plist "$bundle/Info.plist" \
    CFBundleExecutable "$name" \
    CFBundleIdentifier org.yx.test \
    CFBundleName Test \
    NSMainNibFile MainMenu \
    NSPrincipalClass NSApplication

fake_xdg_open "$work/bin" "$work/opened"
mkfifo "$work/input"
export OPENED="$work/opened"
export YX_TEST_INPUT="$work/input"
export DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS"
export XDG_DATA_HOME="$work/data"

timeout "${LIMIT:-30}" ./screen.sh env -u TMPDIR "$yx" "$bundle/MacOS/$name"
if [ -f "$work/opened" ] && [ "$(sort -u "$work/opened.folder")" != none ]; then
    echo "FAIL: the browser got the Mac programs' temporary folder"
    exit 1
fi
