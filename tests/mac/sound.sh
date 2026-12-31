#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
. "$here/env.sh"

work=$(mktemp -d "${XDG_RUNTIME_DIR:-/tmp}/yx-sound.XXXXXX")
trap 'rm -rf "$work"' EXIT

if [ "${1:-}" = -- ]; then
    shift
else
    name=${1:-audio}
    compile_objc "$here/$name.m" "$work/$name"
    set -- "$(realpath "${YX:-$here/../../target/release/yx}")" "$work/$name"
fi

timeout "${LIMIT:-60}" bwrap --dev-bind / / \
    --tmpfs /dev/snd \
    --unshare-pid \
    --proc /proc \
    --die-with-parent \
    env -u YX_AUDIO \
    XDG_RUNTIME_DIR="$work" \
    PIPEWIRE_RUNTIME_DIR="$work" \
    XDG_STATE_HOME="$work/state" \
    XDG_CONFIG_HOME="$work/config" \
    XDG_DATA_HOME="$work/data" \
    DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS" \
    "$here/with_silent_sound.sh" "$@"
