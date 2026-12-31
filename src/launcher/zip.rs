use std::fs::File;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Component, Path};
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::*;
use std::sync::Mutex;

use crate::mac::graphics::codec::{crc32, inflate_to};

type Fallible<T> = Result<T, String>;

struct Entry {
    name: String,
    mode: u32,
    packed: bool,
    crc: u32,
    start: usize,
    packed_size: usize,
    size: usize,
}

fn number(bytes: &[u8], offset: usize, count: usize) -> Option<usize> {
    Some(
        bytes
            .get(offset..offset.checked_add(count)?)?
            .iter()
            .rev()
            .fold(0, |number, byte| number << 8 | *byte as usize),
    )
}

fn bad() -> String {
    "The downloaded file is damaged.".into()
}

fn inside(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\0')
        && Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

fn list(bytes: &[u8]) -> Option<Vec<Entry>> {
    let end = (bytes.len().saturating_sub(65557)..=bytes.len().checked_sub(22)?)
        .rev()
        .find(|i| bytes[*i..].starts_with(b"PK\x05\x06"))?;
    let (count, mut at) = (number(bytes, end + 10, 2)?, number(bytes, end + 16, 4)?);
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        if number(bytes, at, 4)? != 0x0201_4b50 {
            return None;
        }
        let field = |offset, count| number(bytes, at + offset, count);
        let (
            flags,
            method,
            crc,
            packed_size,
            size,
            name_length,
            extra_length,
            comment_length,
            attributes,
            header,
        ) = (
            field(8, 2)?,
            field(10, 2)?,
            field(16, 4)? as u32,
            field(20, 4)?,
            field(24, 4)?,
            field(28, 2)?,
            field(30, 2)?,
            field(32, 2)?,
            field(38, 4)?,
            field(42, 4)?,
        );
        let name = String::from_utf8(bytes.get(at + 46..at + 46 + name_length)?.to_vec()).ok()?;
        at += 46 + name_length + extra_length + comment_length;
        if flags & 1 != 0
            || !matches!(method, 0 | 8)
            || number(bytes, header, 4)? != 0x0403_4b50
            || !inside(&name)
        {
            return None;
        }
        let start = header + 30 + number(bytes, header + 26, 2)? + number(bytes, header + 28, 2)?;
        bytes.get(start..start.checked_add(packed_size)?)?;
        let mode = (attributes >> 16) as u32;
        let mode = if name.ends_with('/') {
            0o040755
        } else if mode & 0o170000 == 0 {
            0o100644
        } else {
            mode
        };
        entries.push(Entry {
            name,
            mode,
            packed: method == 8,
            crc,
            start,
            packed_size,
            size,
        });
    }
    Some(entries)
}

impl Entry {
    fn dir(&self) -> bool {
        self.mode & 0o170000 == 0o040000
    }

    fn link(&self) -> bool {
        self.mode & 0o170000 == 0o120000
    }

    fn read(&self, bytes: &[u8], out: &mut dyn FnMut(&[u8]) -> Option<()>) -> Option<()> {
        let bytes = &bytes[self.start..self.start + self.packed_size];
        let (mut crc, mut size) = (0, 0);
        let mut put = |data: &[u8]| {
            crc = crc32(crc, data);
            size += data.len();
            if size > self.size {
                return None;
            }
            out(data)
        };
        if self.packed {
            inflate_to(bytes, &mut put)?
        } else {
            for chunk in bytes.chunks(1 << 20) {
                put(chunk)?;
            }
        }
        (crc == self.crc && size == self.size).then_some(())
    }
}

pub fn unpack(zip: &Path, to: &Path, step: &(dyn Fn(u64, u64) + Sync)) -> Fallible<()> {
    let file = File::open(zip).map_err(|error| error.to_string())?;
    let len = file.metadata().map_err(|error| error.to_string())?.len() as usize;
    if len == 0 {
        return Err(bad());
    }

    struct Map(usize, usize);

    impl Drop for Map {
        fn drop(&mut self) {
            unsafe {
                crate::sys::munmap(self.0 as *mut _, self.1);
            }
        }
    }
    let map = unsafe { crate::sys::mmap(std::ptr::null_mut(), len, 1, 2, file.as_raw_fd(), 0) };
    if map == crate::sys::MAP_FAILED {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let map = Map(map as usize, len);
    let bytes = unsafe { std::slice::from_raw_parts(map.0 as *const u8, map.1) };
    let mut entries = list(bytes).ok_or_else(bad)?;
    let make_folder = |path: &Path| {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o755)
            .create(path)
            .map_err(|error| format!("{}: {error}", path.display()))
    };
    make_folder(to.parent().unwrap_or(to))?;
    std::fs::DirBuilder::new()
        .mode(0o755)
        .create(to)
        .map_err(|error| format!("{}: {error}", to.display()))?;
    let mut last = None;
    for entry in &entries {
        let path = to.join(&entry.name);
        let folder = if entry.dir() {
            path
        } else {
            path.parent().unwrap().into()
        };
        if last.as_ref() != Some(&folder) {
            make_folder(&folder)?;
            last = Some(folder);
        }
    }

    entries.retain(|entry| !entry.dir());
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.size));
    let total: u64 = entries.iter().map(|entry| entry.size as u64).sum();
    let (next, done, failure) = (
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        Mutex::new(None::<String>),
    );
    let write = |entry: &Entry| -> Fallible<()> {
        let path = to.join(&entry.name);
        let mut reason = None;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(if entry.mode & 0o111 != 0 {
                0o755
            } else {
                0o644
            })
            .open(&path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let whole = entry.read(bytes, &mut |data| {
            if failure.lock().unwrap().is_some() {
                return None;
            }
            if let Err(error) = file.write_all(data) {
                reason = Some(format!("{}: {error}", path.display()));
                return None;
            }
            step(
                done.fetch_add(data.len(), Relaxed) as u64 + data.len() as u64,
                total,
            );
            Some(())
        });
        if whole.is_none() {
            return Err(reason.unwrap_or_else(bad));
        }
        Ok(())
    };
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism()
            .map_or(2, |count| count.get())
            .min(4)
        {
            scope.spawn(|| {
                while let Some(entry) = entries.get(next.fetch_add(1, Relaxed)) {
                    if entry.link() {
                        continue;
                    }
                    if let Err(reason) = write(entry) {
                        failure.lock().unwrap().get_or_insert(reason);
                        return;
                    }
                }
            });
        }
    });
    if let Some(reason) = failure.into_inner().unwrap() {
        return Err(reason);
    }

    for entry in entries.iter().filter(|entry| entry.link()) {
        let mut target = vec![];
        entry
            .read(bytes, &mut |data| {
                target.extend_from_slice(data);
                (target.len() < 4096).then_some(())
            })
            .ok_or_else(bad)?;
        let target = String::from_utf8(target).map_err(|_| bad())?;
        let mut depth = Path::new(&entry.name).components().count() as i32 - 1;
        for part in Path::new(&target).components() {
            match part {
                Component::Normal(_) => depth += 1,
                Component::ParentDir => depth -= 1,
                Component::CurDir => {}
                _ => depth = -1,
            }
            if depth < 1 {
                return Err(bad());
            }
        }
        std::os::unix::fs::symlink(&target, to.join(&entry.name))
            .map_err(|entry| entry.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::process::Command;

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("yx-zip-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&path).ok();
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn archives() {
        let folder = folder("a");
        let script = r#"
import random, zipfile

DEFLATED, STORED = zipfile.ZIP_DEFLATED, zipfile.ZIP_STORED
r = random.Random(3)
big = bytes(r.choice(b'abcdefgh') for _ in range(3 << 20))

def make(path, entries):
    with zipfile.ZipFile(path, 'w') as f:
        for name, mode, data, how in entries:
            i = zipfile.ZipInfo(name)
            i.create_system = 3
            i.external_attr = mode << 16
            i.compress_type = how
            f.writestr(i, data)

make('good.zip', [
    ('A.app/', 0o040755, '', STORED),
    ('A.app/run', 0o100777, big, DEFLATED),
    ('A.app/x/y/plain', 0o100666, 'hello', STORED),
    ('A.app/empty', 0o100644, '', DEFLATED),
    ('A.app/x/link', 0o120777, 'y/plain', STORED),
])
make('up.zip', [('../evil', 0o100644, 'x', STORED)])
make('root.zip', [('/tmp/evil', 0o100644, 'x', STORED)])
make('link.zip', [('A.app/l', 0o120777, '../../evil', STORED)])
make('abs.zip', [('A.app/l', 0o120777, '/etc/passwd', STORED)])
make('twice.zip', [('A.app/f', 0o100644, 'x', STORED), ('A.app/f', 0o100644, 'y', STORED)])

data = bytearray(open('good.zip', 'rb').read())
data[200000] ^= 1
open('broken.zip', 'wb').write(data)
open('short.zip', 'wb').write(data[:300000])
open('empty.zip', 'wb').write(b'')
open('big', 'wb').write(big)
"#;
        if !Command::new("python3")
            .args(["-W", "ignore", "-c", script])
            .current_dir(&folder)
            .status()
            .is_ok_and(|status| status.success())
        {
            return;
        }
        let last = AtomicUsize::new(0);
        unpack(
            &folder.join("good.zip"),
            &folder.join("good"),
            &|done, total| {
                assert!(done <= total);
                last.fetch_max(done as usize, Relaxed);
            },
        )
        .unwrap();
        let app = folder.join("good/A.app");
        assert_eq!(last.into_inner(), (3 << 20) + 5);
        assert!(
            std::fs::read(app.join("run")).unwrap() == std::fs::read(folder.join("big")).unwrap()
        );
        assert_eq!(std::fs::read(app.join("x/link")).unwrap(), b"hello");
        assert_eq!(std::fs::read(app.join("empty")).unwrap(), b"");
        let mode = |name: &str| {
            std::fs::metadata(app.join(name))
                .unwrap()
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!((mode("run"), mode("x/y/plain")), (0o755, 0o644));
        for name in [
            "up", "root", "link", "abs", "twice", "broken", "short", "empty",
        ] {
            assert!(
                unpack(
                    &folder.join(format!("{name}.zip")),
                    &folder.join(name),
                    &|_, _| {}
                )
                .is_err(),
                "{name}"
            );
        }
        assert!(!folder.join("evil").exists() && !folder.parent().unwrap().join("evil").exists());
        assert!(
            unpack(&folder.join("good.zip"), &folder.join("good"), &|_, _| {}).is_err(),
            "never into a folder that exists"
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "needs a file"]
    fn speed() {
        let folder = folder("s");
        let begun = std::time::Instant::now();
        unpack(
            Path::new(&std::env::var("ZIP").unwrap()),
            &folder.join("new"),
            &|_, _| {},
        )
        .unwrap();
        println!("{:?} in {}", begun.elapsed(), folder.display());
        if std::env::var_os("KEEP").is_none() {
            std::fs::remove_dir_all(folder).unwrap();
        }
    }
}
