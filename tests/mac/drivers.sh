#!/bin/sh
set -u
cd "$(dirname "$0")" || exit
. ./env.sh

mesa=$YX_TOOLS/mesa
if [ ! -d "$mesa" ]; then
    echo "drivers skipped: $mesa is missing"
    exit 0
fi
yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
bad=0

cards="polaris10 navi31"
if [ "${1:-}" = all ]; then
    cards="pitcairn bonaire stoney raven polaris10 vega10 navi10 navi21 navi31 vangogh gfx1201"
fi

cat > "$work/software" <<END
#!/bin/sh
export LD_LIBRARY_PATH=$mesa/lib
export VK_DRIVER_FILES=$mesa/icd/lvp_icd.x86_64.json
export YX_VK_SOFT=1
exec $yx "\$@"
END
cat > "$work/amd" <<END
#!/bin/sh
export LD_LIBRARY_PATH=$mesa/lib
export LD_PRELOAD=$mesa/lib/libamdgpu_noop_drm_shim.so
export VK_DRIVER_FILES=$mesa/icd/radeon_icd.x86_64.json
exec $yx "\$@"
END
chmod +x "$work/software" "$work/amd"

run() {
    local log=$work/$1.txt
    shift
    env LIMIT=90 "$@" ./metal.sh ${PROGRAM:-} > "$log" 2>&1
    echo "exit $?" >> "$log"
}

only_format_11_is_missing() {
    local log=$1
    [ "$(grep -c '^BAD\|^FAIL' "$log")" = 1 ] &&
        grep -q '^BAD  formats' "$log" &&
        [ "$(grep '^  no format' "$log" | sort -u)" = "  no format 11" ]
}

software_is_fine() {
    only_format_11_is_missing "$1" && ! grep -q '^vulkan:\|crashed' "$1"
}

software_layouts_are_fine() {
    grep -q '^exit 0' "$1" && ! grep -q '^BAD\|^FAIL\|^vulkan:\|crashed' "$1"
}

amd_layouts_are_fine() {
    grep -q "smoothed edges" "$1" && ! grep -q '^vulkan:\|crashed\|refused' "$1"
}

amd_is_fine() {
    grep -q "what stays in memory" "$1" &&
        ! grep -q '^vulkan:\|crashed\|refused\|driver has no' "$1"
}

report() {
    local log=$1
    local name=$(basename "$log" .txt)
    local check=$2
    local interesting=$3
    if "$check" "$log"; then
        echo "ok   $name: $(grep -v '^/' "$log" | head -n 1 | cut -d, -f1)"
    else
        echo "FAIL $name"
        grep "$interesting" "$log" | cut -c1-300 | head -n 30
        bad=1
    fi
}

run software YX="$work/software" &
run software-sets YX="$work/software" YX_HEAP=off &
run software-old YX="$work/software" YX_HEAP=off YX_VULKAN=1.3 &
PROGRAM=layouts run layouts-software YX="$work/software" &
PROGRAM=tape run tape-software YX="$work/software" WLR_RENDERER=pixman SECONDS_EACH=3 &
wait
for card in $cards; do
    run "amd-$card" YX="$work/amd" AMDGPU_GPU_ID="$card" &
    run "amd-$card-sets" YX="$work/amd" AMDGPU_GPU_ID="$card" RADV_DEBUG=noheap &
    run "amd-$card-old" YX="$work/amd" AMDGPU_GPU_ID="$card" RADV_DEBUG=noheap YX_VULKAN=1.3 &
    PROGRAM=layouts run "layouts-amd-$card" YX="$work/amd" AMDGPU_GPU_ID="$card" &
    PROGRAM=tape run "tape-amd-$card" YX="$work/amd" AMDGPU_GPU_ID="$card" BLIND=1 SECONDS_EACH=2 &
    wait
done

for log in "$work"/software*.txt; do
    report "$log" software_is_fine '^BAD\|^FAIL\|^  \|^vulkan:\|crashed\|^exit'
done
report "$work/layouts-software.txt" software_layouts_are_fine '^BAD\|^FAIL\|^vulkan:\|crashed\|^exit'
for log in "$work"/tape-*.txt; do
    report "$log" software_layouts_are_fine '^BAD\|^FAIL\|^vulkan:\|crashed\|^exit\|^  '
done
for log in "$work"/layouts-amd-*.txt; do
    report "$log" amd_layouts_are_fine '^vulkan:\|crashed\|refused\|^exit'
done
for log in "$work"/amd-*.txt; do
    report "$log" amd_is_fine '^vulkan:\|crashed\|refused\|driver\|MB,\|^exit'
done
exit $bad
