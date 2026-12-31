#!/bin/sh
printf test | gnome-keyring-daemon --unlock --components=secrets \
    --control-directory="$XDG_RUNTIME_DIR/keyring" --foreground > /dev/null 2>&1 &
keyring=$!
for try in 1 2 3 4 5 6 7 8 9 10; do
    busctl --user status org.freedesktop.secrets > /dev/null 2>&1 && break
    sleep 0.2
done
"$@"
status=$?
kill $keyring
exit $status
