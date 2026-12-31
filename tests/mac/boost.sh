#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

here=$PWD
yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
bus=
services=
bad=0

finish() {
    [ -z "$services" ] || kill "$services" 2> /dev/null || true
    [ -z "$bus" ] || kill "$bus" 2> /dev/null || true
    rm -rf "${work:?}"
}
trap finish EXIT INT TERM

compile_objc boost.m "$work/boost"
write_bus_config "$work"
dbus-daemon --config-file="$work/bus.conf" --nofork --nopidfile &
bus=$!
wait_until 40 [ -S "$work/bus" ]
export DBUS_SESSION_BUS_ADDRESS="unix:path=$work/bus"
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$work/bus"

expect() {
    if ! wait_until 40 grep -q -- "$1" "$2"; then
        echo "FAIL: \"$1\" is missing"
        cat "$work/said" "$work/log"
        bad=1
    fi
}

run_with() {
    : > "$work/said"
    python3 "$here/boost.py" "$@" > "$work/said" 2>&1 &
    services=$!
    expect ready "$work/said"
    YX_BOOST=1 "$yx" "$work/boost" > "$work/log" 2>&1
}

without() {
    kill "$services"
    wait "$services" 2> /dev/null || true
    services=
    if grep -q "$1" "$work/said" "$work/log"; then
        echo "FAIL: \"$1\" is there"
        bad=1
    fi
}

run_with power game
expect "HoldProfile performance Roblox is running yx" "$work/said"
expect "RegisterGame [0-9]" "$work/said"
expect "end of HoldProfile" "$work/said"
expect "full power" "$work/log"
expect "GameMode knows" "$work/log"
without FAIL

run_with
without "HoldProfile\|RegisterGame\|power\|GameMode"

YX_BOOST='' DBUS_SYSTEM_BUS_ADDRESS="$NO_SESSION_BUS" "$yx" "$work/boost"
[ $bad != 0 ] || echo "boost ok"
exit $bad
