#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
servers=
trap 'kill $servers 2> /dev/null || true; rm -rf "$work"' EXIT

compile_objc far.m "$work/far"
python3 -I far.py serve > "$work/ports" &
servers=$!
wait_until 100 test -s "$work/ports"

write_bus_config "$work"
unset DISPLAY WAYLAND_DISPLAY
export XDG_RUNTIME_DIR="$work" XDG_DATA_HOME="$work"
dbus-run-session --config-file="$work/bus.conf" -- ./with_notes.sh \
    timeout 20 "$yx" "$work/far" $(cat "$work/ports") > "$work/log" 2>&1 || true
python3 -I far.py check "$work/log"
