#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS"
bad=0

prepare_home() {
    local contents=$work/$1/.local/share/yx/roblox/official/Roblox.app/Contents
    mkdir -p "$contents/MacOS"
    cp "$work/quit" "$contents/MacOS/quit"
    write_plist "$contents/Info.plist" \
        CFBundleShortVersionString 999.0 \
        CFBundleExecutable quit \
        CFBundleIdentifier "org.yx.$1" \
        CFBundleURLSchemes yx-test
}

ask() {
    python3 -I door.py ask "org.yx.$name" "$1" || true
}

wait_for_answer() {
    local tries=100
    local answer
    while [ $tries -gt 0 ]; do
        answer=$(ask look)
        [ "${answer#* }" != "$1" ] || break
        tries=$((tries - 1))
        sleep 0.05
    done
    echo "$answer"
}

milliseconds() {
    echo $(($(date +%s%N) / 1000000))
}

stop_everything() {
    [ -z "$program" ] || kill "$program" 2> /dev/null || true
    stop_screen
}

in_own_home() (
    name=$1
    program=
    shift
    trap stop_everything EXIT
    start_screen
    export HOME="$work/$name" XDG_CONFIG_HOME= XDG_DATA_HOME= XDG_CACHE_HOME= YX_STILL=1
    roblox=$HOME/.local/share/yx/roblox/official/Roblox.app
    "$@"
)

close_the_program() {
    local begin=$(milliseconds)
    local status=0
    QUIT_WAY=$1 timeout -k 2 25 "$yx" "$roblox" > "$work/$name.txt" 2>&1 &
    program=$!
    if [ "$1" = 0 ]; then
        wait_for_answer kw > /dev/null
        SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock) swaymsg '[title=".*"] kill' > /dev/null
    elif [ "$1" = 5 ]; then
        wait_for_answer kw > /dev/null
        kill -TERM "$(ask look | cut -d ' ' -f 1)" || true
    fi
    wait $program || status=$?
    local seconds=$((($(milliseconds) - begin) / 5000 * 5))
    echo "exit $status after $seconds" >> "$work/$name.txt"
}

start_running_program() {
    case $name in
        hidden) QUIT_WAY=4 "$yx" "$roblox" > /dev/null 2>&1 & ;;
        stuck) QUIT_WAY=3 "$yx" "$roblox" > /dev/null 2>&1 & ;;
        open) "$yx" "$roblox" > /dev/null 2>&1 & ;;
        old) python3 -I door.py answer-like-an-old-version org.yx.old & ;;
        ended) python3 -I door.py end-without-an-answer org.yx.ended & ;;
    esac
    program=$!
}

press_enter() {
    echo key 28 >&9
}

play_with_the_launcher() {
    local wanted=$1
    local command=$2
    local status=0
    start_running_program
    local before=$(wait_for_answer "$wanted")

    mkfifo "$work/$name.input"
    exec 9<> "$work/$name.input"
    YX_TEST_INPUT="$work/$name.input" timeout --foreground 25 "$yx" $command > "$work/$name.log" 2>&1 &
    launcher=$!
    case $name in
        open)
            sleep 1
            press_enter
            sleep 0.8
            grim "$work/open.png"
            ;;
        old)
            sleep 2.5
            grim "$work/old.png"
            press_enter
            ;;
    esac
    wait $launcher || status=$?

    local after=$(ask look)
    local process=new
    [ "${before% *}" != "${after% *}" ] || process=same
    echo "${before#* } launcher $status, then ${after#* } $process" > "$work/$name.txt"
    ask quit > /dev/null
    wait_for_answer gone > /dev/null
}

expect() {
    local result=$(paste -sd '|' "$work/$1.txt" 2> /dev/null)
    [ "$result" != "$2" ] || return 0
    bad=1
    echo "FAIL $1: $result"
    echo "     want: $2"
    cat "$work/$1.errors" "$work/$1.log" 2> /dev/null | head -n 5
}

compile_objc quit.m "$work/quit"
for name in close0 close1 close2 close3 close5 close6 hidden stuck old open ended; do
    prepare_home $name
done
for way in 0 1 2 3 5 6; do
    in_own_home "close$way" close_the_program $way > "$work/close$way.errors" 2>&1 &
done
in_own_home hidden play_with_the_launcher kn play > "$work/hidden.errors" 2>&1 &
in_own_home stuck play_with_the_launcher ke play > "$work/stuck.errors" 2>&1 &
in_own_home old play_with_the_launcher k play > "$work/old.errors" 2>&1 &
in_own_home open play_with_the_launcher kw "" > "$work/open.errors" 2>&1 &
in_own_home ended play_with_the_launcher kw play > "$work/ended.errors" 2>&1 &
wait
[ -z "${SHOT:-}" ] || cp "$work"/*.png "$SHOT/"

too_slow="yx: the program wanted to finish something before it ends, but did not in 15 seconds"
expect close0 "up|close?|last|quit? later|ready|ends|exit 0 after 0"
expect close1 "up|close?|closed|last|quit? later|ready|ends|exit 0 after 0"
expect close2 "up|quit? later|ready|ends|exit 0 after 0"
expect close3 "up|close?|closed|last|quit? later|$too_slow|ends|exit 0 after 15"
expect close5 "up|signal|quit? yes|ends|exit 0 after 0"
expect close6 "goes on|exit 0 after 0"
expect hidden "kn launcher 0, then kw new"
expect stuck "ke launcher 0, then kw new"
expect old "k launcher 0, then kw new"
expect open "kw launcher 0, then kw same"
expect ended "kw launcher 0, then kw new"
[ $bad = 1 ] || echo "quit ok"
exit $bad
