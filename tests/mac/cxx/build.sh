#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ../env.sh

headers=${CXX_HEADERS:-$(dirname "$CLANG")/../include/c++/v1}
[ -d "$headers" ] || headers=$(dirname "$CLANG")/../generic-w64-mingw32/include/c++/v1
cxx_flags="-target $PROCESSOR-apple-macos11 -std=c++17 -w -fexceptions -nostdlibinc -nostdinc++"
cxx_flags="$cxx_flags -isystem cfg -isystem $headers -isystem inc"

compile() {
    local source=$1
    local object=$2
    shift 2
    "$CLANG" $cxx_flags "$@" -c "$source" -o "out/$object.o"
}

mkdir -p out
cp ../libswap.dylib out/
compile own.cpp own -O2 -fno-builtin

for name in throw text thread stream lib file rest; do
    for level in 0 2; do
        compile "$name.cpp" "$name$level" "-O$level"
        link_mac "out/$name$level.o" -o "out/$name$level"
    done
    link_mac "out/${name}2.o" out/own.o out/libswap.dylib -o "out/${name}_own"
done

for level in 0 2; do
    compile mixed.mm "mixed$level" "-O$level" -fobjc-exceptions
    link_mac "out/mixed$level.o" -o "out/mixed$level"
done

rm out/*.o
