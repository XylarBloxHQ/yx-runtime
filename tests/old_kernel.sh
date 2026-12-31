#!/bin/sh
set -eu
cd "$(dirname "$0")"
yx=$(realpath "${YX:-../target/release/yx}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cc -O1 -Wall -Wextra old_kernel.c -o "$work/old_kernel"
cat > "$work/yx" <<END
#!/bin/sh
exec "$work/old_kernel" "$yx" "\$@"
END
chmod +x "$work/yx"
YX=$work/yx sh run.sh
