use std::path::Path;
use std::process::exit;

use crate::mac;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use crate::windows::{kernel, pe, seh, thread};

type Functions = Vec<(String, String, bool)>;

pub fn run(args: &[String]) -> ! {
    let program = Path::new(&args[0]);
    if mac::is_mac(program) {
        mac::run(args);
    }
    run_windows_program(program, args)
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn run_windows_program(program: &Path, args: &[String]) -> ! {
    kernel::init(args);
    match pe::load(program) {
        Ok(module) => unsafe {
            seh::init();
            thread::run_main(module)
        },
        Err(error) => fail(error),
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn run_windows_program(program: &Path, _args: &[String]) -> ! {
    fail(format!("{}: not a Mac program", program.display()))
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn check_windows_program(program: &Path) -> Result<Functions, String> {
    pe::check(program)
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn check_windows_program(program: &Path) -> Result<Functions, String> {
    Err(format!("{}: not a Mac program", program.display()))
}

pub fn list_missing(program: &Path) {
    let functions = if mac::is_mac(program) {
        mac::check(program)
    } else {
        check_windows_program(program)
    }
    .unwrap_or_else(|error| fail(error));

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
    exit(1)
}
