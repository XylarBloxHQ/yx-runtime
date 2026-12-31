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
compile_objc site.m "$app/MacOS/site"
write_plist "$app/Info.plist" \
    CFBundleExecutable site \
    CFBundleIdentifier org.yx.site \
    CFBundleURLSchemes roblox
fake_xdg_open "$work/bin" "$work/opened"

python3 -s site.py 60 > "$work/site" 2> "$work/asked" &
site=$!
wait_until 100 test -s "$work/site"
YX_SITES=$(cat "$work/site")
export YX_SITES HOME="$work" XDG_DATA_HOME="$work" DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS"

start_screen
open_controls "$work/input"
YX_TEST_INPUT="$work/input" timeout 60 "$yx" "$work/T.app" > "$work/said" 2> "$work/errors" &
wait_until 100 grep -q begun "$work/said"

LEFT_BUTTON=684
JOIN=1366
TOP_BUTTONS=180

said() {
    grep -q "$1" "$work/said"
}

asked() {
    grep -q "^$1\$" "$work/asked"
}

expect() {
    if wait_until 80 asked "$1"; then
        echo "asked $1" >> "$work/seen"
    else
        echo "NOT asked $1" >> "$work/seen"
    fi
    sleep 0.5
}

visit() {
    python3 -I door.py link org.yx.site "roblox:page/$1"
    sleep 0.2
    expect "$2"
}

close_page() {
    key 1 0.4
}

visit users/6/profile "GET /friends/v1/users/5/friends/statuses?userIds=6 200"
expect "POST .* 403"
shot profile
click $LEFT_BUTTON $TOP_BUTTONS 0.2
expect "POST /friends/v1/users/6/request-friendship 200"
shot friend
click $LEFT_BUTTON $TOP_BUTTONS 0.5
shot sure
! asked "POST /friends/v1/users/6/unfriend 200" || echo "too early" >> "$work/seen"
click $LEFT_BUTTON $TOP_BUTTONS 0.2
expect "POST /friends/v1/users/6/unfriend 200"
click 780 $TOP_BUTTONS 0.2
expect "POST /friends/v1/users/6/follow 200"
click 610 235 0.2
expect "GET /friends/v1/users/6/friends 200"
shot friends
click 530 31 0.6
shot back
close_page

visit "users/5/friends#!/friend-requests" "GET /friends/v1/my/friends/requests?limit=50&sortOrder=Desc 200"
shot requests
click $JOIN 274 0.2
expect "POST /friends/v1/users/8/accept-friend-request 200"
close_page

visit users/7/profile "GET /friends/v1/users/5/friends/statuses?userIds=7 200"
click $LEFT_BUTTON 200 0.4
wait_until 60 said "link roblox://placeId=4242&gameInstanceId=friend-server" || true

visit "search/users?keyword=gue" "GET /users/v1/users/search?keyword=gue&limit=25 200"
key 31
key 20
key 28 0.2
expect "GET /users/v1/users/search?keyword=guest&limit=25 200"
shot search
close_page

visit my/communities "GET /groups/v1/users/5/groups/roles 200"
click 570 190 0.2
expect "GET /groups/v1/groups/31 200"
click 675 $TOP_BUTTONS 0.4
click 675 $TOP_BUTTONS 0.2
expect "DELETE /groups/v1/groups/31/users/5 200"
shot community
close_page

visit games/4242/x "GET /games/v1/games/votes?universeIds=77 200"
shot game
click 915 201 0.4
wait_until 60 said "link roblox://placeId=4242$" || true

visit "games/servers-section/77?theme=dark" "GET /games/v1/games/4242/servers/Public.* 200"
expect "GET /games/v1/games/4242/private-servers.*exclusiveStartKeyCursor=a%2Bb%3D 200"
shot servers
click $JOIN 265 0.4
wait_until 60 said "link roblox://placeId=4242&accessCode=code-1" || true

python3 -I door.py link org.yx.site roblox:page/my/account
wait_until 60 test -s "$work/opened" || true
say quit
sleep 0.5

cat > "$work/wanted" <<END
begun
link roblox:page/users/6/profile
loaded
closed
link roblox:page/users/5/friends#!/friend-requests
loaded
closed
link roblox:page/users/7/profile
loaded
closed
link roblox://placeId=4242&gameInstanceId=friend-server
link roblox:page/search/users?keyword=gue
loaded
closed
link roblox:page/my/communities
loaded
closed
link roblox:page/games/4242/x
loaded
closed
link roblox://placeId=4242
link roblox:page/games/servers-section/77?theme=dark
loaded
closed
link roblox://placeId=4242&accessCode=code-1
link roblox:page/my/account
not loaded
loaded
END
if cmp -s "$work/said" "$work/wanted" &&
    ! grep -q "NOT asked\|too early" "$work/seen" &&
    grep -q "my/account" "$work/opened"; then
    echo "site ok"
else
    echo "FAIL site"
    diff "$work/said" "$work/wanted" || true
    cat "$work/seen" "$work/opened" 2> /dev/null || true
    tail -n 20 "$work/asked" "$work/errors"
    exit 1
fi
