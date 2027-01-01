#![allow(clashing_extern_declarations, suspicious_runtime_symbol_definitions)]
#![cfg_attr(
    not(all(target_os = "linux", target_arch = "x86_64")),
    allow(dead_code, unused_imports)
)]

#[cfg(target_os = "macos")]
mod apple;
mod files;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod gl;
mod graphics;
#[cfg(not(target_os = "macos"))]
mod heat;
mod json;
mod launcher;
mod library;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod mac;
mod net;
mod order;
#[cfg_attr(target_os = "freebsd", path = "power/freebsd.rs")]
mod power;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod programs;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod sys;
mod util;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod windows;
mod words;

use std::process::exit;

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
use mac::system::thread_start as prepare_thread;

const USAGE: &str = "\
Usage: yx                    opens what you chose: the launcher, Roblox or both
       yx launcher           opens the launcher
       yx play [link]        starts Roblox, after an update if there is one
       yx update             only updates yx and Roblox
       yx setup              puts yx into the menu
       yx check              says what this computer lacks for Roblox
       yx report             prints what helps to find a problem
       yx --version\n       yx --licenses\n       yx --xylarblox-capabilities";
const USAGE_FOR_PROGRAMS: &str = "       \
       yx program.exe|program.app [arguments]
       yx --check program    lists the functions it needs that are missing";

pub fn build_name() -> &'static str {
    option_env!("YX_BUILD").unwrap_or("own build")
}

#[cfg(target_os = "macos")]
unsafe fn prepare_thread() {}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if launcher::wanted(&args) {
        launcher::run(&args);
    }
    match args.first().map(String::as_str) {
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        Some("--xylarblox-capabilities") => println!("xylarblox-yx-v1 microphone clipboard"),
        Some("--version") => println!("yx {} ({})", env!("CARGO_PKG_VERSION"), build_name()),
        Some("--licenses") => {
            println!("yx\n{}", include_str!("../LICENSE"));
            #[cfg(yx_blood_raster)]
            println!("Blood\n{}", include_str!("../blood/LICENSE"));
        }
        #[cfg(target_os = "macos")]
        Some("--bundle") if args.len() > 1 => launcher::write_bundle(args[1].as_ref()),
        #[cfg(not(target_os = "macos"))]
        Some("--check") if args.len() > 1 => programs::list_missing(args[1].as_ref()),
        #[cfg(not(target_os = "macos"))]
        Some(word) if !word.starts_with("--") => programs::run(&args),
        _ => {
            eprintln!("{USAGE}");
            if !cfg!(target_os = "macos") {
                eprintln!("{USAGE_FOR_PROGRAMS}");
            }
            exit(2)
        }
    }
}
