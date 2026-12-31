#![allow(clashing_extern_declarations, suspicious_runtime_symbol_definitions)]
#![cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]

#[cfg(target_arch = "x86_64")]
mod audio;
#[cfg(target_arch = "x86_64")]
mod crt;
#[cfg(target_arch = "x86_64")]
mod d3d;
#[cfg(target_arch = "x86_64")]
mod dxbc;
#[cfg(target_arch = "x86_64")]
mod files;
mod gl;
#[cfg(target_arch = "x86_64")]
mod gui;
mod json;
#[cfg(target_arch = "x86_64")]
mod kernel;
mod launcher;
mod mac;
#[cfg(target_arch = "x86_64")]
mod objects;
mod order;
#[cfg(target_arch = "x86_64")]
mod pe;
#[cfg(target_arch = "x86_64")]
mod seh;
mod sys;
#[cfg(target_arch = "x86_64")]
mod thread;
mod util;
#[cfg(target_arch = "x86_64")]
mod wayland;
#[cfg(target_arch = "x86_64")]
mod wgl;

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
    run_windows_program(program, &args)
}

#[cfg(target_arch = "x86_64")]
fn run_windows_program(program: &Path, args: &[String]) -> ! {
    kernel::init(args);
    match pe::load(program) {
        Ok(module) => unsafe {
            seh::init();
            thread::run_main(module)
        },
        Err(e) => fail(e),
    }
}

#[cfg(not(target_arch = "x86_64"))]
fn run_windows_program(program: &Path, _args: &[String]) -> ! {
    fail(format!("{}: not a Mac program", program.display()))
}

#[cfg(target_arch = "x86_64")]
fn check_windows_program(program: &Path) -> Result<Vec<(String, String, bool)>, String> {
    pe::check(program)
}

#[cfg(not(target_arch = "x86_64"))]
fn check_windows_program(program: &Path) -> Result<Vec<(String, String, bool)>, String> {
    Err(format!("{}: not a Mac program", program.display()))
}

fn list_missing(program: &Path) {
    let functions = if mac::is_mac(program) {
        mac::check(program)
    } else {
        check_windows_program(program)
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
