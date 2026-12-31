#!/bin/sh
set -eu

repo=usbstarzz-ux/yx
from=${YX_FROM:-https://github.com/$repo/releases/latest/download}
package=yx-linux-x86_64.tar.gz
programs=${XDG_BIN_HOME:-$HOME/.local/bin}

say() {
    printf '%s\n' "$*"
}

stop() {
    printf 'yx: %s\n' "$*" >&2
    exit 1
}

as_root() {
    if [ "$(id -u)" = 0 ]; then
        "$@"
    elif command -v sudo > /dev/null; then
        sudo "$@"
    elif command -v doas > /dev/null; then
        doas "$@"
    else
        stop "installing packages needs sudo or doas. Run this as root, then start again: $*"
    fi
}

someone_can_answer() {
    [ -t 1 ] && (: < /dev/tty) 2> /dev/null
}

ask_or() {
    silent=$1
    shift
    if someone_can_answer; then
        as_root "$@" < /dev/tty
    else
        as_root "$@" "$silent"
    fi
}

system() {
    if [ -e /etc/NIXOS ]; then
        echo nixos
    elif command -v emerge > /dev/null; then
        echo gentoo
    elif command -v xbps-install > /dev/null; then
        echo void
    elif command -v pacman-key > /dev/null; then
        echo arch
    elif [ -e /run/ostree-booted ]; then
        echo image
    elif command -v dnf > /dev/null; then
        echo fedora
    elif command -v apt-get > /dev/null; then
        echo debian
    else
        echo other
    fi
}

card_made_by() {
    cat /sys/class/drm/card*/device/vendor 2> /dev/null | grep -q "$1"
}

first_that_exists() {
    for name in "$@"; do
        if apt-cache show "$name" 2> /dev/null | grep -q '^Version:'; then
            echo "$name"
            return
        fi
    done
}

install_on_arch() {
    drivers=
    ! card_made_by 0x1002 || drivers=vulkan-radeon
    ! card_made_by 0x8086 || drivers="$drivers vulkan-intel"
    lacking=$(pacman -T curl wayland libxkbcommon freetype2 fontconfig zlib vulkan-icd-loader \
        libjpeg-turbo libwebp libpipewire alsa-lib libglvnd ffmpeg ttf-liberation $drivers) || true
    [ -z "$lacking" ] || ask_or --noconfirm pacman -S --needed $lacking
}

install_on_debian() {
    as_root apt-get update
    ask_or -y apt-get install ca-certificates libwayland-client0 libwayland-egl1 \
        libxkbcommon0 libfreetype6 libfontconfig1 zlib1g libvulkan1 mesa-vulkan-drivers \
        libwebp7 libegl1 libopengl0 fonts-liberation \
        $(first_that_exists libcurl4t64 libcurl4) \
        $(first_that_exists libasound2t64 libasound2) \
        $(first_that_exists libpipewire-0.3-0t64 libpipewire-0.3-0) \
        $(first_that_exists libturbojpeg0 libturbojpeg) \
        $(first_that_exists libavcodec63 libavcodec62 libavcodec61 libavcodec60 libavcodec59)
}

install_on_fedora() {
    ask_or -y dnf install libcurl libwayland-client libwayland-egl libxkbcommon freetype \
        fontconfig 'libz.so.1()(64bit)' vulkan-loader mesa-vulkan-drivers \
        'libturbojpeg.so.0()(64bit)' libwebp pipewire-libs alsa-lib libglvnd-egl \
        libglvnd-opengl libavcodec-free liberation-sans-fonts
}

install_on_void() {
    drivers=
    ! card_made_by 0x1002 || drivers=mesa-vulkan-radeon
    ! card_made_by 0x8086 || drivers="$drivers mesa-vulkan-intel"
    ask_or -y xbps-install -S libcurl wayland libxkbcommon freetype fontconfig zlib \
        vulkan-loader libjpeg-turbo libwebp libpipewire alsa-lib libglvnd libavcodec6 \
        liberation-fonts-ttf $drivers
}

install_on_gentoo() {
    ask_or --ask=n emerge --ask --noreplace net-misc/curl dev-libs/wayland x11-libs/libxkbcommon \
        media-libs/freetype media-libs/fontconfig virtual/zlib media-libs/vulkan-loader \
        media-libs/libjpeg-turbo media-libs/libwebp media-video/pipewire media-libs/alsa-lib \
        media-libs/libglvnd media-video/ffmpeg media-fonts/liberation-fonts
}

install_libraries() {
    case $1 in
        arch) install_on_arch ;;
        debian) install_on_debian ;;
        fedora) install_on_fedora ;;
        void) install_on_void ;;
        gentoo) install_on_gentoo ;;
        *) ;;
    esac
}

download() {
    curl -fsSL --retry 3 -o "$work/$1" "$from/$1" || stop "$from/$1 cannot be downloaded"
}

library_missing() {
    status=0
    "$programs/yx" check > "$work/check" 2> /dev/null || status=$?
    [ "$status" = 1 ]
}

main() {
    [ "$(uname -s) $(uname -m)" = "Linux x86_64" ] || stop "yx runs on 64-bit Intel and AMD PCs with Linux"
    [ -z "${SUDO_USER:-}" ] || stop "start this without sudo. It asks for your password when it needs it"
    system=$(system)
    [ "$system" != nixos ] || stop "on NixOS, follow the steps at https://github.com/$repo#nixos"

    mkdir -p "$programs"
    work=$(mktemp -d "$programs/.yx.XXXXXX")
    trap 'rm -rf "$work"' EXIT
    say "Downloading yx"
    download $package
    download $package.sha256
    (cd "$work" && sha256sum -c --status $package.sha256) || stop "the download is damaged, nothing was installed"
    tar -xzf "$work/$package" -C "$work"
    "$work/yx" --version > /dev/null ||
        stop "the ready-made yx does not start here, it needs glibc 2.35 or newer. Build it from source: https://github.com/$repo#from-source"

    mv "$work/yx" "$programs/yx"

    if library_missing; then
        say "yx needs libraries that are not here yet"
        install_libraries "$system" ||
            say "That did not work completely. Updating your system first often helps."
    fi
    "$programs/yx" check || true
    "$programs/yx" setup

    say
    ! library_missing ||
        stop "the libraries marked MISSING are still not here. Install them with your system's own tools, then start $programs/yx"
    say "Done. Open yx from your menu, or type: $programs/yx"
    say "To update yx, run the same line again."
}

main "$@"
