#!/bin/sh
yx=$(realpath "$1")
cd "$(dirname "$0")" || exit
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
bad=0

run() {
    { "$yx" "$@" > "$work/output" 2> "$work/errors"; } 2> /dev/null
    status=$?
}

check() {
    local name=$1
    local wanted_status=$2
    local wanted_output=$3
    : > "$work/diff"
    if [ "$status" = "$wanted_status" ] && diff "$work/output" "$wanted_output" > "$work/diff"; then
        echo "ok   mac/cxx $name"
    else
        echo "FAIL mac/cxx $name (exit $status)"
        [ ! -s "$work/diff" ] || head -n 20 "$work/diff"
        tail -n 5 "$work/output"
        head -n 20 "$work/errors"
        bad=1
    fi
}

PROCESSOR=${PROCESSOR:-x86_64}
if [ -f "changes_$PROCESSOR.sed" ]; then
    sed -f "changes_$PROCESSOR.sed" stream.txt > "$work/stream.txt"
else
    cp stream.txt "$work/stream.txt"
fi

cp text.txt "$work/text.txt"
[ "$(uname)" != FreeBSD ] || sed -i '' 's/-nan/nan/' "$work/text.txt"

for name in throw text thread stream lib file rest; do
    for kind in 0 2 _own; do
        rm -rf "$work/files"
        case $name in
            file | rest) run "out/$name$kind" "$work/files" ;;
            *) run "out/$name$kind" ;;
        esac
        wanted=$name.txt
        [ "$name" != stream ] && [ "$name" != text ] || wanted=$work/$name.txt
        check "$name$kind" 0 "$wanted"
    done
done

for level in 0 2; do
    run "out/mixed$level"
    tail -n 1 "$work/output" > "$work/last"
    mv "$work/last" "$work/output"
    echo "mixed ok" > "$work/wanted"
    check "mixed$level" 0 "$work/wanted"
done

printf 'word 21 rest\nline one\n\nlast' > "$work/input"
run out/stream2 x < "$work/input"
check "cin and cout" 0 stdio.txt

for case in u=9 n=9 r=9 t=9 d=134; do
    run out/throw2 "${case%=*}"
    : > "$work/output"
    check "terminate $case" "${case#*=}" /dev/null
done

exit $bad
