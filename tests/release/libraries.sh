#!/bin/sh
set -eu

out=$1
here=$(mktemp -d)
trap 'rm -rf "${here:?}"' EXIT

packages="libX11 libX11-xcb libXi libXrandr libXcursor libXext libxkbcommon libxkbcommon-x11
    libwayland-client libwayland-egl freetype fontconfig zlib vulkan-loader turbojpeg libwebp"
wanted="libX11.so.6 libX11-xcb.so.1 libXi.so.6 libXrandr.so.2 libXcursor.so.1 libXext.so.6
    libxkbcommon.so.0 libxkbcommon-x11.so.0 libwayland-client.so.0 libwayland-egl.so.1
    libfreetype.so.6 libfontconfig.so.1 libz.so.1 libvulkan.so.1 libturbojpeg.so.0 libwebp.so.7"
from_the_system="libc.so|libm.so|libdl.so|libpthread.so|librt.so|libgcc_s.so|ld-linux"

dnf install -y epel-release
dnf install -y patchelf $packages liberation-sans-fonts

for name in $wanted; do
    echo "/usr/lib64/$name"
    ldd "/usr/lib64/$name" | awk '$3 ~ /^\// { print $3 }' | grep -Ev "$from_the_system" || true
done | sort -u > "$here/list"

mkdir "$here/lib"
while read -r file; do
    name=$(basename "$file")
    cp -L "$file" "$here/lib/$name"
    chmod 755 "$here/lib/$name"
    patchelf --set-rpath '$ORIGIN' "$here/lib/$name"
    rpm -qf --qf '%{NAME}\n' "$(readlink -f "$file")"
done < "$here/list" | sort -u > "$here/packages"

cp /usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf "$here/lib/plain.ttf"
cp /usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf "$here/lib/bold.ttf"
echo liberation-sans-fonts >> "$here/packages"
echo liberation-fonts-common >> "$here/packages"

mkdir "$here/lib/licenses"
while read -r package; do
    rpm -q --qf '%{NAME} %{VERSION}-%{RELEASE}, %{LICENSE}, %{URL}\n' "$package" >> "$here/lib/licenses/list.txt"
    rpm -q --licensefiles "$package" | while read -r file; do
        [ -f "$file" ] || continue
        mkdir -p "$here/lib/licenses/$package"
        cp -L "$file" "$here/lib/licenses/$package/"
    done
done < "$here/packages"
cat "$here/lib/licenses/list.txt"

for name in $wanted; do
    ! ldd "$here/lib/$name" | grep "not found" || exit 1
done

tar -czf "$out" -C "$here/lib" .
ls -l "$out"
