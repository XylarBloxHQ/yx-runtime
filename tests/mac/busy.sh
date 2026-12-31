#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
program=
hands=
bad=0

finish() {
    [ -z "$program" ] || kill "$program" 2> /dev/null || true
    [ -z "$hands" ] || kill "$hands" 2> /dev/null || true
    stop_screen
    rm -rf "${work:?}"
}
trap finish EXIT INT TERM

compile_objc busy.m "$work/busy"
export DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS" YX_AUDIO=null
start_screen

mkfifo "$work/input"
python3 input.py < "$work/input" &
hands=$!
exec 8> "$work/input"
input() {
    echo "$1" | tr ';' '\n' >&8
}

"$yx" "$work/busy" "${BUSY:-4}" > "$work/log" 2>&1 &
program=$!

said() {
    grep -aq -- "$1" "$work/log"
}

expect() {
    if ! wait_until 200 said "$1"; then
        echo "FAIL: \"$1\" is missing"
        bad=1
    fi
}

expect ready
input "move 660 340; sleep 0.3; move 700 400; sleep 0.3; key 30"
expect busy
input "shake ${SHAKE:-3.5} ${SPEED:-16000} ${BUNDLE:-8}; move 900 500; down 1; up 1"
expect "free again"
expect "down at 900 580, moved before"
kill -0 "$program" 2> /dev/null || {
    echo "FAIL: the program is gone"
    bad=1
}
cat "$work/log"
[ -z "${TIMES:-}" ] || for process in "$program" "$hands" "$SCREEN_PID"; do
    for thread in /proc/"$process"/task/*; do
        sed -E 's/^[0-9]+ \((.*)\) (.*)$/\1|\2/' "$thread/stat" | awk -F'|' '{split($2, n, " "); if (n[12] + n[13] > 4) print $1, "own", n[12] / 100, "system", n[13] / 100}'
    done
done
exit $bad
