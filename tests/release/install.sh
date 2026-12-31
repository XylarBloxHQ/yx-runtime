#!/bin/sh
set -eu

files=$(realpath "$1")
cp "$(dirname "$0")"/../../install*.sh "$files"
image=$2
prepare=$3
settings=${4:-}
accepted=${5:-0 2}
name=yx-test
export DISPLAY=:9

finish() {
    docker logs $name 2> /dev/null || true
    docker rm -f $name > /dev/null 2>&1 || true
}
trap finish EXIT

fail() {
    echo "FAIL: $*"
    exit 1
}

inside() {
    docker exec $name sh -c "$1"
}

wait_for() {
    for _ in $(seq 60); do
        ! "$@" > /dev/null 2>&1 || return 0
        sleep 0.25
    done
    return 1
}

if ! xdpyinfo > /dev/null 2>&1; then
    Xvfb $DISPLAY -ac -screen 0 1280x800x24 > /dev/null 2>&1 &
    wait_for xdpyinfo || fail "no X server"
    openbox > /dev/null 2>&1 &
    sleep 1
fi

docker run -d --name $name -v "$files:/from:ro" -v /tmp/.X11-unix:/tmp/.X11-unix \
    -e DISPLAY=$DISPLAY "$image" sleep 3000 > /dev/null
inside "$prepare"
for _ in 1 2 3; do
    inside "$settings YX_FROM=file:///from YX_SCRIPTS=file:///from sh /from/install.sh"
    status=0
    inside '~/.local/bin/yx check all' || status=$?
    case " $accepted " in
        *" $status "*) break ;;
    esac
    echo "yx check all ended with $status, so this is tried again in case a package server was down"
    status=failed
done
[ $status != failed ] || fail "something is still missing"

docker exec -d $name sh -c '~/.local/bin/yx > /tmp/log 2>&1; echo "ended with $?" >> /tmp/log'
wait_for xdotool search --onlyvisible --class yx || { inside 'cat /tmp/log'; fail "no window"; }
window=$(xdotool search --onlyvisible --class yx | head -n 1)
sleep 1.5
import -window root "${PICTURE:-window.png}"
colours=$(identify -format %k "${PICTURE:-window.png}")
[ "$colours" -gt 20 ] || fail "the window shows only $colours colours"

xdotool mousemove --window "$window" 90 158 sleep 0.2 click 1 sleep 1
xdotool mousemove --window "$window" 777 188 sleep 0.2 click 1
wait_for inside 'grep -q "mode = balanced" ~/.config/yx/*' || fail "a click on Balanced did nothing"
xdotool mousemove --window "$window" 890 30 sleep 0.2 click 1
wait_for inside 'grep -q "ended with 0" /tmp/log' || { inside 'cat /tmp/log'; fail "it did not close"; }
echo "install ok"
