YX_TOOLS=${YX_TOOLS:-$HOME/.cache/yx-tools}
CLANG=${CLANG:-$YX_TOOLS/llvm-mingw/bin/clang}
LLD=${LLD:-$(rustc --print sysroot)/lib/rustlib/$(uname -m)-unknown-linux-gnu/bin/gcc-ld}
PROCESSOR=${PROCESSOR:-x86_64}
RUST_PROCESSOR=$PROCESSOR
[ "$PROCESSOR" != arm64 ] || RUST_PROCESSOR=aarch64
MAC_SYSROOT=${MAC_SYSROOT:-$YX_TOOLS/mac-std/rust-std-$RUST_PROCESSOR-apple-darwin}
WIN_STD=$YX_TOOLS/win-std/rust-std-1.99.1-x86_64-pc-windows-gnullvm
WIN_SYSROOT=${WIN_SYSROOT:-$WIN_STD/rust-std-x86_64-pc-windows-gnullvm}
MAC_FLAGS="-target $PROCESSOR-apple-macos11 -O2"
OBJC_FLAGS="$MAC_FLAGS -fobjc-arc -fblocks -fobjc-exceptions -fexceptions"
LINK_FLAGS="-arch $PROCESSOR -platform_version macos 11.0 11.0 -undefined dynamic_lookup"
NO_SESSION_BUS=unix:path=/nonexistent
export DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS"
SCREEN=
SCREEN_PID=
export YX_TOOLS CLANG LLD
export TMPDIR="${TMPDIR:-/tmp}"

link_mac() {
    "$LLD/ld64.lld" $LINK_FLAGS "$@"
}

compile_objc() {
    local source=$1
    local program=$2
    shift 2
    "$CLANG" $OBJC_FLAGS "$@" -w -c "$source" -o "$program.o" || return
    link_mac "$program.o" -o "$program" || return
    rm "$program.o"
}

wait_until() {
    local tries=$1
    shift
    until "$@"; do
        tries=$((tries - 1))
        [ "$tries" -gt 0 ] || return 1
        sleep 0.05
    done
}

write_plist() {
    local file=$1
    shift
    {
        echo '<?xml version="1.0" encoding="UTF-8"?>'
        echo '<plist version="1.0"><dict>'
        while [ $# -gt 0 ]; do
            if [ "$1" = CFBundleURLSchemes ]; then
                echo "<key>CFBundleURLTypes</key><array><dict>"
                echo "<key>CFBundleURLSchemes</key><array><string>$2</string></array>"
                echo "</dict></array>"
            else
                echo "<key>$1</key><string>$2</string>"
            fi
            shift 2
        done
        echo '</dict></plist>'
    } > "$file"
}

fake_xdg_open() {
    local folder=$1
    local list=$2
    mkdir -p "$folder"
    cat > "$folder/xdg-open" <<END
#!/bin/sh
echo "\$1" >> "$list"
echo "\${TMPDIR-none}" >> "$list.folder"
END
    chmod +x "$folder/xdg-open"
    export PATH="$folder:$PATH"
}

write_bus_config() {
    local folder=$1
    cat > "$folder/bus.conf" <<END
<busconfig>
  <type>session</type>
  <listen>unix:path=$folder/bus</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
END
}

screen_socket() {
    ls "$SCREEN" | grep -E '^wayland-[0-9]+$'
}

start_screen() {
    local sway=$YX_TOOLS/sway
    [ -x "$sway" ] || cp "$(command -v sway)" "$sway"

    SCREEN=$(mktemp -d "${XDG_RUNTIME_DIR:?}/yx-test.XXXXXX")
    local xwayland=disable
    [ "${DESK:-wayland}" != x11 ] || xwayland=force
    cat > "$SCREEN/config" <<END
output HEADLESS-1 mode 1920x1080@200Hz
default_border none
xwayland $xwayland
${FLOAT:+for_window [class="yx"] floating enable}
exec echo "\$DISPLAY" > "$SCREEN/display"
END
    env -u WAYLAND_DISPLAY -u DISPLAY -u SWAYSOCK \
        XDG_RUNTIME_DIR="$SCREEN" \
        WLR_BACKENDS=headless \
        WLR_LIBINPUT_NO_DEVICES=1 \
        WLR_RENDERER="${WLR_RENDERER:-pixman}" \
        "$sway" -c "$SCREEN/config" > "$SCREEN/log" 2>&1 &
    SCREEN_PID=$!

    if ! wait_until 100 screen_socket > /dev/null; then
        cat "$SCREEN/log" >&2
        return 1
    fi
    WAYLAND_DISPLAY=$(screen_socket)
    XDG_RUNTIME_DIR=$SCREEN
    export WAYLAND_DISPLAY XDG_RUNTIME_DIR
    unset DISPLAY
    if [ "${DESK:-wayland}" = x11 ]; then
        wait_until 100 [ -s "$SCREEN/display" ]
        DISPLAY=$(cat "$SCREEN/display")
        YX_DESK=x11
        export DISPLAY YX_DESK
    fi
}

stop_screen() {
    [ -z "$SCREEN_PID" ] || kill "$SCREEN_PID" 2> /dev/null || true
    [ -z "$SCREEN" ] || rm -rf "${SCREEN:?}"
}
