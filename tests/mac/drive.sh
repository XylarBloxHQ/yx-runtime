#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
. "$here/env.sh"
. "$here/controls.sh"

script=$(realpath "$1")
shift
yx=$(realpath "$here/../../target/release/yx")
roblox=${APP:-$HOME/.local/share/yx/roblox/official/Roblox.app}

app() {
    pgrep -f "^$yx .*Roblox(Player)?\.app$" | tail -n 1
}

app_ended() {
    ! kill -0 "$sandbox" 2> /dev/null
}

processor_time() {
    awk '{ print $14 + $15 }' "/proc/$1/stat"
}

stats() {
    process=$(app)
    before=$(processor_time "$process")
    sleep 3
    after=$(processor_time "$process")
    memory=$(awk '/VmRSS|RssAnon/ { printf "%s %d MB  ", $1, $2 / 1024 }' "/proc/$process/status")
    threads=$(ls "/proc/$process/task" | wc -l)
    echo "$1: cpu $(((after - before) / 3))% of a core, $memory threads $threads"
    ps -L -o pcpu,comm --no-headers -p "$process" | sort -rn | head -n 5 | paste -sd ' '
}

prepare_output
home=${APP_HOME:-$OUT/home}
mkdir -p "$home"
renice -n 5 $$ > /dev/null
trap stop_screen EXIT INT TERM
start_screen

in_sandbox HOME="$home" YX_HOME="$home" "$@" "$yx" "$roblox" > "$OUT/log" 2>&1 &
sandbox=$!
set +e
. "$script"
set -e

say quit
if ! wait_until 80 app_ended; then
    echo "did not quit by itself"
    kill -9 "$sandbox"
fi
status=0
wait "$sandbox" || status=$?
echo "exit $status"
