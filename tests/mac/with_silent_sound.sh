#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
. "$here/env.sh"
logs=$XDG_RUNTIME_DIR

has_default_device() {
    pw-dump 2> /dev/null | grep -q default.audio.sink
}

give_up() {
    echo "$1"
    cat "$logs"/*.log
    exit 1
}

pipewire -c "$here/pipewire.conf" > "$logs/pipewire.log" 2>&1 &
wait_until 100 test -S "$logs/pipewire-0" || give_up "PipeWire did not start"
wireplumber -p policy > "$logs/wireplumber.log" 2>&1 &
wait_until 120 has_default_device || give_up "no default device"

if pw-dump | grep -q 'alsa_output\|alsa_input'; then
    echo "the private PipeWire sees real devices, not going on"
    exit 1
fi
"$@"
