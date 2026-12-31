#!/bin/sh
set -u
cd "$(dirname "$0")" || exit
. ./env.sh

yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
out=${OUT:-$work}
server=
trap 'kill $server 2> /dev/null; rm -rf "$work"' EXIT
export XDG_DATA_HOME="$work"
mkdir -p "$out"
failed=0

run() {
    local program=$1
    shift
    timeout "${LIMIT:-60}" "$yx" "$out/$program" "$@"
}

run_with_server() {
    if [ ! -x "$out/server" ]; then
        rustc -O --edition 2021 net_server.rs -o "$out/server" || return
    fi
    "$out/server" > "$work/port" &
    server=$!
    wait_until 100 test -s "$work/port"
    run "$1" "$(tr -dc 0-9 < "$work/port")"
}

run_with_video() {
    local video=$work/clip.h264
    ffmpeg -v error -y -f lavfi -i testsrc2=s=322x240:r=30:d=1 -pix_fmt yuv420p \
        -c:v libx264 -x264-params slices=1:bframes=2:keyint=15:colormatrix=smpte170m "$video"
    ffmpeg -v error -y -i "$video" "$work/clip.yuv"
    ffmpeg -v error -y -i "$video" -sws_flags neighbor+accurate_rnd \
        -pix_fmt bgra -f rawvideo "$work/clip.bgra"
    ffprobe -v error -show_entries frame=pict_type -of csv=p=0 "$video" |
        python3 -I frame_order.py > "$work/order"
    run "$1" "$video" "$work/clip.yuv" "$work/clip.bgra" "$work/order"
}

for name; do
    if ! compile_objc "$name.m" "$out/$name"; then
        failed=1
        continue
    fi
    case $name in
        net2) run_with_server net2 ;;
        net3) ./keychain.sh "$yx" "$out/net3" ;;
        misc1) ./misc.sh "$yx" "$out/misc1" ;;
        media1) run_with_video media1 ;;
        *) run "$name" ;;
    esac || {
        echo "$name failed"
        failed=1
    }
done
exit $failed
