#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
trap 'stop_screen; rm -rf "$work"' EXIT

door=$work/T.app
other=$work/U.app
home=$work/home
roblox=$home/.local/share/yx/roblox/official/Roblox.app
bad=0

make_programs() {
    mkdir -p "$door/Contents/MacOS" "$other" "$roblox"
    compile_objc door.m "$door/Contents/MacOS/door"
    cp -r "$door/Contents" "$other/"
    cp -r "$door/Contents" "$roblox/"

    write_plist "$door/Contents/Info.plist" \
        CFBundleExecutable door \
        CFBundleIdentifier org.yx.door \
        CFBundleURLSchemes yx-test
    write_plist "$other/Contents/Info.plist" \
        CFBundleExecutable door \
        CFBundleIdentifier org.yx.other
    write_plist "$roblox/Contents/Info.plist" \
        CFBundleShortVersionString 999.0 \
        CFBundleExecutable door \
        CFBundleIdentifier org.yx.door \
        CFBundleURLSchemes yx-test
}

running() {
    python3 -I door.py ask org.yx.door > /dev/null
}

stopped() {
    ! running
}

quit() {
    python3 -I door.py ask org.yx.door quit > /dev/null
    wait_until 100 stopped || echo "the program did not end"
}

open_links() {
    mkfifo "$work/input"
    exec 9<> "$work/input"
    python3 -I door.py leave-dead-socket org.yx.door

    YX_READY=7 YX_TEST_INPUT="$work/input" "$yx" "$door" yx-test:start \
        7> "$work/ready" > "$work/links" 2>> "$work/errors" &
    program=$!
    wait_until 100 test -s "$work/ready" || echo "no window"
    cp "$work/ready" "$work/ready-at-start"
    python3 -I door.py knock org.yx.door
    sleep 0.2
    echo quit >&9
    wait $program || echo "the program ended with $?"
}

restart_from_another_program() {
    "$yx" "$door" > /dev/null 2>> "$work/errors" &
    wait_until 100 running || echo "the program did not start"
    "$yx" "$other" other "$door" > "$work/other" 2>> "$work/errors" || echo "the other one ended with $?"
    quit
}

start_with_the_launcher() {
    touch "$work/first"
    begin=$(date +%s%N)
    HOME=$home XDG_DATA_HOME= XDG_CONFIG_HOME= XDG_CACHE_HOME= DOOR_FIRST="$work/first" \
        timeout --foreground 30 "$yx" roblox:x > "$work/launcher" 2>&1 || echo "the launcher ended with $?"
    launcher_time=$((($(date +%s%N) - begin) / 1000000))
    running || echo "nothing runs after the launcher"
    [ ! -e "$work/first" ] || echo "the first program did not start"
    quit
}

go_back_to_the_last_one() {
    place=${roblox%/*}
    cp -r "$roblox" "$place/.last"
    : > "$roblox/Contents/MacOS/door"
    sed -i.before 's/999\.0/999.1/' "$roblox/Contents/Info.plist"
    HOME=$home XDG_DATA_HOME= XDG_CONFIG_HOME= XDG_CACHE_HOME= \
        timeout --foreground 30 "$yx" roblox:x > "$work/back" 2>&1 || echo "going back ended with $?"
    running || echo "the last Roblox does not run"
    grep -q "Roblox 999.1 " "$place/.bad" || echo "the new Roblox is not marked"
    [ ! -e "$place/.failed" ] || echo "the new Roblox is still there"
    quit
}

fail() {
    bad=1
    echo "FAIL: $1"
    shift
    [ $# = 0 ] || cat "$@"
}

make_programs
export DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS"
start_screen
{
    open_links
    restart_from_another_program
    start_with_the_launcher
    go_back_to_the_last_one
} > "$work/problems" 2>&1

cat > "$work/links-wanted" <<END
begins
link yx-test:start
begun
link yx-test:hello?a=1
again, seen
ends
END
cat > "$work/other-wanted" <<END
running 1
alive org.yx.door
asked 1
gone 1, running 0
again 1, the same 1
END
grep -v '^begins\|^link\|^begun\|^ends' "$work/other" > "$work/other-lines" || true

[ "$(cat "$work/ready-at-start")" = k ] || fail "no sign of the window"
cmp -s "$work/links-wanted" "$work/links" || fail "links" "$work/links"
cmp -s "$work/other-wanted" "$work/other-lines" || fail "ending and starting others" "$work/other"
[ "$launcher_time" -ge 1000 ] || fail "the launcher did not wait for the helper"
[ ! -s "$work/problems" ] || fail "problems" "$work/problems" "$work/launcher"

if [ $bad = 1 ]; then
    cat "$work/errors"
    exit 1
fi
echo "door ok (launcher: $launcher_time ms)"
