#!/bin/sh
set -eu

repo=XylarBloxHQ/yx-runtime
from=${YX_FROM:-https://github.com/$repo/releases/latest/download}
programs=${XDG_BIN_HOME:-$HOME/.local/bin}
own_data=${XDG_DATA_HOME:-$HOME/.local/share}/yx
own_libraries=$own_data/lib

say() {
    printf '%s\n' "$*"
}

stop() {
    printf 'yx: %s\n' "$*" >&2
    exit 1
}

has() {
    command -v "$1" > /dev/null 2>&1
}

as_root() {
    if [ "$(id -u)" = 0 ]; then
        "$@"
    elif has sudo; then
        sudo "$@" < "$answers"
    elif has doas; then
        doas "$@" < "$answers"
    else
        say "The password asked for next is the one of root"
        su -l root -c "$*" < "$answers"
    fi
}

packages_for_missing_libraries() {
    while read -r library package; do
        [ -e "/usr/local/lib/$library" ] || echo "$package"
    done << END
libcurl.so.4 curl
libxkbcommon.so.0 libxkbcommon
libxkbcommon-x11.so.0 libxkbcommon
libfreetype.so.6 freetype2
libfontconfig.so.1 fontconfig
libvulkan.so.1 vulkan-loader
libwayland-client.so.0 wayland
libwayland-egl.so.1 wayland
libX11.so.6 libX11
libX11-xcb.so.1 libX11
libXi.so.6 libXi
libXrandr.so.2 libXrandr
libXcursor.so.1 libXcursor
libXext.so.6 libXext
libEGL.so.1 libglvnd
libOpenGL.so.0 libglvnd
libturbojpeg.so.0 libjpeg-turbo
libwebp.so.7 webp
END
    ls /usr/local/lib/libavcodec.so.[56]? > /dev/null 2>&1 || echo ffmpeg
    ls /usr/local/share/vulkan/icd.d/*.json > /dev/null 2>&1 || echo mesa-dri
    [ -n "$(find /usr/local/share/fonts -name '*.[to]tf' 2> /dev/null | head -n 1)" ] || echo liberation-fonts-ttf
}

install_packages() {
    lacking=$(packages_for_missing_libraries | sort -u)
    [ -z "$lacking" ] || as_root pkg install -y $lacking
}

get() {
    fetch -qo "$work/$1" "$from/$1" || stop "$from/$1 cannot be downloaded"
    fetch -qo "$work/$1.sha256" "$from/$1.sha256" || stop "$from/$1.sha256 cannot be downloaded"
    [ "$(sha256 -q "$work/$1")" = "$(cut -d ' ' -f 1 "$work/$1.sha256")" ] ||
        stop "$1 was damaged on the way, nothing was installed"
}

gamepad_rule() {
    cat << 'END'
notify 100 {
    match "system" "DEVFS";
    match "subsystem" "CDEV";
    match "type" "CREATE";
    match "cdev" "input/event[0-9]+";
    action "/bin/sh /usr/local/libexec/yx-gamepad $cdev";
};
END
}

gamepad_program() {
    cat << 'END'
#!/bin/sh
case $(sysctl -n "kern.evdev.input.${1#input/event}.name") in
    *[Gg]amepad* | *[Gg]ame\ [Pp]ad* | *[Jj]oystick* | *[Cc]ontroller* | *[Dd]ual[Ss]*)
        chgrp video "/dev/$1"
        chmod 660 "/dev/$1"
        ;;
esac
END
}

let_games_read_gamepads() {
    rule=/usr/local/etc/devd/yx.conf
    program=/usr/local/libexec/yx-gamepad
    gamepad_rule > "$work/rule"
    gamepad_program > "$work/program"
    ! cmp -s "$work/rule" $rule || ! cmp -s "$work/program" $program || return 0
    say "Letting the group \"video\" read gamepads, through $rule"
    cat > "$work/gamepads.sh" << END
mkdir -p ${rule%/*} ${program%/*}
install -m 644 "$work/rule" $rule
install -m 755 "$work/program" $program
service devd restart > /dev/null
END
    as_root sh "$work/gamepads.sh"
}

has_a_card_from() {
    pciconf -l | grep '^vga' | grep -q "vendor=0x$1"
}

tell_about_the_card() {
    if [ -r /dev/dri/renderD128 ] || [ -r /dev/nvidia0 ]; then
        return
    fi
    if [ -e /dev/dri ]; then
        say "Your user cannot use the graphics card yet. As root: pw groupmod video -m $(id -un)"
    elif has_a_card_from 10de; then
        say "The driver of the NVIDIA graphics card is not here yet. As root:"
        say "    pkg install nvidia-driver && sysrc kld_list+=nvidia-modeset"
    elif has_a_card_from 1002; then
        say "The driver of the AMD graphics card is not here yet. As root:"
        say "    pkg install drm-kmod && sysrc kld_list+=amdgpu"
    elif has_a_card_from 8086; then
        say "The driver of the Intel graphics card is not here yet. As root:"
        say "    pkg install drm-kmod && sysrc kld_list+=i915kms"
    fi
}

main() {
    elsewhere="The others are at https://github.com/$repo#install"
    case "$(uname -s) $(uname -m)" in
        "FreeBSD amd64") ;;
        FreeBSD*) stop "on FreeBSD, yx needs a 64-bit Intel or AMD computer" ;;
        *BSD* | DragonFly*) stop "yx runs on FreeBSD, but not on $(uname -s)" ;;
        *) stop "this is the installer for FreeBSD. $elsewhere" ;;
    esac
    [ "$(uname -K)" -ge 1405000 ] ||
        stop "yx needs FreeBSD 14.5 or newer, and this is $(uname -r)"
    answers=/dev/null
    ! (: < /dev/tty) 2> /dev/null || answers=/dev/tty
    if [ "${YX_PACKAGES:-yes}" != no ]; then
        install_packages || say "That did not work completely"
    fi

    mkdir -p "$programs" "$own_data"
    chmod 700 "$own_data"
    work=$(mktemp -d "$programs/.yx.XXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    say "Downloading yx"
    get yx-freebsd-x86_64.tar.gz
    tar -xzf "$work/yx-freebsd-x86_64.tar.gz" -C "$work"
    "$work/yx" --version > /dev/null || stop "yx does not start here. Please report it: https://github.com/$repo/issues"
    mv "$work/yx" "$programs/yx"
    if [ -d "$own_libraries" ]; then
        rm -rf "${own_libraries:?}"
        say "yx now runs without FreeBSD's support for Linux programs."
        say "If nothing else needs it, turn it off as root: sysrc linux_enable=NO"
    fi
    [ "${YX_PACKAGES:-yes}" = no ] || let_games_read_gamepads || say "Only root can use gamepads for now"
    status=0
    "$programs/yx" check || status=$?
    [ $status != 1 ] ||
        stop "the libraries marked MISSING are still not here. Install them with pkg, then start $programs/yx"
    "$programs/yx" setup

    tell_about_the_card
    say
    say "Done. Open yx from your menu, or type: $programs/yx"
    say "To update yx, run the same line again."
}

main "$@"
