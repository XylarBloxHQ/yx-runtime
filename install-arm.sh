#!/bin/sh
set -eu

repo=XylarBloxHQ/yx-runtime
scripts=${YX_SCRIPTS:-https://raw.githubusercontent.com/$repo/main}

stop() {
    printf 'yx: %s\n' "$*" >&2
    exit 1
}

main() {
    case "$(uname -s) $(uname -m)" in
        "Linux aarch64") ;;
        "Linux arm"*) stop "Roblox needs a 64-bit system, and this one is 32-bit. Many of these computers can run a 64-bit one" ;;
        *) stop "this is the installer for ARM computers with Linux. The others are at https://github.com/$repo#install" ;;
    esac

    lacking=
    for feature in atomics lrcpc; do
        grep -qw $feature /proc/cpuinfo || lacking="$lacking $feature"
    done
    [ -z "$lacking" ] || stop "this processor is too old for Roblox's ARM app, it lacks$lacking. Cortex-A55, Cortex-A76 and newer ones work, so a Raspberry Pi 4 does not"

    page=$(getconf PAGESIZE)
    [ "$page" -le 16384 ] || stop "this Linux kernel uses memory pages of $((page / 1024)) KB, and Roblox needs 16 KB or less"

    curl -fsSL "$scripts/install.sh" | YX_ARM_CHECKED=yes sh
}

main "$@"
