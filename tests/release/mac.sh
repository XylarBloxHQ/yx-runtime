#!/bin/bash
set -eu

files=$(cd "$1" && pwd)
mkdir -p "$2"
pictures=$(cd "$2" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
data="$HOME/Library/Application Support/yx"
settings=$data/settings
official=$data/roblox/official
standin=$official/Roblox.app
menu=$HOME/Library/Roblox/GlobalBasicSettings_13.xml
events=$(mktemp -d)/events
launcher=
bad=0

fail() {
    echo "FAIL: $*"
    bad=1
}

wait_for() {
    for _ in $(seq 120); do
        ! "$@" > /dev/null 2>&1 || return 0
        sleep 0.25
    done
    return 1
}

expect() {
    wait_for grep -qxF -- "$2" "$1" || { fail "\"$2\" is not in $1"; tail -n 5 "$1" 2> /dev/null || true; }
}

tell() {
    echo "$*" >&9
}

ended() {
    ! kill -0 "$launcher"
}

open_launcher() {
    YX_TEST_EVENTS=$events "$yx" "$@" > "$pictures/launcher.log" 2>&1 &
    launcher=$!
}

install_standin() {
    mkdir -p "$standin/Contents/MacOS"
    clang -fobjc-arc -framework Cocoa "$here/standin.m" -o "$standin/Contents/MacOS/RobloxPlayer"
    cat > "$standin/Contents/Info.plist" << END
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>RobloxPlayer</string>
<key>CFBundleIdentifier</key><string>org.yx.standin</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>999.0.0.0</string>
<key>CFBundleURLTypes</key><array><dict>
<key>CFBundleURLSchemes</key><array><string>roblox-player</string><string>roblox</string></array>
</dict></array>
</dict></plist>
END
    codesign --force --sign - "$standin"
}

YX_FROM=file://$files sh "$here/../../install-mac.sh"
app=/Applications/yx.app
[ -d $app ] || app=$HOME/Applications/yx.app
yx=$app/Contents/MacOS/yx
"$yx" --version
"$yx" report
mkfifo "$events"
exec 9<> "$events"

echo "== the window"
open_launcher
sleep 5
screencapture -x "$pictures/launcher.png"
for tab in graphics:19 speed:20 online:21 system:23; do
    tell key "${tab#*:}"
    sleep 1
    screencapture -x "$pictures/${tab%:*}.png"
done
tell click 90 178
sleep 1
tell click 720 264
expect "$settings" "mode = balanced"
tell click 387 359
expect "$settings" "mode = fps"
sleep 1
screencapture -x "$pictures/max-fps.png"
tell quit
wait_for ended || fail "the launcher did not close"

echo "== a start with a link"
install_standin
log=$HOME/standin.log
first="roblox-player:1+launchmode:play+gameinfo:first"
open_launcher play "$first"
expect "$log" "started"
expect "$log" "link $first"
wait_for ended || fail "the launcher did not close after the start"
grep -q 'name="FramerateCap">9999<' "$menu" || fail "the frame limit is not lifted"
grep -q DFIntDebugFRMQualityLevelOverride "$standin/Contents/MacOS/ClientSettings/ClientAppSettings.json" ||
    fail "the flags for Max FPS are not there"

echo "== a link from the website goes through yx to the running app"
open "roblox://second"
expect "$log" "link roblox://second"
[ "$(grep -c started "$log")" = 1 ] || fail "the app was started twice"

echo "== the launcher that stays"
sed -i '' 's/^start = .*/start = both/' "$settings"
open_launcher
sleep 4
screencapture -x "$pictures/both.png"
ended && fail "the launcher did not stay" || true
pkill -x RobloxPlayer
sleep 3
screencapture -x "$pictures/after.png"
tell quit
wait_for ended || fail "the launcher that stays did not close"
cat "$log"

echo "== the real Roblox"
rm -rf "${standin:?}"
time "$yx" update roblox
[ $bad = 0 ] && echo "mac ok"
exit $bad
