open_controls() {
    [ ! -e "$1" ] || rm "$1"
    mkfifo "$1"
    exec 9<> "$1"
}

say() {
    echo "$*" >&9
}

shot() {
    if [ $# -gt 1 ]; then
        grim -g "$2 $3" "$OUT/$1.png"
    else
        grim "$OUT/$1.png"
    fi
}

click() {
    say move $(($1 - 9)) "$2"
    sleep 0.1
    say move "$1" "$2"
    sleep 0.2
    say down 1
    sleep 0.12
    say up 1
    sleep "${3:-1}"
}

key() {
    say key "$1"
    sleep "${2:-0.15}"
}

mark() {
    echo "=== $*" >> "$OUT/log"
}

prepare_output() {
    mkdir -p "${OUT:?a folder for pictures and the log}/tmp"
    OUT=$(realpath "$OUT")
    rm -f "${OUT:?}"/*.png "${OUT:?}/log" "${OUT:?}/opened"
    fake_xdg_open "$OUT/bin" "$OUT/opened"
    open_controls "$OUT/input"
    export YX_AUDIO="${YX_AUDIO:-null}" DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS"
    export WLR_RENDERER="${WLR_RENDERER:-gles2}"
}

in_sandbox() {
    bwrap --dev-bind / / \
        --bind "$OUT/tmp" /tmp \
        --bind "$OUT/input" /tmp/input \
        --die-with-parent \
        env TMPDIR=/tmp/ YX_TEST_INPUT=/tmp/input "$@"
}
