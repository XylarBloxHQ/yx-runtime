#!/bin/sh
set -eu
root=${1:?a new folder}
mkdir "$root"
mkdir -p "$root/sys" "$root/dev" "$root/devices" "$root/empty/sys" "$root/empty/dev"

write_bytes() {
    for byte in $1; do
        printf "\\$(printf %03o "0x$byte")"
    done
}

add_input() {
    local number=$1
    local device=$root/devices/$2
    local name=$3
    local vendor=$4
    local product=$5
    local keys=$6
    local axes=$7
    local rumble=$8
    local driver=$9
    local input=$device/input$number

    mkdir -p "$input/id" "$input/capabilities" "$root/drivers/$driver" "$root/sys/event$number"
    ln -sfn "$root/drivers/$driver" "$device/driver"
    ln -sfn "$device" "$input/device"
    ln -sfn "$input" "$root/sys/event$number/device"
    echo "$name" > "$input/name"
    echo "$vendor" > "$input/id/vendor"
    echo "$product" > "$input/id/product"
    echo 0003 > "$input/id/bustype"
    echo 0100 > "$input/id/version"
    echo "$keys" > "$input/capabilities/key"
    echo "$axes" > "$input/capabilities/abs"
    echo "$rumble" > "$input/capabilities/ff"
    mkfifo "$root/dev/event$number"
}

add_axes() {
    local input=$root/devices/$1
    local range=$2
    shift 2
    for axis; do
        echo "$axis $range" >> "$input/absinfo"
    done
}

add_xbox_pad() {
    add_input 5 usb1 "Microsoft X-Box 360 pad" 045e 028e \
        "7cdb000000000000 0 0 0 0" 3003f "107030000 0" xpad
    add_axes usb1/input5 "0 -32768 32767 16 128 0" 0 1 3 4
    add_axes usb1/input5 "0 0 255 0 0 0" 2 5
    add_axes usb1/input5 "0 -1 1 0 0 0" 16 17
}

add_dualsense() {
    local pad=usb2/0003:054C:0CE6.0001
    local name="Sony Interactive Entertainment DualSense Wireless Controller"
    add_input 6 $pad "$name" 054c 0ce6 \
        "7fdb000000000000 0 0 0 0" 3003f "107030000 0" playstation
    add_input 7 $pad "$name Touchpad" 054c 0ce6 \
        "2420 10000 0 0 0 0" 260800000000003 0 playstation
    add_axes $pad/input6 "128 0 255 0 0 0" 0 1 3 4
    add_axes $pad/input6 "0 0 255 0 0 0" 2 5
    add_axes $pad/input6 "0 -1 1 0 0 0" 16 17

    mkdir -p "$root/devices/$pad/hidraw/hidraw3" "$root/devices/$pad/power_supply/ps"
    mkfifo "$root/dev/hidraw3"
    echo 75 > "$root/devices/$pad/power_supply/ps/capacity"
    echo Charging > "$root/devices/$pad/power_supply/ps/status"
    echo 03 > "$root/devices/usb2/bInterfaceNumber"
    write_bytes "05 01 09 05 a1 01 85 01 09 30 09 31 09 32 09 35 15 00 26 ff 00 75 08 95 04 81 02 \
        09 39 15 00 25 07 75 04 95 01 81 42 05 09 19 01 29 0e 15 00 25 01 75 01 95 0e 81 02 \
        75 06 95 01 81 01 85 02 06 00 ff 09 20 75 08 95 2f 91 02 c0" \
        > "$root/devices/$pad/report_descriptor"
}

add_joystick() {
    local stick=usb3/0003:0079:0006.0002
    add_input 8 $stick "Generic USB Joystick" 0079 0006 \
        "fff00000000 0 0 0 0" 30027 0 hid-generic
    add_axes $stick/input8 "127 0 255 0 15 0" 0 1 2 5
    add_axes $stick/input8 "0 -1 1 0 0 0" 16 17
    write_bytes "05 01 09 04 a1 01 09 30 09 31 09 32 09 35 15 00 26 ff 00 75 08 95 04 81 02 \
        09 39 15 00 25 07 75 04 95 01 81 42 05 09 19 01 29 0c 15 00 25 01 75 01 95 0c 81 02 c0" \
        > "$root/devices/$stick/report_descriptor"
}

add_keyboard() {
    local keyboard=usb4/0003:1234:5678.0003
    add_input 9 $keyboard Keyboard 1234 5678 \
        "1000000000007 ff9f207ac14057ff febeffdfffefffff fffffffffffffffe" 0 0 hid-generic
    write_bytes "05 01 09 06 a1 01 05 07 19 e0 29 e7 15 00 25 01 75 01 95 08 81 02 c0" \
        > "$root/devices/$keyboard/report_descriptor"
}

add_xbox_pad
add_dualsense
add_joystick
add_keyboard
