#!/bin/sh
set -eu

repo=XylarBloxHQ/yx-runtime
from=${YX_FROM:-https://github.com/$repo/releases/latest/download}
scripts=${YX_SCRIPTS:-https://raw.githubusercontent.com/$repo/main}
processor=$(uname -m)
rust=https://static.rust-lang.org/rustup/dist/$processor-unknown-linux-gnu/rustup-init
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
        sudo "$@"
    elif has doas; then
        doas "$@"
    else
        say "Installing packages needs sudo or doas. As root, this would do it: $*"
        return 1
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

system_is() {
    grep -Eq "^(ID|ID_LIKE)=.*\\b$1\\b" /etc/os-release 2> /dev/null
}

find_system() {
    if [ -e /etc/NIXOS ]; then
        echo nixos
    elif [ -e /run/ostree-booted ] || system_is steamos; then
        echo image
    elif has emerge; then
        echo gentoo
    elif has xbps-install; then
        echo void
    elif has pacman-key; then
        echo arch
    elif has zypper; then
        echo suse
    elif has dnf; then
        echo fedora
    elif has apt-get; then
        echo debian
    else
        echo other
    fi
}

card_made_by() {
    cat /sys/class/drm/card*/device/vendor 2> /dev/null | grep -q "$1"
}

known_to_apt() {
    for name in "$@"; do
        ! apt-cache show "$name" 2> /dev/null | grep -q '^Version:' || echo "$name"
    done
}

install_on_arch() {
    drivers=
    ! card_made_by 0x1002 || drivers=vulkan-radeon
    ! card_made_by 0x8086 || drivers="$drivers vulkan-intel"
    lacking=$(pacman -T curl wayland libxkbcommon freetype2 fontconfig zlib vulkan-icd-loader \
        libjpeg-turbo libwebp libpipewire alsa-lib libglvnd ffmpeg ttf-liberation \
        libx11 libxi libxrandr libxcursor libxext libxkbcommon-x11 $drivers) || true
    [ -z "$lacking" ] || ask_or --noconfirm pacman -S --needed $lacking
}

install_on_debian() {
    as_root apt-get update
    ask_or -y apt-get install --no-install-recommends $(known_to_apt \
        ca-certificates libwayland-client0 libwayland-egl1 libxkbcommon0 libfreetype6 \
        libfontconfig1 zlib1g libvulkan1 mesa-vulkan-drivers libwebp7 libegl1 libopengl0 \
        fonts-liberation libx11-6 libxi6 libxrandr2 libxcursor1 libxext6 libx11-xcb1 \
        libxkbcommon-x11-0) \
        $(known_to_apt libcurl4t64 libcurl4 | head -n 1) \
        $(known_to_apt libasound2t64 libasound2 | head -n 1) \
        $(known_to_apt libpipewire-0.3-0t64 libpipewire-0.3-0 | head -n 1) \
        $(known_to_apt libturbojpeg0 libturbojpeg | head -n 1) \
        $(known_to_apt libavcodec63 libavcodec62 libavcodec61 libavcodec60 libavcodec59 | head -n 1)
}

install_on_fedora() {
    ask_or -y dnf --setopt=strict=0 install libcurl libwayland-client libwayland-egl \
        libxkbcommon libxkbcommon-x11 freetype fontconfig 'libz.so.1()(64bit)' vulkan-loader \
        mesa-vulkan-drivers 'libturbojpeg.so.0()(64bit)' libwebp pipewire-libs alsa-lib \
        libglvnd-egl libglvnd-opengl libavcodec-free liberation-sans-fonts libX11 libX11-xcb \
        libXi libXrandr libXcursor libXext
}

zypper_install() {
    if someone_can_answer; then
        as_root zypper install --no-recommends "$@" < /dev/tty
    else
        as_root zypper --non-interactive install --no-recommends "$@"
    fi
}

install_on_suse() {
    wanted=
    for name in libcurl.so.4 libwayland-client.so.0 libwayland-egl.so.1 libxkbcommon.so.0 \
        libxkbcommon-x11.so.0 libfreetype.so.6 libfontconfig.so.1 libz.so.1 libvulkan.so.1 \
        libturbojpeg.so.0 libwebp.so.7 libpipewire-0.3.so.0 libasound.so.2 libEGL.so.1 \
        libOpenGL.so.0 libX11.so.6 libX11-xcb.so.1 libXi.so.6 libXrandr.so.2 libXcursor.so.1 \
        libXext.so.6; do
        wanted="$wanted $name()(64bit)"
    done
    ! card_made_by 0x1002 || wanted="$wanted libvulkan_radeon"
    ! card_made_by 0x8086 || wanted="$wanted libvulkan_intel"
    zypper_install liberation-fonts $wanted || true
    for version in 63 62 61 60 59; do
        if zypper search --provides --match-exact "libavcodec.so.$version()(64bit)" > /dev/null 2>&1; then
            zypper_install "libavcodec.so.$version()(64bit)"
            return
        fi
    done
}

install_on_void() {
    drivers=
    ! card_made_by 0x1002 || drivers=mesa-vulkan-radeon
    ! card_made_by 0x8086 || drivers="$drivers mesa-vulkan-intel"
    ask_or -y xbps-install -S libcurl wayland libxkbcommon libxkbcommon-x11 freetype fontconfig \
        zlib vulkan-loader libjpeg-turbo libwebp libpipewire alsa-lib libglvnd libavcodec6 \
        liberation-fonts-ttf libX11 libXi libXrandr libXcursor libXext $drivers
}

install_on_gentoo() {
    ask_or --ask=n emerge --ask --noreplace net-misc/curl dev-libs/wayland x11-libs/libxkbcommon \
        media-libs/freetype media-libs/fontconfig virtual/zlib media-libs/vulkan-loader \
        media-libs/libjpeg-turbo media-libs/libwebp media-video/pipewire media-libs/alsa-lib \
        media-libs/libglvnd media-video/ffmpeg media-fonts/liberation-fonts x11-libs/libX11 \
        x11-libs/libXi x11-libs/libXrandr x11-libs/libXcursor x11-libs/libXext
}

install_packages() {
    case $system in
        arch) install_on_arch ;;
        debian) install_on_debian ;;
        fedora) install_on_fedora ;;
        suse) install_on_suse ;;
        void) install_on_void ;;
        gentoo) install_on_gentoo ;;
        *) say "yx does not know this system's packages" ;;
    esac
}

install_compiler() {
    say "Building yx needs GCC and Clang 16 or newer"
    case $system in
        arch) ask_or --noconfirm pacman -S --needed gcc clang ;;
        debian) as_root apt-get update && ask_or -y apt-get install --no-install-recommends gcc libc6-dev clang ;;
        fedora) ask_or -y dnf install gcc clang ;;
        suse) zypper_install gcc clang ;;
        void) ask_or -y xbps-install -S gcc clang ;;
        *) return 1 ;;
    esac
}

fetch() {
    curl -fsSL --retry 3 -o "$work/$1" "$from/$1" || stop "$from/$1 cannot be downloaded"
    curl -fsSL --retry 3 -o "$work/$1.sha256" "$from/$1.sha256" || stop "$from/$1.sha256 cannot be downloaded"
    (cd "$work" && sha256sum -c "$1.sha256" > /dev/null 2>&1) ||
        stop "$1 was damaged on the way, nothing was installed"
}

fetch_rust() {
    say "Fetching Rust for this. It is removed again afterwards"
    curl -fsSL --retry 3 -o "$work/rustup-init" $rust || return 1
    sum=$(curl -fsSL --retry 3 $rust.sha256 | cut -d ' ' -f 1) || return 1
    echo "$sum  $work/rustup-init" | sha256sum -c > /dev/null 2>&1 || return 1
    chmod +x "$work/rustup-init"
    export RUSTUP_HOME="$work/rust" CARGO_HOME="$work/rust"
    "$work/rustup-init" -y --quiet --profile minimal --no-modify-path
}

build_with() {
    (cd "$work/source" && YX_BUILD=source "$@" build --release --locked)
}

build_yx() {
    fetch yx-source.tar.gz
    mkdir "$work/source"
    tar -xzf "$work/yx-source.tar.gz" -C "$work/source" --strip-components=1
    if [ -f "$work/source/blood/bootstrap.sh" ]; then
        { has cc && has "${BLOOD_CC:-clang}"; } || install_compiler ||
            stop "install GCC and Clang 16 or newer, then start this again"
        if [ -z "${BLOOD:-}" ]; then
            BLOOD=$(sh "$work/source/blood/bootstrap.sh" "$work/blood") || stop "Blood cannot be downloaded"
            export BLOOD
        fi
    else
        has cc || install_compiler || stop "there is no C compiler here. Install gcc, then start this again"
    fi
    if ! has cargo || ! build_with cargo; then
        fetch_rust || stop "Rust cannot be downloaded"
        build_with "$work/rust/bin/cargo" ||
            stop "yx cannot be built here. Please report it: https://github.com/$repo/issues"
    fi
    mv "$work/source/target/release/yx" "$work/yx"
}

get_yx() {
    if [ "${YX_SOURCE:-no}" = no ]; then
        say "Downloading yx"
        fetch "yx-linux-$processor.tar.gz"
        tar -xzf "$work/yx-linux-$processor.tar.gz" -C "$work"
        ! "$work/yx" --version > /dev/null 2>&1 || return 0
        say "The ready-made yx does not start here, so it is built from source. This takes some minutes"
    else
        say "Building yx from source. This takes some minutes"
    fi
    build_yx
    "$work/yx" --version > /dev/null || stop "yx was built, but does not start here"
}

get_ready_made_libraries() {
    fetch "yx-libraries-$processor.tar.gz"
    mkdir -p "$own_data"
    chmod 700 "$own_data"
    rm -rf "${own_libraries:?}"
    mkdir "$own_libraries"
    tar -xzf "$work/yx-libraries-$processor.tar.gz" -C "$own_libraries"
}

something_is_missing() {
    status=0
    "$programs/yx" check > "$work/check" 2> /dev/null || status=$?
    [ $status = 1 ] || [ $status = 3 ]
}

use_the_installer_for() {
    curl -fsSL "$scripts/install-$1.sh" | sh
    exit
}

main() {
    case "$(uname -s) $processor" in
        "Linux x86_64") loader=/lib64/ld-linux-x86-64.so.2 ;;
        "Linux aarch64")
            [ "${YX_ARM_CHECKED:-no}" = yes ] || use_the_installer_for arm
            loader=/lib/ld-linux-aarch64.so.1
            ;;
        Darwin*) use_the_installer_for mac ;;
        FreeBSD*) use_the_installer_for bsd ;;
        *) stop "yx needs a 64-bit Intel, AMD or ARM computer with Linux, macOS or FreeBSD" ;;
    esac
    [ -z "${SUDO_USER:-}" ] || stop "start this without sudo. It asks for your password when it needs it"
    [ -e $loader ] || [ -e /etc/NIXOS ] || stop "yx needs glibc, and this system uses another C library"
    system=$(find_system)
    [ $system != nixos ] || stop "on NixOS, follow the steps at https://github.com/$repo#nixos"

    mkdir -p "$programs"
    work=$(mktemp -d "$programs/.yx.XXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    get_yx
    mv "$work/yx" "$programs/yx"

    [ ! -d "$own_libraries" ] || get_ready_made_libraries
    if something_is_missing && [ "${YX_PACKAGES:-yes}" != no ]; then
        say "yx needs libraries that are not here yet"
        install_packages || say "That did not work completely"
    fi
    if something_is_missing; then
        say "Fetching ready-made libraries that only yx uses"
        get_ready_made_libraries
    fi
    "$programs/yx" check || true
    "$programs/yx" setup

    say
    something_is_missing || status=0
    [ $status != 1 ] ||
        stop "the libraries marked MISSING are still not here. Install them with your system's own tools, then start $programs/yx"
    say "Done. Open yx from your menu, or type: $programs/yx"
    say "To update yx, run the same line again."
}

main "$@"
