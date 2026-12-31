#![allow(clashing_extern_declarations, suspicious_runtime_symbol_definitions)]

mod audio;
mod crt;
mod d3d;
mod dxbc;
mod files;
mod gl;
mod gui;
mod json;
mod kernel;
mod launcher;
mod mac;
mod objects;
mod pe;
mod seh;
mod sys;
mod thread;
mod util;
mod wayland;

use std::path::Path;

const USAGE: &str = "\
Usage: yx                    opens what you chose: the launcher, Roblox or both
       yx launcher           opens the launcher
       yx play [link]        starts Roblox, after an update if there is one
       yx update             only updates yx and Roblox
       yx setup              puts yx into the menu
       yx check              says what this PC lacks for Roblox
       yx report             prints what helps to find a problem
       yx program.exe|program.app [arguments]
       yx --check program    lists the functions it needs that are missing
       yx --version";

pub fn build_name() -> &'static str {
    option_env!("YX_BUILD").unwrap_or("own build")
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let check = args.first().is_some_and(|a| a == "--check");
    if check {
        args.remove(0);
    } else if launcher::wanted(&args) {
        launcher::run(&args);
    }

    if args.first().is_some_and(|a| a == "--version") {
        println!("yx {} ({})", env!("CARGO_PKG_VERSION"), build_name());
        return;
    }
    if args.is_empty() || args[0].starts_with("--") {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }

    let program = Path::new(&args[0]);
    if check {
        list_missing(program);
        return;
    }
    if mac::is_mac(program) {
        mac::run(&args);
    }
    kernel::init(&args);
    match pe::load(program) {
        Ok(module) => unsafe {
            seh::init();
            thread::run_main(module)
        },
        Err(e) => fail(e),
    }
}

fn list_missing(program: &Path) {
    let functions = if mac::is_mac(program) {
        mac::check(program)
    } else {
        pe::check(program)
    }
    .unwrap_or_else(|e| fail(e));

    let mut missing: Vec<_> = functions.iter().filter(|(_, _, found)| !found).collect();
    missing.sort();
    for (library, name, _) in &missing {
        println!("{library:<44} {name}");
    }
    println!(
        "{} of {} functions exist",
        functions.len() - missing.len(),
        functions.len()
    );
}

fn fail(error: String) -> ! {
    eprintln!("yx: {error}");
    std::process::exit(1)
}
