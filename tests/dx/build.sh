#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ../mac/env.sh
export PATH="${MINGW:-$YX_TOOLS/llvm-mingw}/bin:$PATH"

x86_64-w64-mingw32-clang++ -static -O2 -w dx11.cpp -o dx11.exe -ld3d11 -ldxgi -luuid -ldxguid
x86_64-w64-mingw32-clang -O1 hlsl.c -o hlsl.exe
