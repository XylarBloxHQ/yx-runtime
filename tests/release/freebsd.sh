#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/../.."

out=$1
release=14.5-RELEASE
sum=d16b68fe0e9e136ce67ab1084042c848bbffecd1eb295f206bd1c6785deb45a4
target=x86_64-unknown-freebsd
base=$PWD/target/freebsd-base
file=yx-freebsd-x86_64.tar.gz

fetch_base() {
    mkdir -p "$base"
    for site in https://download.freebsd.org/releases/amd64 \
        http://ftp-archive.freebsd.org/pub/FreeBSD-Archive/old-releases/amd64; do
        ! curl -fsSL --retry 3 -o "$base.txz" "$site/$release/base.txz" || break
    done
    echo "$sum  $base.txz" | sha256sum -c
    tar -xJf "$base.txz" -C "$base" ./lib ./usr/lib
}

[ -e "$base/usr/lib/libc.so" ] || fetch_base
! command -v rustup > /dev/null || rustup target add $target
export CARGO_TARGET_X86_64_UNKNOWN_FREEBSD_LINKER=clang
export CARGO_TARGET_X86_64_UNKNOWN_FREEBSD_RUSTFLAGS="${EXTRA_FLAGS:-} -C link-arg=--target=$target${release%%-*} \
    -C link-arg=--sysroot=$base -C link-arg=-fuse-ld=lld"
cargo build --release --locked --target $target
strip --strip-debug target/$target/release/yx
mkdir -p "$out"
tar -czf "$out/$file" -C target/$target/release yx
cd "$out"
sha256sum $file > $file.sha256
ls -l $file
