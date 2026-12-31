#!/bin/sh
cd "$(dirname "$0")/.." || exit
yx=${YX:-target/release/yx}
PROCESSOR=${PROCESSOR:-x86_64}
bad=0
export TMPDIR="${TMPDIR:-/tmp}"
home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT

check() {
    local program=$1
    local wanted_status=$2
    local wanted_text=$3
    shift 3
    output=$("$yx" "tests/$program" "$@" 2>&1)
    status=$?
    if [ $status = "$wanted_status" ] && echo "$output" | grep -qF "$wanted_text"; then
        echo "ok   $program"
    else
        echo "FAIL $program (exit $status)"
        echo "$output"
        bad=1
    fi
}

if [ "$PROCESSOR" = x86_64 ] && [ "${WINDOWS:-yes}" = yes ]; then
    check win/basic.exe 5 "args 2 hello world" "hello world"
    check win/basic.exe 5 "scan 77 atoi 123"
    check win/std.exe 3 "panic caught true"
    check win/cpp.exe 9 "again 5"
    check dx/dx11.exe 0 "all good"
fi

if [ "$PROCESSOR" = arm64 ]; then
    check mac/instructions 0 "instructions ok"
fi

check mac/basic 6 "args 2 hello world" "hello world"
check mac/basic 6 "threads 80000 tls 34 main 7"
check mac/std 3 "panic caught true"
check mac/objc 0 "objc ok"
check mac/swap 0 "swap ok"
check mac/gcd 0 "gcd ok"
check mac/foundation1 0 "foundation1 ok"
check mac/foundation2 0 "foundation2 ok"
check mac/foundation3 0 "foundation3 ok"
YX_HOME=$home check mac/foundation4 0 "foundation4 ok"
YX_HOME=$home check mac/foundation5 0 "foundation5 ok"
YX_HOME=$home check mac/foundation5 134 "handler Boom: on purpose" uncaught
check mac/posix 0 "posix ok"
check mac/posix_mach 0 "mach ok"
check mac/posix_text 0 "text ok"
check mac/posix_own 0 "own ok"
check mac/posix_unwind 0 "unwind ok"
check mac/posix_ipc 0 "ipc ok"
tests/mac/cxx/run.sh $yx || bad=1
exit $bad
