use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use crate::launcher::renew::{beside, starts, Packed};
use crate::launcher::{explain, Fallible};

pub const ARCHIVE: &str = if cfg!(target_arch = "aarch64") {
    "yx-linux-aarch64.tar.gz"
} else {
    "yx-linux-x86_64.tar.gz"
};

pub fn own_place() -> Option<PathBuf> {
    fs::canonicalize(std::env::current_exe().ok()?).ok()
}

pub fn replace(file: &Path, packed: &[Packed], version: &str) -> Fallible<()> {
    let program = packed.iter().find(|file| file.name == "yx");
    let program = program.ok_or("The new yx is not in its archive.")?;
    let new = beside(file, "new");
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(program.rights & 0o777 | 0o700)
        .open(&new)
        .and_then(|mut out| out.write_all(program.content).and_then(|_| out.sync_data()));
    let result = match written {
        Err(error) => Err(explain(&error)),
        Ok(()) if !starts(&new, version) => Err("The new yx does not start here.".into()),
        Ok(()) => fs::rename(&new, file).map_err(|error| explain(&error)),
    };
    if result.is_err() {
        fs::remove_file(&new).ok();
    }
    result
}
