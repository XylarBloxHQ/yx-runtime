#!/bin/sh
python3 "$(dirname "$0")/notes.py" &
notes=$!
sleep 1
"$@"
status=$?
kill $notes
exit $status
