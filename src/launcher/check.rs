use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::exit;

use crate::gl::library;
use crate::mac::media::decode;
use crate::mac::metal;

const NEEDED: [(&str, &str); 7] = [
    ("libcurl.so.4", "network"),
    ("libwayland-client.so.0", "windows"),
    ("libxkbcommon.so.0", "keyboard"),
    ("libfreetype.so.6", "text"),
    ("libfontconfig.so.1", "fonts"),
    ("libz.so.1", "pictures"),
    ("libvulkan.so.1", "graphics"),
];

const USEFUL: [(&str, &str); 7] = [
    ("libturbojpeg.so.0", "JPEG pictures"),
    ("libwebp.so.7", "WebP pictures"),
    ("libpipewire-0.3.so.0", "sound"),
    ("libasound.so.2", "sound without PipeWire"),
    ("libEGL.so.1", "graphics on older cards"),
    ("libOpenGL.so.0", "graphics on older cards"),
    ("libwayland-egl.so.1", "graphics on older cards"),
];

const LIBRARY_MISSING: i32 = 1;
const NO_DESKTOP_OR_CARD: i32 = 2;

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

fn wayland_answers() -> bool {
    let screen = std::env::var_os("WAYLAND_DISPLAY").unwrap_or("wayland-0".into());
    let folder = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default();
    UnixStream::connect(PathBuf::from(folder).join(screen)).is_ok()
}

pub fn run() -> ! {
    let needed = all_there(&NEEDED);
    let useful = all_there(&USEFUL);
    let video = say(decode::plays_video(), "libavcodec.so.59 to 63", "video");

    let desktop = say(wayland_answers(), "Wayland desktop", "windows");
    let card = metal::card_name();
    let purpose = "graphics card for Vulkan";
    say(card.is_some(), card.as_deref().unwrap_or("none"), purpose);

    println!();
    if !needed {
        println!("Roblox cannot start before the missing libraries are installed.");
        exit(LIBRARY_MISSING)
    }
    if !useful || !video {
        println!("Roblox can start, but something will not work without the missing libraries.");
        exit(LIBRARY_MISSING)
    }
    if !desktop {
        println!("The libraries are there. yx needs a Wayland session to open its window.");
        exit(NO_DESKTOP_OR_CARD)
    }
    if card.is_none() {
        println!("The libraries are there. Without Vulkan, Roblox runs slower, through OpenGL.");
        exit(NO_DESKTOP_OR_CARD)
    }
    println!("Everything is there.");
    exit(0)
}
