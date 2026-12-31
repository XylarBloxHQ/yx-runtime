#!/bin/sh
cd "$(dirname "$0")/.." || exit
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
export YX_AUDIO=null
count=0

start() {
    count=$((count + 1))
    local log=$logs/$count
    echo "$*" > "$log.name"
    (
        export OUT="$log.out"
        mkdir "$OUT"
        timeout 100 nice -n 10 "$@" > "$log.log" 2>&1
        echo $? > "$log.status"
    ) &
}

passed() {
    [ "$(cat "$logs/$1.status")" = 0 ] && ! grep -aq FAIL "$logs/$1.log"
}

show_problem() {
    echo "== $(cat "$logs/$1.name")"
    {
        grep -a -A4 FAIL "$logs/$1.log" | head -n 40
        echo ...
        tail -n 25 "$logs/$1.log"
    } | cut -c1-300
}

start tests/run.sh
start tests/mac/appkit.sh appkit
start tests/mac/appkit.sh appkit2
start tests/mac/door.sh
start tests/mac/quit.sh
start tests/mac/busy.sh
start tests/mac/start.sh
start tests/mac/gl.sh gl pad
start tests/mac/glwin.sh
start tests/mac/metal.sh
start tests/mac/metal.sh metalwin
start tests/mac/sharp.sh
start env YX_LAYOUTS=on tests/mac/metal.sh layouts
start tests/mac/language.sh
start tests/mac/metal.sh tape
start tests/mac/menus.sh
start tests/mac/headset.sh
start tests/mac/site.sh
start tests/mac/boost.sh
start tests/mac/x11.sh
start env DESK=x11 tests/mac/appkit.sh appkit
start env DESK=x11 tests/mac/glwin.sh
for test in tests/local/*.sh; do
    [ ! -f "$test" ] || start "$test"
done
for name in net1 net2 net3 misc1 media1; do
    start tests/mac/net.sh $name
done
wait

start env YX_HEAP=off YX_BAR=off tests/mac/metal.sh
start env YX_HEAP=off YX_LAYOUTS=on tests/mac/metal.sh tape
start env DESK=x11 tests/mac/metal.sh metalwin
start tests/mac/drivers.sh
start tests/old_kernel.sh
start tests/mac/near.sh
wait

start tests/mac/pace.sh
start tests/mac/gl.sh audio
start tests/mac/sound.sh
start tests/mac/voice.sh
start tests/mac/far.sh
wait

bad=0
for number in $(seq $count); do
    if passed "$number"; then
        echo "ok   $(cat "$logs/$number.name")"
    else
        echo "FAIL $(cat "$logs/$number.name") (exit $(cat "$logs/$number.status"))"
        bad=1
    fi
done
for number in $(seq $count); do
    passed "$number" || show_problem "$number"
done
exit $bad
