#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
servers=
trap 'kill $servers 2> /dev/null || true; rm -rf "$work"' EXIT
export DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS"
pictures=${SHOT:-$work}
bad=0

serve() {
    local name=$1
    shift
    python3 -I "$@" > "$work/$name" 2> /dev/null &
    servers="$servers $!"
    wait_until 100 test -s "$work/$name"
}

prepare_home() {
    local data=$work/$1/.local/share/yx
    local contents=$data/roblox/official/Roblox.app/Contents
    local logs=$data/home/Library/Logs/Roblox
    mkdir -p "$contents/MacOS" "$logs" "$work/$1/.config/yx"
    mkdir -p "$data/tmp/Roblox/ContentProvider_1" "$data/tmp/Roblox/rbx-storage/00"
    cp "$work/program" "$contents/MacOS/start"
    write_plist "$contents/Info.plist" \
        CFBundleShortVersionString 999.0 \
        CFBundleExecutable start \
        CFBundleIdentifier "org.yx.$1" \
        CFBundleURLSchemes roblox
    echo "1 [FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:5, universeid:77, x:1" \
        > "$logs/0.1_Player_1_last.log"
    echo "start = $2" > "$work/$1/.config/yx/settings"
}

stop_everything() {
    python3 -I door.py ask "org.yx.$name" quit > /dev/null 2>&1 || true
    kill "$launcher" 2> /dev/null || true
    stop_screen
}

in_own_home() (
    name=$1
    launcher=
    shift
    trap stop_everything EXIT
    start_screen
    export HOME="$work/$name" XDG_CONFIG_HOME= XDG_DATA_HOME= XDG_CACHE_HOME= YX_STILL=1
    unset TMPDIR
    log=$HOME/.local/share/yx/logs/roblox.log
    mkfifo "$work/$name.input"
    exec 9<> "$work/$name.input"
    "$@" > "$work/$name.txt"
)

open_yx() {
    YX_TEST_INPUT="$work/$name.input" timeout 40 "$yx" "$@" > "$work/$name.log" 2>&1 &
    launcher=$!
}

launcher_runs() {
    kill -0 "$launcher" 2> /dev/null
}

launcher_ends() {
    ! launcher_runs
}

app_says() {
    grep -qs "$1" "$log"
}

app_is_gone() {
    case $(python3 -I door.py ask "org.yx.$name" look 2> /dev/null || echo gone) in
        *gone) return 0 ;;
        *) return 1 ;;
    esac
}

tell() {
    echo "$*" >&9
}

click() {
    tell move "$1" "$2"
    sleep 0.2
    tell down 1
    tell up 1
    sleep 0.3
}

open_tab() {
    tell key "$2"
    picture "$1"
}

picture() {
    sleep 0.4
    grim "$pictures/start-$1.png"
}

check() {
    if "$@"; then echo "$*: yes"; else echo "$*: no"; fi
}

both() {
    open_yx
    wait_until 160 app_says begun || true
    check app_says begun
    sleep 1
    check launcher_runs
    picture both
    python3 -I door.py ask "org.yx.$name" quit > /dev/null
    check wait_until 100 app_is_gone
    sleep 1
    check launcher_runs
    tell key 28
    check wait_until 100 app_says begun
    sleep 0.5
    check launcher_runs
    python3 -I door.py ask "org.yx.$name" quit > /dev/null
    wait_until 100 app_is_gone
    tell quit
    check wait_until 100 launcher_ends
}

only_roblox() {
    open_yx
    check wait_until 200 launcher_ends
    check app_says begun
    check app_says link
    local folder=$HOME/.local/share/yx/tmp/
    app_says "temporary files in $folder and $folder" && echo "temporary files lie on the disk"
    ls "$folder/Roblox"
}

only_the_launcher() {
    open_yx launcher
    sleep 2
    picture launcher
    check app_says begun
    check no_desktop_registration
    open_tab graphics 3
    click 777 480
    open_tab system 6
    click 555 180
    grep -E "^(graphics|vr|start) " "$HOME/.config/yx/settings"
    click 721 321
    open_tab speed 4
    click 525 175
    grep -E "^(graphics|fps|vr) " "$HOME/.config/yx/settings"
    open_tab online 5
    click 710 180
    grep -E "^servers " "$HOME/.config/yx/settings"
    picture chosen
    tell quit
    check wait_until 100 launcher_ends
}

no_desktop_registration() {
    [ ! -e "$HOME/.local/share/applications/yx.desktop" ] &&
        [ ! -e "$HOME/.config/mimeapps.list" ]
}

without_roblox() {
    export https_proxy=http://127.0.0.1:9 no_proxy=
    open_yx
    sleep 2
    check launcher_runs
    check no_desktop_registration
    check app_says begun
    check test ! -e "$HOME/.local/share/yx/roblox/official/Roblox.app"
    tell quit
    check wait_until 100 launcher_ends
}

back_to_the_last_game() {
    open_yx
    sleep 2
    click 372 258
    check wait_until 160 app_says "link roblox://placeId=4242"
    check wait_until 100 launcher_ends
}

title_is_bright() {
    local brightest='import sys; sys.exit(max(sys.stdin.buffer.read()[15:]) < 240)'
    grim -t ppm -g "728,292 120x32" - | python3 -I -c "$brightest"
}

sleeps() {
    local before
    before=$(cut -d ' ' -f 14 "/proc/$(pgrep -P "$launcher")/stat")
    sleep 2
    [ $(($(cut -d ' ' -f 14 "/proc/$(pgrep -P "$launcher")/stat") - before)) -lt 10 ]
}

pages_that_slide_in() {
    unset YX_STILL
    open_yx launcher
    sleep 2
    for number in 3 4 5 6; do
        tell key $number
        sleep 0.8
        check title_is_bright
    done
    check sleeps
    tell quit
    check wait_until 100 launcher_ends
}

expect() {
    printf '%s\n' "$2" > "$work/$1.wanted"
    diff "$work/$1.wanted" "$work/$1.txt" > "$work/$1.difference" 2>&1 && return
    bad=1
    echo "FAIL $1"
    cat "$work/$1.difference" "$work/$1.errors" "$work/$1.log" 2> /dev/null | head -n 20
}

renew() {
    local program=$work/$1-yx
    cp "$yx" "$program"
    HOME="$work/$1" XDG_DATA_HOME= XDG_CONFIG_HOME= YX_FROM=$(cat "$work/$1-site") \
        "$program" update yx "${@:2}" > "$work/$1.txt" 2>&1 || echo "exit $?" >> "$work/$1.txt"
    "$program" --version | cut -d ' ' -f 1-2 >> "$work/$1.txt"
    find "$work" -name ".yx-new*" >> "$work/$1.txt"
}

compile_objc start.m "$work/program"
serve games games.py 90
serve good-site releases.py
serve damaged-site releases.py damaged
YX_GAMES=$(cat "$work/games")
YX_FROM=http://127.0.0.1:9
export YX_GAMES YX_FROM
prepare_home both both
prepare_home roblox roblox
prepare_home launcher both
prepare_home last launcher
prepare_home slide launcher
mkdir -p "$work/missing/.config/yx"
echo "start = roblox" > "$work/missing/.config/yx/settings"
in_own_home both both > "$work/both.errors" 2>&1 &
first=$!
in_own_home roblox only_roblox > "$work/roblox.errors" 2>&1 &
second=$!
in_own_home launcher only_the_launcher > "$work/launcher.errors" 2>&1 &
third=$!
in_own_home last back_to_the_last_game > "$work/last.errors" 2>&1 &
fourth=$!
in_own_home slide pages_that_slide_in > "$work/slide.errors" 2>&1 &
fifth=$!
in_own_home missing without_roblox > "$work/missing.errors" 2>&1 &
sixth=$!
cp "$work/good-site" "$work/quiet-site"
renew quiet quietly
renew good
renew damaged
for job in $first $second $third $fourth $fifth $sixth; do
    wait "$job" || true
done

version=$("$yx" --version | cut -d ' ' -f 1-2)
expect both "app_says begun: yes
launcher_runs: yes
wait_until 100 app_is_gone: yes
launcher_runs: yes
wait_until 100 app_says begun: yes
launcher_runs: yes
wait_until 100 launcher_ends: yes"
expect roblox "wait_until 200 launcher_ends: yes
app_says begun: yes
app_says link: no
temporary files lie on the disk
rbx-storage"
expect launcher "app_says begun: no
no_desktop_registration: yes
graphics = opengl
vr = off
start = roblox
graphics = auto
fps = 60
vr = on
servers = any
wait_until 100 launcher_ends: yes"
expect last "wait_until 160 app_says link roblox://placeId=4242: yes
wait_until 100 launcher_ends: yes"
expect slide "title_is_bright: yes
title_is_bright: yes
title_is_bright: yes
title_is_bright: yes
sleeps: yes
wait_until 100 launcher_ends: yes"
expect missing "launcher_runs: yes
no_desktop_registration: yes
app_says begun: no
test ! -e $work/missing/.local/share/yx/roblox/official/Roblox.app: yes
wait_until 100 launcher_ends: yes"
expect quiet "$version"
expect good "yx 99.0.0 is installed.
yx 99.0.0"
expect damaged "yx: The new yx was damaged on the way.
exit 1
$version"
[ $bad != 0 ] || echo "start: all as expected"
exit $bad
