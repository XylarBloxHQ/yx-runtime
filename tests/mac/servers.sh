#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh
. ./controls.sh

yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
site=
trap 'stop_screen; kill $site 2> /dev/null || true; rm -rf "$work"' EXIT
OUT=${SHOT:-$work}

app=$work/T.app/Contents
mkdir -p "$app/MacOS" "$OUT"
compile_objc servers.m "$app/MacOS/servers"
write_plist "$app/Info.plist" \
    CFBundleExecutable servers \
    CFBundleIdentifier org.yx.servers \
    CFBundleURLSchemes roblox
fake_xdg_open "$work/bin" "$work/opened"

python3 -I games.py 40 > "$work/site" 2> "$work/asked" &
site=$!
wait_until 100 test -s "$work/site"
YX_GAMES=$(cat "$work/site")
export YX_GAMES HOME="$work" XDG_DATA_HOME="$work" DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS"

start_screen
open_controls "$work/input"
YX_TEST_INPUT="$work/input" timeout 40 "$yx" "$work/T.app" > "$work/said" 2> "$work/errors" &
wait_until 100 grep -q begun "$work/said"

said() {
    grep -q "$1" "$work/said"
}

asked_all() {
    [ "$(grep -c "^asked .*$1" "$work/asked")" -ge "$2" ]
}

visit() {
    python3 -I door.py link org.yx.servers roblox:visit
    wait_until 100 asked_all "servers/Public" "$1"
    sleep 0.4
}

visit 1
shot list
click 1337 163 0.4
wait_until 60 said "link roblox://placeId=4242&accessCode=code-1" || true

visit 2
key 107
sleep 0.2
shot end
click 1337 1017 0.4
wait_until 60 said "link roblox://placeId=4242&gameInstanceId=pp-0" || true

visit 3
click 1319 47 0.4
key 1 0.4

python3 -I door.py link org.yx.servers roblox:unknown
wait_until 100 asked_all "universeIds=78" 1
sleep 0.4
shot unknown
say quit
wait_until 60 said "closed" || true
sleep 0.5

cat > "$work/wanted" <<END
begun
link roblox:visit
loaded
closed
link roblox://placeId=4242&accessCode=code-1
link roblox:visit
loaded
closed
link roblox://placeId=4242&gameInstanceId=pp-0
link roblox:visit
loaded
closed
link roblox:unknown
loaded
END
echo 'https://www.roblox.com/games/4242/#!/game-instances' > "$work/wanted-opened"
if cmp -s "$work/said" "$work/wanted" && cmp -s "$work/opened" "$work/wanted-opened" &&
    asked_all "exclusiveStartKeyCursor=a%2Bb%3D 200" 3; then
    echo "servers ok"
else
    echo "FAIL servers"
    diff "$work/said" "$work/wanted" || true
    cat "$work/opened" "$work/asked" "$work/errors" 2> /dev/null | tail -n 40
    exit 1
fi
