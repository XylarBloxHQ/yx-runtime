#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
servers=
trap 'stop_screen; kill $servers 2> /dev/null || true; [ -n "${KEEP:-}" ] || rm -rf "$work"' EXIT

compile_objc near.m "$work/near"
python3 near.py serve > "$work/situations" &
servers=$!
wait_until 100 grep -q "^site" "$work/situations"
YX_GAMES=$(sed -n "s/^site //p" "$work/situations")
export YX_GAMES
write_bus_config "$work"
start_screen

play() {
    local name=$1 place=$2 known=$3 seconds=$4 how=$5
    shift 5
    local app=$work/$name.app/Contents
    local home=$work/$name
    local logs=$home/Library/Logs/Roblox
    mkdir -p "$app/MacOS" "$logs"
    cp "$work/near" "$app/MacOS/near"
    write_plist "$app/Info.plist" CFBundleExecutable near \
        CFBundleIdentifier "org.yx.near.$name" CFBundleURLSchemes roblox
    sed "s|path=.*/bus<|path=$home/bus<|" "$work/bus.conf" > "$home/bus.conf"
    mkdir -p -m 700 "$home/yx"
    local now=$(date +%s)
    for server in $(echo "$known" | tr , ' '); do
        [ "$server" = - ] || echo "$place ${server%:*} ${server#*:} $now" >> "$home/yx/servers"
    done
    local choice=near
    [ "$name" != off ] || choice=any
    XDG_DATA_HOME=$home YX_HOME=$home YX_SERVERS=$choice \
        dbus-run-session --config-file="$home/bus.conf" -- ./with_notes.sh \
        timeout 20 "$yx" "$app/MacOS/near" \
        "$logs/1_Player_2_last.log" "$place" "$name" "$seconds" "$how" "$@" > "$work/$name.log" 2>&1
}

running=
while read -r line; do
    [ "${line%% *}" != site ] || continue
    play $line &
    running="$running $!"
done < "$work/situations"
wait $running || true
python3 near.py check "$work"
