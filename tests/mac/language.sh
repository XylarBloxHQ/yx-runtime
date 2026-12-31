#!/bin/sh
set -eu
cd "$(dirname "$0")"
. ./env.sh

yx=$(realpath "${YX:-../../target/release/yx}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export DBUS_SESSION_BUS_ADDRESS="$NO_SESSION_BUS" HOME="$work"
export XDG_CONFIG_HOME= XDG_DATA_HOME= XDG_CACHE_HOME=
contents=$work/Language.app/Contents
bad=0

mkdir -p "$contents/MacOS"
compile_objc language.m "$contents/MacOS/language"
write_plist "$contents/Info.plist" \
    CFBundleExecutable language \
    CFBundleIdentifier org.yx.language \
    CFBundleDevelopmentRegion en
for language in en de pt-br ja zh-Hans zh-Hant; do
    mkdir -p "$contents/Resources/$language.lproj"
    echo '"yes" = "yes";' > "$contents/Resources/$language.lproj/Localizable.strings"
done

expect() {
    local name=$1
    local list=$2
    local languages=$3
    local locale=$4
    local parts=$5
    local texts=$6
    {
        echo "languages: $languages"
        echo "defaults: $languages"
        echo "locale: $locale $locale"
        echo "parts: $parts"
        echo "texts: $texts"
    } > "$work/expected"
    env -u LC_ALL -u LC_MESSAGES LANG="$name" LANGUAGE="$list" \
        timeout 30 "$yx" "$contents/MacOS/language" > "$work/found" 2> "$work/errors" || true
    if cmp -s "$work/expected" "$work/found"; then
        echo "ok   $name $list"
    else
        echo "FAIL $name $list"
        diff "$work/expected" "$work/found" || true
        tail -n 5 "$work/errors"
        bad=1
    fi
}

expect de_DE.UTF-8 '' de-DE de_DE 'de DE ,' 'de en'
expect pt_BR.UTF-8 '' pt-BR pt_BR 'pt BR ,' 'pt-br en'
expect zh_TW.UTF-8 '' zh-Hant-TW zh_TW 'zh TW .' 'zh-Hant en'
expect zh_CN.UTF-8 '' zh-Hans-CN zh_CN 'zh CN .' 'zh-Hans en'
expect ja_JP.UTF-8 '' ja-JP ja_JP 'ja JP .' 'ja en'
expect sv_SE.UTF-8 'sv:de' 'sv de sv-SE' sv_SE 'sv SE ,' 'de en'
expect C '' en-US en_US 'en US .' en
expect C.UTF-8 'de' en-US en_US 'en US .' en
exit $bad
