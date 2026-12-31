#!/bin/sh
set -eu

out=$1
export MACOSX_DEPLOYMENT_TARGET=11.0
for processor in aarch64 x86_64; do
    rustup target add $processor-apple-darwin
    cargo build --release --locked --target $processor-apple-darwin
done
lipo -create target/*-apple-darwin/release/yx -output target/yx
strip -S target/yx
codesign --force --sign - target/yx
mkdir -p "$out"
target/yx --bundle "$out"
codesign --force --sign - "$out/yx.app"
codesign --verify --strict --verbose "$out/yx.app"
COPYFILE_DISABLE=1 tar --format ustar -czf "$out/yx-macos.tar.gz" -C "$out" yx.app
rm -r "$out/yx.app"
(cd "$out" && shasum -a 256 yx-macos.tar.gz > yx-macos.tar.gz.sha256)
ls -l "$out"
