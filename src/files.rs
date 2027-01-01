use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

const ON_MACOS: bool = cfg!(target_os = "macos");

fn own_home() -> PathBuf {
    std::env::var_os("HOME").map_or("/tmp".into(), PathBuf::from)
}

pub fn chosen_folder(variable: &str, usual: &str) -> PathBuf {
    std::env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map_or_else(|| own_home().join(usual), PathBuf::from)
}

pub fn data_dir() -> PathBuf {
    let usual = if ON_MACOS {
        "Library/Application Support"
    } else {
        ".local/share"
    };
    chosen_folder("XDG_DATA_HOME", usual).join("yx")
}

pub fn microphone_answer() -> PathBuf {
    data_dir().join("microphone")
}

pub fn config_dir() -> PathBuf {
    let usual = if ON_MACOS {
        "Library/Application Support"
    } else {
        ".config"
    };
    chosen_folder("XDG_CONFIG_HOME", usual)
}

pub fn home() -> String {
    static HOME: OnceLock<String> = OnceLock::new();
    HOME.get_or_init(|| {
        let home = std::env::var("YX_HOME")
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| {
                let home = if ON_MACOS {
                    own_home()
                } else {
                    data_dir().join("home")
                };
                home.to_string_lossy().into_owned()
            });
        fs::create_dir_all(format!("{home}/Library/Preferences")).ok();
        home
    })
    .clone()
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub fn run_folder(part: &str) -> Option<PathBuf> {
    extern "C" {
        fn getuid() -> u32;
    }
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    let user = unsafe { getuid() };
    let private = |folder: PathBuf| {
        DirBuilder::new().mode(0o700).create(&folder).ok();
        let found = fs::symlink_metadata(&folder).ok()?;
        let ours = found.is_dir() && found.uid() == user && found.mode() & 0o022 == 0;
        if ours && found.mode() & 0o077 != 0 {
            fs::set_permissions(&folder, Permissions::from_mode(0o700)).ok()?;
        }
        ours.then_some(folder)
    };
    let folder = FOLDER.get_or_init(|| {
        let given = std::env::var_os("XDG_RUNTIME_DIR").filter(|value| !value.is_empty());
        private(match given {
            Some(folder) => PathBuf::from(folder).join("yx"),
            None => format!("/tmp/yx-{user}").into(),
        })
    });
    if part.is_empty() {
        folder.clone()
    } else {
        private(folder.as_ref()?.join(part))
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub fn own_temporary() -> PathBuf {
    data_dir().join("tmp/")
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub fn use_own_temporary() {
    if std::env::var_os("TMPDIR").is_some() {
        return;
    }
    let folder = own_temporary();
    let made = DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&folder);
    if made.is_ok() {
        std::env::set_var("TMPDIR", folder);
    }
}

pub fn write_private(path: &Path, bytes: &[u8], sync: bool) -> std::io::Result<()> {
    let parent = path.parent().unwrap();
    if !parent.is_dir() {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
    }
    let name = path.file_name().unwrap().to_string_lossy();
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let (new, mut file) = loop {
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let new = parent.join(format!(".{name}.{}.{sequence}", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&new)
        {
            Ok(file) => break (new, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    file.write_all(bytes)
        .and_then(|_| if sync { file.sync_data() } else { Ok(()) })
        .and_then(|_| fs::rename(&new, path))
        .inspect_err(|_| {
            fs::remove_file(&new).ok();
        })
}

extern "C" {
    fn mmap(at: usize, size: usize, rights: i32, flags: i32, file: i32, from: i64) -> usize;
    fn munmap(at: usize, size: usize) -> i32;
}

pub struct Mapped {
    at: usize,
    size: usize,
}

impl Mapped {
    pub fn open(path: &Path) -> std::io::Result<Mapped> {
        const READ: i32 = 1;
        const PRIVATE: i32 = 2;
        const FAILED: usize = !0;
        let file = File::open(path)?;
        let size = file.metadata()?.len() as usize;
        if size == 0 {
            return Ok(Mapped { at: 1, size });
        }
        let at = unsafe { mmap(0, size, READ, PRIVATE, file.as_raw_fd(), 0) };
        if at == FAILED {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Mapped { at, size })
    }
}

impl std::ops::Deref for Mapped {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.at as *const u8, self.size) }
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        unsafe {
            munmap(self.at, self.size);
        }
    }
}

#[cfg(test)]
mod private_write_tests {
    use super::*;

    #[test]
    fn competing_writes_are_complete_and_private() {
        let folder = std::env::temp_dir().join(format!("yx-private-test-{}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&folder).unwrap();
        let path = folder.join("nested/state");
        let first = vec![b'a'; 8192];
        let second = vec![b'b'; 8192];
        std::thread::scope(|scope| {
            scope.spawn(|| write_private(&path, &first, false).unwrap());
            scope.spawn(|| write_private(&path, &second, false).unwrap());
        });
        let found = fs::read(&path).unwrap();
        assert!(found == first || found == second);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(folder).unwrap();
    }
}
