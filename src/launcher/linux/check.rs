use std::process::exit;

use super::vr_software;
use crate::library::library;
use crate::mac::appkit::ui::x11;
use crate::mac::appkit::wl;
use crate::mac::media::decode;
use crate::mac::metal;
use crate::sys;

const NEEDED: [(&str, &str); 6] = [
    ("libcurl.so.4", "network"),
    ("libxkbcommon.so.0", "keyboard"),
    ("libfreetype.so.6", "text"),
    ("libfontconfig.so.1", "fonts"),
    ("libz.so.1", "pictures"),
    ("libvulkan.so.1", "graphics"),
];

const USEFUL: [(&str, &str); 4] = [
    ("libturbojpeg.so.0", "JPEG pictures"),
    ("libwebp.so.7", "WebP pictures"),
    ("libEGL.so.1", "graphics on older cards"),
    ("libOpenGL.so.0", "graphics on older cards"),
];

const SOUND: [(&str, &str); 2] = [
    ("libasound.so.2", "sound without PipeWire"),
    ("libpipewire-0.3.so.0", "sound"),
];

const WAYLAND: [(&str, &str); 2] = [
    ("libwayland-client.so.0", "windows"),
    ("libwayland-egl.so.1", "graphics on older cards"),
];

const X11: [(&str, &str); 7] = [
    ("libX11.so.6", "windows"),
    ("libXi.so.6", "turning the camera"),
    ("libXrandr.so.2", "screens"),
    ("libXcursor.so.1", "mouse pointers"),
    ("libXext.so.6", "windows on top"),
    ("libX11-xcb.so.1", "keyboard"),
    ("libxkbcommon-x11.so.0", "keyboard"),
];

const CANNOT_START: i32 = 1;
const NO_DESKTOP_OR_CARD: i32 = 2;
const SOMETHING_WILL_NOT_WORK: i32 = 3;

fn say(good: bool, name: &str, purpose: &str) -> bool {
    println!(
        "{:<8} {name:<24} {purpose}",
        if good { "ok" } else { "MISSING" }
    );
    good
}

fn all_there(libraries: &[(&str, &str)]) -> bool {
    libraries
        .iter()
        .filter(|(name, purpose)| !say(library(name) != 0, name, purpose))
        .count()
        == 0
}

fn desktop() -> Option<(&'static str, &'static [(&'static str, &'static str)])> {
    if wl::lib().is_some() {
        Some(("Wayland desktop", &WAYLAND))
    } else if x11::desk().is_some() {
        Some(("X11 desktop", &X11))
    } else {
        None
    }
}

fn says_x11() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_some()
}

pub fn run(for_every_desktop: bool, tips: impl Fn() -> Vec<String>) -> ! {
    let desktop = desktop();
    let (name, libraries) = desktop.unwrap_or(if says_x11() {
        ("X11 desktop", &X11)
    } else {
        ("Wayland or X11 desktop", &WAYLAND)
    });
    let needed = if for_every_desktop {
        all_there(&NEEDED) & all_there(&WAYLAND) & all_there(&X11)
    } else {
        all_there(&NEEDED) & all_there(libraries)
    };
    let sound = if sys::freebsd_below().is_some() {
        &SOUND[..1]
    } else {
        &SOUND
    };
    let useful = all_there(&USEFUL) & all_there(sound);
    let video = say(decode::plays_video(), "libavcodec.so.59 to 63", "video");

    let desktop = say(desktop.is_some(), name, "windows");
    let card = metal::card_name();
    let purpose = "graphics card for Vulkan";
    say(card.is_some(), card.as_deref().unwrap_or("none"), purpose);
    if let Some(name) = vr_software() {
        say(true, &name, "VR headsets");
    }

    println!();
    if !needed {
        println!("Roblox cannot start before the missing libraries are installed.");
        exit(CANNOT_START)
    }
    if !useful || !video {
        println!("Roblox can start, but something will not work without the missing libraries.");
        exit(SOMETHING_WILL_NOT_WORK)
    }
    if !desktop {
        println!("The libraries are there. yx needs a Wayland or X11 desktop to open its window.");
        exit(NO_DESKTOP_OR_CARD)
    }
    if card.is_none() {
        println!("The libraries are there. Without Vulkan, Roblox runs slower, through OpenGL.");
    } else {
        println!("Everything is there.");
    }
    for tip in tips() {
        println!("Tip: {tip}");
    }
    exit(if card.is_none() {
        NO_DESKTOP_OR_CARD
    } else {
        0
    })
}
