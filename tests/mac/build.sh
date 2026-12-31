#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

compile() {
    local name=$1
    shift
    "$CLANG" $MAC_FLAGS -w "$@" -c "$name.c" -o "$name.o"
}

build_program() {
    link_mac "$@" -o "${1%.o}"
}

build_library() {
    link_mac -dylib -install_name "@executable_path/$2" "$1.o" -o "$2"
}

build_rust_program() {
    mkdir -p stub
    for library in System c m; do
        cat > "stub/lib$library.tbd" <<END
--- !tapi-tbd
tbd-version: 4
targets: [ $PROCESSOR-macos ]
install-name: /usr/lib/libSystem.B.dylib
...
END
    done
    SDKROOT="$PWD/stub" rustc --edition 2021 -O \
        --target $RUST_PROCESSOR-apple-darwin \
        --sysroot "$MAC_SYSROOT" \
        -C linker="$LLD/../rust-lld" \
        -C linker-flavor=ld64.lld \
        -C link-arg=-undefined \
        -C link-arg=dynamic_lookup \
        -L native=stub \
        ../win/std.rs -o std
    rm -r stub
}

for name in basic posix posix_mach posix_text posix_unwind posix_ipc; do
    compile "$name"
    build_program "$name.o"
done

if [ "$PROCESSOR" = arm64 ]; then
    compile instructions
    build_program instructions.o
fi

compile posix_lib
build_library posix_lib libposix.dylib

compile swap -fno-builtin
compile swap_lib -fno-builtin
build_library swap_lib libswap.dylib
build_program swap.o libswap.dylib

compile posix_own -fblocks -fno-builtin
compile posix_own_lib -fblocks -fno-builtin
build_library posix_own_lib libown.dylib
build_program posix_own.o libown.dylib

rm ./*.o

for source in objc.m gcd.m foundation[0-9].m; do
    compile_objc "$source" "${source%.m}"
done

build_rust_program
cxx/build.sh
