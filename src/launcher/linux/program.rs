use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use super::facts;
use crate::launcher::renew::{beside, starts, Packed};
use crate::launcher::{explain, Fallible};

const FOR_FREEBSD: &str = "yx-freebsd-x86_64.tar.gz";
const FOR_LINUX: &str = if cfg!(target_arch = "aarch64") {
    "yx-linux-aarch64.tar.gz"
} else {
    "yx-linux-x86_64.tar.gz"
};

fn runs_native_programs(system: &str, libraries: &Path) -> bool {
    const OLDEST: [u32; 2] = [14, 5];
    const NEEDED: [&str; 5] = [
        "libcurl.so.4",
        "libfontconfig.so.1",
        "libfreetype.so.6",
        "libvulkan.so.1",
        "libxkbcommon.so.0",
    ];
    let version = system.strip_prefix("FreeBSD ").unwrap_or("");
    let mut numbers = version
        .split(|letter: char| !letter.is_ascii_digit())
        .map(|number| number.parse().unwrap_or(0));
    let mut next = || numbers.next().unwrap_or(0);
    [next(), next()] >= OLDEST && NEEDED.iter().all(|name| libraries.join(name).exists())
}

pub fn has_a_better_kind() -> bool {
    let libraries = Path::new("/usr/local/lib");
    facts::freebsd_below().is_some_and(|system| runs_native_programs(system, libraries))
}

pub fn archive() -> &'static str {
    if cfg!(target_os = "freebsd") || has_a_better_kind() {
        FOR_FREEBSD
    } else {
        FOR_LINUX
    }
}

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

#[cfg(test)]
#[test]
fn a_linux_build_finds_out_that_freebsd_can_do_it_itself() {
    let folder = std::env::temp_dir().join(format!("yx-native-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let runs = |system| runs_native_programs(system, &folder);
    assert!(!runs("FreeBSD 14.5-RELEASE"));
    for name in ["curl.so.4", "fontconfig.so.1", "freetype.so.6"] {
        fs::write(folder.join(format!("lib{name}")), "").unwrap();
    }
    assert!(!runs("FreeBSD 14.5-RELEASE"));
    for name in ["vulkan.so.1", "xkbcommon.so.0"] {
        fs::write(folder.join(format!("lib{name}")), "").unwrap();
    }
    assert!(runs("FreeBSD 14.5-RELEASE"));
    assert!(runs("FreeBSD 15.0-CURRENT"));
    assert!(!runs("FreeBSD 14.4-RELEASE-p2"));
    assert!(!runs("FreeBSD 13.5-RELEASE"));
    assert!(!runs("FreeBSD "));
    fs::remove_dir_all(folder).unwrap();
}
