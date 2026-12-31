#!/bin/sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
. "$here/env.sh"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
unset DISPLAY WAYLAND_DISPLAY
export XDG_RUNTIME_DIR="$work" XDG_DATA_HOME="$work"
fake_xdg_open "$work/bin" "$work/opened"
write_bus_config "$work"
failed=0

DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS" timeout 60 "$@" || failed=1
NOTES=1 dbus-run-session --config-file="$work/bus.conf" -- \
    "$here/with_notes.sh" timeout 60 "$@" || failed=1
exit $failed
