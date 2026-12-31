#!/bin/sh
set -eu
. "$(dirname "$0")/env.sh"

trap stop_screen EXIT INT TERM
start_screen
"$@"
