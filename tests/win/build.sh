#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ../mac/env.sh
export PATH="${MINGW:-$YX_TOOLS/llvm-mingw}/bin:$PATH"

x86_64-w64-mingw32-clang -O2 basic.c -o basic.exe
x86_64-w64-mingw32-clang -O2 gui.c -o gui.exe -lgdi32 -mwindows
x86_64-w64-mingw32-clang++ -static -O2 cpp.cpp -o cpp.exe
rustc --edition 2021 -O \
    --target x86_64-pc-windows-gnullvm \
    --sysroot "$WIN_SYSROOT" \
    -C linker=x86_64-w64-mingw32-clang \
    -C target-feature=+crt-static \
    std.rs -o std.exe
