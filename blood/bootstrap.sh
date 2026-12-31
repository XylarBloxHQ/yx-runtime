#!/bin/sh
set -eu

version=0.0.28
case "$(uname -s) $(uname -m)" in
    'Linux x86_64') arch=x86_64; sha256=6722f48ec0407017595c0539682077132385607710f1657e3766884a6483365b ;;
    'Linux aarch64') arch=arm64; sha256=657610f36a2c0b04148a651f2f1308f58ef304e11f2991a4b7e0ad2207db1bce ;;
    *) printf 'Blood bootstrap needs Linux x86-64 or ARM64.\n' >&2; exit 1 ;;
esac

install_dir=${1:?Pass a directory for the Blood toolchain.}
mkdir -p "$install_dir"
install_dir=$(cd "$install_dir" && pwd)
archive=$(mktemp)
trap 'rm -f -- "$archive"' EXIT
curl -fsSL --retry 3 "https://github.com/anomalyco/blood/releases/download/v$version/blood-$version-linux-$arch.tar.gz" -o "$archive"
printf '%s  %s\n' "$sha256" "$archive" | sha256sum -c - >&2
tar -xzf "$archive" -C "$install_dir"
printf '%s\n' "$install_dir/blood"
