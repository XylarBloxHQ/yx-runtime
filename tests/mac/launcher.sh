#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
. "$here/env.sh"
. "$here/controls.sh"

script=$(realpath "$1")
shift
yx=$(realpath "${YX:-$here/../../target/release/yx}")
home=${LAUNCHER_HOME:-$here/../../target/launcher-home}

app() {
    pgrep -f "^$yx $home/.*Roblox(Player)?\.app" | head -n 1
}

runs() {
    kill -0 "$launcher" 2> /dev/null
}

quit_everything() {
    tries=0
    while runs || [ -n "$(app)" ]; do
        [ $tries -lt 40 ] || break
        [ $((tries % 10)) != 0 ] || say quit
        tries=$((tries + 1))
        sleep 0.1
    done
    process=$(app)
    if [ -n "$process" ]; then
        echo "Roblox did not quit"
        kill -9 "$process"
    fi
    if runs; then
        echo "the launcher did not quit"
        kill "$launcher"
    fi
}

prepare_output
mkdir -p "$home"
home=$(realpath "$home")
trap stop_screen EXIT INT TERM
start_screen
export HOME="$home"
export XDG_CONFIG_HOME="$home/.config"
export XDG_DATA_HOME="$home/.local/share"
export XDG_CACHE_HOME="$home/.cache"

in_sandbox "$yx" "$@" > "$OUT/log" 2>&1 &
launcher=$!
set +e
. "$script"
set -e

quit_everything
status=0
wait "$launcher" || status=$?
echo "launcher exit $status"
