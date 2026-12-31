#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
. "$here/env.sh"

if [ "${1:-}" = inside ]; then
    pw-link silent:monitor_FL quiet-mic:input_MONO
    exec "$here/screen.sh" "$2" "$3"
fi

yx=$(realpath "${YX:-$here/../../target/release/yx}")
program=$(mktemp -d "${XDG_RUNTIME_DIR:-/tmp}/yx-voice.XXXXXX")
trap 'rm -rf "${program:?}"' EXIT INT TERM
compile_objc "$here/voice.m" "$program/voice"
bad=0

listen() {
    env "$@" XDG_CURRENT_DESKTOP= "$here/sound.sh" -- "$here/voice.sh" inside "$yx" "$program/voice" || bad=1
}

export YX_HOME="$program/home"
listen YX_MICROPHONE=yes STATUS=3
listen YX_MICROPHONE=no STATUS=2
listen YX_MICROPHONE=ask PRESS=Allow
listen YX_MICROPHONE=ask PRESS="Don't allow"
[ $bad = 0 ] && echo "voice: every answer works" || echo FAIL
exit $bad
