#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

here=$PWD
yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export WLR_RENDERER="${WLR_RENDERER:-gles2}"
export FLOAT=1

compile_objc glwin.m "$work/glwin"
cd "$work"
nice -n 19 timeout 60 "$here/screen.sh" timeout 40 "$yx" "$work/glwin" 2>&1 | tail -n 7
python3 -I "$here/glwin.py"
