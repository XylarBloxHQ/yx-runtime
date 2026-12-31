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

turn_on_linux_programs() {
    if [ "$(sysrc -n linux_enable)" != YES ]; then
        say "Turning on FreeBSD's own support for Linux programs"
        as_root sysrc linux_enable=YES
    fi
    mount -p | grep -q '/compat/linux/proc' || as_root service linux start
}

install_packages() {
    wanted="linux_base-rl9 linux-rl9-alsa-lib linux-rl9-alsa-plugins-oss linux-rl9-ca-certificates
        linux-rl9-curl linux-rl9-dri linux-rl9-fontconfig linux-rl9-freetype linux-rl9-libevent
        linux-rl9-libglvnd linux-rl9-libxkbcommon linux-rl9-vulkan linux-rl9-wayland
        linux-rl9-xorg-libs"
    for driver in $(pkg query -g %n 'nvidia-driver*'); do
        case $driver in
            nvidia-driver) wanted="$wanted linux-nvidia-libs" ;;
            nvidia-driver-[0-9]*) wanted="$wanted linux-nvidia-libs-${driver#nvidia-driver-}" ;;
        esac
    done
    lacking=
    for package in $wanted; do
        pkg info -e "$package" || lacking="$lacking $package"
    done
    [ -z "$lacking" ] || as_root pkg install -y $lacking
}

get() {
    fetch -qo "$work/$1" "$from/$1" || stop "$from/$1 cannot be downloaded"
    fetch -qo "$work/$1.sha256" "$from/$1.sha256" || stop "$from/$1.sha256 cannot be downloaded"
    [ "$(sha256 -q "$work/$1")" = "$(cut -d ' ' -f 1 "$work/$1.sha256")" ] ||
        stop "$1 was damaged on the way, nothing was installed"
}

main() {
    case "$(uname -s) $(uname -m)" in
        "FreeBSD amd64") ;;
        FreeBSD*) stop "on FreeBSD, yx needs a 64-bit Intel or AMD computer" ;;
        *) stop "this is the installer for FreeBSD. The others are at https://github.com/$repo#install" ;;
    esac
    answers=/dev/null
    ! (: < /dev/tty) 2> /dev/null || answers=/dev/tty
    turn_on_linux_programs
    install_packages

    mkdir -p "$programs" "$own_data"
    chmod 700 "$own_data"
    work=$(mktemp -d "$programs/.yx.XXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    say "Downloading yx"
    get yx-linux-x86_64.tar.gz
    get yx-libraries-x86_64.tar.gz
    tar -xzf "$work/yx-linux-x86_64.tar.gz" -C "$work"
    "$work/yx" --version > /dev/null || stop "yx does not start here. Please report it: https://github.com/$repo/issues"
    rm -rf "${own_libraries:?}"
    mkdir "$own_libraries"
    tar -xzf "$work/yx-libraries-x86_64.tar.gz" -C "$own_libraries"
    mv "$work/yx" "$programs/yx"
    "$programs/yx" check || true
    "$programs/yx" setup

    say
    say "Done. Open yx from your menu, or type: $programs/yx"
    say "To update yx, run the same line again."
    [ ! -e /dev/dri ] || [ -r /dev/dri/renderD128 ] ||
        say "Your user cannot use the graphics card yet. As root: pw groupmod video -m $(id -un)"
}

main "$@"
