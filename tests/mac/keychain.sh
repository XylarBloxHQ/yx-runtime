#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
. "$here/env.sh"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -m 700 "$work/run" "$work/home"

in_new_home() {
    env -u DISPLAY -u WAYLAND_DISPLAY -u GNOME_KEYRING_CONTROL -u SSH_AUTH_SOCK \
        HOME="$work/home" \
        XDG_DATA_HOME="$work/home/data" \
        XDG_CONFIG_HOME="$work/home/config" \
        XDG_CACHE_HOME="$work/home/cache" \
        XDG_RUNTIME_DIR="$work/run" \
        "$@"
}

echo "== without a password store"
in_new_home env KEYCHAIN_TEST=file DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS" "$@"

if ! command -v gnome-keyring-daemon > /dev/null; then
    echo "gnome-keyring is not here, so the other half was not tested"
    exit 0
fi

echo "== with GNOME Keyring"
write_bus_config "$work"
in_new_home env KEYCHAIN_TEST=service \
    dbus-run-session --config-file="$work/bus.conf" -- "$here/with_keyring.sh" "$@"
