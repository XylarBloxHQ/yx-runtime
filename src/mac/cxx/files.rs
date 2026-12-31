use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::{fs, io};

use super::errors::{generic_category, system_error, text_end, Code};
use super::except::throw_new;
use super::text::{self, put, Str};
use super::thread::{count_type, release_both};
use super::types::{first, single, Single};
use super::{delete, new, Pointer, Shared};
use crate::util::*;

type StringPointer = *mut Str<u8>;
type ErrorCode = *mut Code;

#[repr(C)]
pub struct View(usize, usize);

unsafe fn bytes<'a>(p: StringPointer) -> &'a [u8] {
    std::slice::from_raw_parts((*p).data(), (*p).len())
}

unsafe fn path<'a>(p: StringPointer) -> &'a Path {
    Path::new(OsStr::from_bytes(bytes(p)))
}

unsafe fn give(r: StringPointer, b: &[u8]) -> StringPointer {
    Str::init(r, b.as_ptr(), b.len());
    r
}

unsafe fn give_path(r: StringPointer, p: &Path) -> StringPointer {
    give(r, p.as_os_str().as_bytes())
}

fn next(bytes: &[u8], end: usize) -> (usize, usize) {
    let word = |a: usize| {
        (
            a,
            bytes[a..]
                .iter()
                .position(|c| *c == b'/')
                .map_or(bytes.len(), |i| a + i),
        )
    };
    if end == bytes.len() {
        return (end, end);
    }
    if bytes[end] != b'/' {
        return word(end);
    }
    let j = bytes[end..]
        .iter()
        .position(|c| *c != b'/')
        .map_or(bytes.len(), |i| end + i);
    if j == bytes.len() || end == 0 {
        (end, j)
    } else {
        word(j)
    }
}

fn before(bytes: &[u8], start: usize) -> (usize, usize) {
    let word = |end: usize| {
        (
            bytes[..end]
                .iter()
                .rposition(|c| *c == b'/')
                .map_or(0, |i| i + 1),
            end,
        )
    };
    if start == 0 || bytes[start - 1] != b'/' {
        return word(start);
    }
    let i = bytes[..start]
        .iter()
        .rposition(|c| *c != b'/')
        .map_or(0, |i| i + 1);
    if i == 0 || start == bytes.len() {
        (i, start)
    } else {
        word(i)
    }
}

fn shown(bytes: &[u8], e: (usize, usize)) -> &[u8] {
    match bytes.get(e.0) {
        Some(b'/') if e.0 == 0 => b"/",
        Some(b'/') => b"",
        _ => &bytes[e.0..e.1],
    }
}

fn parts(bytes: &[u8]) -> Vec<&[u8]> {
    let mut list = vec![];
    let mut e = (0, 0);
    while e.1 < bytes.len() {
        e = next(bytes, e.1);
        list.push(shown(bytes, e));
    }
    list
}

fn file_name(bytes: &[u8]) -> (usize, usize) {
    if bytes.is_empty() {
        return (0, 0);
    }
    let e = before(bytes, bytes.len());
    if bytes[e.0] == b'/' {
        (e.1, e.1)
    } else {
        e
    }
}

fn extension(bytes: &[u8]) -> usize {
    let (a, end) = file_name(bytes);
    let n = &bytes[a..end];
    if n == b".." {
        return end;
    }
    match n.iter().rposition(|c| *c == b'.') {
        None | Some(0) => end,
        Some(i) => a + i,
    }
}

fn normal(bytes: &[u8]) -> Vec<u8> {
    if bytes.is_empty() {
        return vec![];
    }
    let root = bytes[0] == b'/';
    let mut list: Vec<&[u8]> = vec![];
    let mut slash = false;
    for data in parts(bytes).into_iter().skip(root as usize) {
        match data {
            b"" | b"." => slash = true,
            b".." => {
                slash = true;
                match list.last() {
                    Some(l) if *l != b".." => {
                        list.pop();
                    }
                    _ if root => {}
                    _ => {
                        list.push(data);
                        slash = false;
                    }
                }
            }
            _ => {
                list.push(data);
                slash = false;
            }
        }
    }
    let mut out = if root { b"/".to_vec() } else { vec![] };
    out.extend(list.join(&b'/'));
    if out.is_empty() {
        return b".".to_vec();
    }
    if slash && !list.is_empty() && list.last() != Some(&&b".."[..]) {
        out.push(b'/');
    }
    out
}

fn order(a: &[u8], b: &[u8]) -> Ordering {
    let r = |s: &[u8]| s.first() == Some(&b'/');
    r(a).cmp(&r(b)).then_with(|| parts(a).cmp(&parts(b)))
}

unsafe fn to_mac(e: i32) -> i32 {
    extern "C" {
        #[cfg_attr(target_os = "freebsd", link_name = "__error")]
        fn __errno_location() -> *mut i32;
    }
    *__errno_location() = e;
    *crate::mac::system::__error()
}

struct Call<'a> {
    name: &'a str,
    error: ErrorCode,
    paths: [StringPointer; 2],
}

static TI_STORE: Single = single(c"NSt3__14__fs10filesystem7_SharedE", count_type());
static VT_STORE: Shared<[Pointer; 7]> = Shared([
    std::ptr::null(),
    &raw const TI_STORE as Pointer,
    nothing as Pointer,
    block_free as Pointer,
    store_end as Pointer,
    no_deleter as Pointer,
    block_free as Pointer,
]);

unsafe extern "C" fn nothing(_p: usize) {}

unsafe extern "C" fn no_deleter(_p: usize, _t: usize) -> usize {
    0
}

unsafe extern "C" fn block_free(p: usize) {
    delete(p)
}

unsafe extern "C" fn store_end(p: usize) {
    for k in 0..3 {
        text::end((p + 24 + k * 24) as StringPointer);
    }
}

static TI_ERROR: Single = single(
    c"NSt3__14__fs10filesystem16filesystem_errorE",
    super::errors::system_type(),
);

static VT_ERROR: Shared<[Pointer; 5]> = Shared([
    std::ptr::null(),
    &raw const TI_ERROR as Pointer,
    error_end as Pointer,
    error_delete as Pointer,
    error_what as Pointer,
]);

unsafe extern "C" fn error_what(e: usize) -> usize {
    (*((read_at::<usize>(e + 32) + 48) as StringPointer)).data() as usize
}

unsafe extern "C" fn error_delete(e: usize) {
    error_end(e);
    delete(e)
}

impl Call<'_> {
    unsafe fn code<T: Default>(&self, errno: i32) -> T {
        if !self.error.is_null() {
            *self.error = Code {
                val: errno,
                cat: generic_category(),
            };
            return T::default();
        }
        throw_new(48, &raw const TI_ERROR as Pointer, error_end, |e| {
            system_error(
                e,
                Code {
                    val: errno,
                    cat: generic_category(),
                },
                &format!("in {}", self.name),
                first(&VT_ERROR),
            );
            let b = new(96);
            write_at(b, first(&VT_STORE));
            write_at(b + 8, [0usize; 2]);
            for index in 0..2 {
                let to = (b + 24 + index * 24) as StringPointer;
                if self.paths[index].is_null() {
                    *to = Str::EMPTY;
                } else {
                    give(to, bytes(self.paths[index]));
                }
            }
            *((b + 72) as StringPointer) = Str::EMPTY;
            write_at(e + 32, [b + 24, b]);
            create_what(e, self.paths.iter().filter(|p| !p.is_null()).count() as i32);
        })
    }

    unsafe fn fail<T: Default>(&self, e: io::Error) -> T {
        self.code(to_mac(e.raw_os_error().unwrap_or(5)))
    }

    unsafe fn checked<T: Default>(&self, r: io::Result<T>) -> T {
        match r {
            Ok(v) => {
                self.clear();
                v
            }
            Err(e) => self.fail(e),
        }
    }

    unsafe fn clear(&self) {
        if !self.error.is_null() {
            *self.error = Code {
                val: 0,
                cat: generic_category(),
            };
        }
    }

    unsafe fn path(&self, r: StringPointer, v: io::Result<PathBuf>) -> StringPointer {
        let v = self.checked(v);
        give_path(r, &v)
    }
}

unsafe fn call(name: &str, error_code: ErrorCode, string: StringPointer) -> Call<'_> {
    Call {
        name,
        error: error_code,
        paths: [string, std::ptr::null_mut()],
    }
}

unsafe fn call2(
    name: &str,
    error_code: ErrorCode,
    string: StringPointer,
    q: StringPointer,
) -> Call<'_> {
    Call {
        name,
        error: error_code,
        paths: [string, q],
    }
}

fn absent(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(2 | 20))
}

fn made(path: &Path) -> io::Result<bool> {
    match fs::create_dir(path) {
        Ok(()) => Ok(true),
        Err(error) if path.is_dir() => {
            let _ = error;
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Status {
    kind: i8,
    perms: u32,
}

fn kind(file_type: fs::FileType) -> i8 {
    use std::os::unix::fs::FileTypeExt;
    if file_type.is_file() {
        1
    } else if file_type.is_dir() {
        2
    } else if file_type.is_symlink() {
        3
    } else if file_type.is_block_device() {
        4
    } else if file_type.is_char_device() {
        5
    } else if file_type.is_fifo() {
        6
    } else if file_type.is_socket() {
        7
    } else {
        8
    }
}

unsafe fn status_of(call: Call, m: io::Result<fs::Metadata>) -> Status {
    match m {
        Ok(info) => {
            call.clear();
            Status {
                kind: kind(info.file_type()),
                perms: info.mode() & 0o7777,
            }
        }
        Err(error) if absent(&error) => {
            if !call.error.is_null() {
                call.fail::<()>(error);
            }
            Status {
                kind: -1,
                perms: 0xffff,
            }
        }
        Err(e) => call.fail(e),
    }
}

fn wrote(m: &fs::Metadata) -> i128 {
    m.mtime() as i128 * 1_000_000_000 + m.mtime_nsec() as i128
}

fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    a.dev() == b.dev() && a.ino() == b.ino()
}

unsafe fn copy_one(call: &Call, from: &Path, to: &Path, how: u16) -> bool {
    let info = match fs::metadata(from) {
        Ok(m) => m,
        Err(e) => return call.fail(e),
    };
    if !info.is_file() {
        return call.code(45);
    }
    if let Ok(t) = fs::metadata(to) {
        if !t.is_file() {
            return call.code(45);
        }
        if same_file(&info, &t) || how & 7 == 0 {
            return call.code(17);
        }
        if how & 1 != 0 || how & 4 != 0 && wrote(&info) <= wrote(&t) {
            call.clear();
            return false;
        }
    }
    call.checked(fs::copy(from, to).map(|_| true))
}

unsafe fn copy_all(call: &Call, from: &Path, to: &Path, how: u16) -> bool {
    let links = how & (16 | 32 | 128) != 0;
    let info = match if links {
        fs::symlink_metadata(from)
    } else {
        fs::metadata(from)
    } {
        Ok(m) => m,
        Err(e) => return call.fail(e),
    };
    let t = if links {
        fs::symlink_metadata(to)
    } else {
        fs::metadata(to)
    }
    .ok();
    if t.as_ref()
        .is_some_and(|t| same_file(&info, t) || info.is_dir() && t.is_file())
    {
        return call.code(17);
    }
    if info.is_symlink() {
        return if how & 32 != 0 {
            true
        } else if how & 16 == 0 || t.is_some() {
            call.code(17)
        } else {
            call.checked(
                fs::read_link(from)
                    .and_then(|l| std::os::unix::fs::symlink(l, to))
                    .map(|_| true),
            )
        };
    }
    if info.is_dir() {
        if how & 128 != 0 {
            return call.code(21);
        }
        if how & 8 == 0 && how != 0 {
            return true;
        }
        if t.is_none() {
            if let Err(error) =
                fs::create_dir(to).and_then(|_| fs::set_permissions(to, info.permissions()))
            {
                return call.fail(error);
            }
        }
        let list = match fs::read_dir(from) {
            Ok(l) => l,
            Err(e) => return call.fail(e),
        };
        for e in list {
            let Ok(entry) = e else { continue };
            let file_name = entry.file_name();
            if how & 8 == 0 && entry.path().is_dir() {
                continue;
            }
            if !copy_all(
                call,
                &from.join(&file_name),
                &to.join(&file_name),
                how | 512,
            ) {
                return false;
            }
        }
        return true;
    }
    if how & 64 != 0 {
        return true;
    }
    if how & 128 != 0 {
        return call.checked(std::os::unix::fs::symlink(from, to).map(|_| true));
    }
    if how & 256 != 0 {
        return call.checked(fs::hard_link(from, to).map(|_| true));
    }
    let to = if t.is_some_and(|t| t.is_dir()) {
        to.join(from.file_name().unwrap_or_default())
    } else {
        to.to_path_buf()
    };
    let mut quiet = Code { val: 0, cat: 0 };
    let inner = Call {
        name: call.name,
        error: if call.error.is_null() {
            std::ptr::null_mut()
        } else {
            &mut quiet
        },
        paths: call.paths,
    };
    copy_one(&inner, from, &to, how);
    if quiet.val != 0 {
        *call.error = quiet;
    }
    quiet.val == 0
}

fn remove_tree(path: &Path) -> io::Result<u64> {
    let info = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if absent(&e) => return Ok(0),
        Err(e) => return Err(e),
    };
    let mut number = 1;
    if info.is_dir() {
        for e in fs::read_dir(path)? {
            number += remove_tree(&e?.path())?;
        }
        fs::remove_dir(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(number)
}

struct Walk {
    open: Vec<(fs::ReadDir, PathBuf)>,
    how: u8,
}

static TI_WALK: Single = single(c"NSt3__14__fs10filesystem5_WalkE", count_type());
static VT_WALK: Shared<[Pointer; 7]> = Shared([
    std::ptr::null(),
    &raw const TI_WALK as Pointer,
    nothing as Pointer,
    block_free as Pointer,
    walk_end as Pointer,
    no_deleter as Pointer,
    block_free as Pointer,
]);

unsafe extern "C" fn walk_end(b: usize) {
    text::end((b + 32) as StringPointer);
    drop(Box::from_raw(read_at::<*mut Walk>(b + 112)));
}

unsafe fn walk<'a>(b: usize) -> &'a mut Walk {
    &mut *read_at::<*mut Walk>(b + 112)
}

unsafe fn folder(path: &Path, how: u8) -> io::Result<Option<fs::ReadDir>> {
    match fs::read_dir(path) {
        Ok(d) => Ok(Some(d)),
        Err(e) if how & 2 != 0 && e.raw_os_error() == Some(13) => Ok(None),
        Err(e) => Err(e),
    }
}

unsafe fn walk_new(it: *mut usize, call: Call, string: StringPointer, how: u8) {
    write_at(it as usize, [0usize; 2]);
    let dir = path(string);
    match folder(dir, how) {
        Err(e) => call.fail(e),
        Ok(None) => call.clear(),
        Ok(Some(entries)) => {
            let b = new(128);
            write_at(b, first(&VT_WALK));
            write_at(b + 8, [0usize; 2]);
            *((b + 32) as StringPointer) = Str::EMPTY;
            write_at(
                b + 112,
                Box::into_raw(Box::new(Walk {
                    open: vec![(entries, dir.to_path_buf())],
                    how,
                })),
            );
            write_at(it as usize, [b + 32, b]);
            advance(it, &call);
        }
    }
}

unsafe fn advance(it: *mut usize, call: &Call) {
    let b = *it.add(1);
    let w = walk(b);
    loop {
        let Some((entries, dir)) = w.open.last_mut() else {
            write_at(it as usize, [0usize; 2]);
            release_both(b);
            call.clear();
            return;
        };
        match entries.next() {
            None => {
                w.open.pop();
            }
            Some(Err(error)) => {
                write_at(it as usize, [0usize; 2]);
                release_both(b);
                return call.fail(error);
            }
            Some(Ok(entry)) => {
                let string = (b + 32) as StringPointer;
                text::end(string);
                let mut bytes = dir.as_os_str().as_bytes().to_vec();
                if bytes.last() != Some(&b'/') {
                    bytes.push(b'/');
                }
                bytes.extend(entry.file_name().as_bytes());
                give(string, &bytes);
                let file_type = entry.file_type().map_or(0, kind);
                std::ptr::write_bytes((b + 64) as *mut u8, 0, 48);
                write_at(b + 104, file_type);
                write_at(
                    b + 105,
                    if file_type == 0 {
                        0u8
                    } else if file_type == 3 {
                        1
                    } else {
                        2
                    },
                );
                call.clear();
                return;
            }
        }
    }
}

extern "C" {
    fn statvfs(p: *const u8, b: *mut u64) -> i32;
    fn utimensat(d: i32, p: *const u8, t: *const [i64; 2], f: i32) -> i32;
}

unsafe fn zero(string: StringPointer) -> Vec<u8> {
    let mut v = bytes(string).to_vec();
    v.push(0);
    v
}

fn done(result: i32) -> io::Result<()> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

macro_rules! file_symbols {
    ($($n:literal fn $f:ident($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)? $b:block)*) => {
        $(#[allow(clippy::too_many_arguments)] unsafe extern "C" fn $f($($a: $t),*) $(-> $r)? $b)*

        pub fn list(v: &mut HashMap<&'static str, usize>) {
            $(v.insert(
                $n,
                $crate::mac::cpu::called::from_cxx(
                    concat!($(stringify!($a), " ",)*),
                    $f as *const () as usize,
                ),
            );)*
            for (n, a) in [
                ("_ZTINSt3__14__fs10filesystem16filesystem_errorE", &raw const TI_ERROR as usize),
                ("_ZTVNSt3__14__fs10filesystem16filesystem_errorE", &raw const VT_ERROR as usize),
                (
                    "_ZNSt3__14__fs10filesystem16filesystem_errorD2Ev",
                    error_end as *const () as usize
                ),
                (
                    "_ZNSt3__14__fs10filesystem16filesystem_errorD0Ev",
                    error_delete as *const () as usize
                )
            ] {
                v.insert(n, a);
            }
        }
    };
}

file_symbols! {
    "_ZNSt3__14__fs10filesystem16filesystem_errorD1Ev"
    fn error_end(e: usize) {
        let b: usize = read_at(e + 40);
        if b != 0 {
            release_both(b);
        }
        text_end(e);
    }

    "_ZNSt3__14__fs10filesystem16filesystem_error13__create_whatEi"
    fn create_what(e: usize, n: i32) {
        let s: usize = read_at(e + 32);
        let mut text = format!(
            "filesystem error: {}",
            astr(read_at::<usize>(e + 8) as *const u8)
        );
        for k in 0..n as usize {
            text += &format!(
                " [\"{}\"]",
                String::from_utf8_lossy(bytes((s + k * 24) as StringPointer))
            );
        }
        text::end((s + 48) as StringPointer);
        put((s + 48) as StringPointer, &text);
    }

    "_ZNKSt3__14__fs10filesystem4path5beginEv"
    fn begin(result: *mut usize, p: StringPointer) -> *mut usize {
        *(result as StringPointer) = Str::EMPTY;
        *result.add(3) = p as usize;
        *result.add(4) = (*p).data() as usize;
        *result.add(5) = 0;
        write_at(result as usize + 48, 1u8);
        increment(result)
    }

    "_ZNKSt3__14__fs10filesystem4path3endEv"
    fn end(result: *mut usize, p: StringPointer) -> *mut usize {
        *(result as StringPointer) = Str::EMPTY;
        *result.add(3) = p as usize;
        *result.add(4) = (*p).data() as usize + (*p).len();
        *result.add(5) = 0;
        write_at(result as usize + 48, 6u8);
        result
    }

    "_ZNSt3__14__fs10filesystem4path8iterator11__incrementEv"
    fn increment(r: *mut usize) -> *mut usize {
        let s = bytes(*r.add(3) as StringPointer);
        let e = next(s, *r.add(4) - s.as_ptr() as usize + *r.add(5));
        finish(r, s, e)
    }

    "_ZNSt3__14__fs10filesystem4path8iterator11__decrementEv"
    fn decrement(r: *mut usize) -> *mut usize {
        let s = bytes(*r.add(3) as StringPointer);
        let e = before(s, *r.add(4) - s.as_ptr() as usize);
        finish(r, s, e)
    }

    "_ZNKSt3__14__fs10filesystem4path11__root_nameEv"
    fn root_name(_p: StringPointer) -> View {
        View(0, 0)
    }

    "_ZNKSt3__14__fs10filesystem4path16__root_directoryEv"
    fn root_directory(p: StringPointer) -> View {
        if bytes(p).first() == Some(&b'/') {
            View((*p).data() as usize, 1)
        } else {
            View(0, 0)
        }
    }

    "_ZNKSt3__14__fs10filesystem4path17__root_path_rawEv"
    fn root_raw(p: StringPointer) -> View {
        root_directory(p)
    }

    "_ZNKSt3__14__fs10filesystem4path15__relative_pathEv"
    fn relative_path(p: StringPointer) -> View {
        let data = bytes(p);
        let k = data.iter().take_while(|c| **c == b'/').count();
        if k == data.len() {
            View(0, 0)
        } else {
            View(data.as_ptr() as usize + k, data.len() - k)
        }
    }

    "_ZNKSt3__14__fs10filesystem4path13__parent_pathEv"
    fn parent_path(p: StringPointer) -> View {
        let data = bytes(p);
        if data.is_empty() {
            return View(0, 0);
        }
        let e = before(data, data.len());
        if e.0 == 0 {
            return if data[0] == b'/' {
                View(data.as_ptr() as usize, data.len())
            } else {
                View(0, 0)
            };
        }
        View(data.as_ptr() as usize, before(data, e.0).1)
    }

    "_ZNKSt3__14__fs10filesystem4path10__filenameEv"
    fn filename(p: StringPointer) -> View {
        let s = bytes(p);
        let e = file_name(s);
        View(s.as_ptr() as usize + e.0, e.1 - e.0)
    }

    "_ZNKSt3__14__fs10filesystem4path6__stemEv"
    fn stem(p: StringPointer) -> View {
        let s = bytes(p);
        let e = file_name(s);
        View(s.as_ptr() as usize + e.0, extension(s) - e.0)
    }

    "_ZNKSt3__14__fs10filesystem4path11__extensionEv"
    fn path_extension(p: StringPointer) -> View {
        let s = bytes(p);
        let e = extension(s);
        View(s.as_ptr() as usize + e, file_name(s).1 - e)
    }

    "_ZNKSt3__14__fs10filesystem4path9__compareENS_17basic_string_viewIcNS_11char_traitsIcEEEE"
    fn compare(p: StringPointer, d: *const u8, n: usize) -> i32 {
        order(
            bytes(p),
            if n == 0 {
                &[]
            } else {
                std::slice::from_raw_parts(d, n)
            },
        ) as i32
    }

    "_ZNSt3__14__fs10filesystem10hash_valueERKNS1_4pathE"
    fn hash(p: StringPointer) -> u64 {
        parts(bytes(p)).iter().fold(0xcbf2_9ce4_8422_2325, |h, bytes| {
            bytes.iter()
                .chain(b"/")
                .fold(h, |h, c| (h ^ *c as u64).wrapping_mul(0x100_0000_01b3))
        })
    }

    "_ZNKSt3__14__fs10filesystem4path16lexically_normalEv"
    fn lexically_normal(result: StringPointer, p: StringPointer) -> StringPointer {
        give(result, &normal(bytes(p)))
    }

    "_ZNKSt3__14__fs10filesystem4path18lexically_relativeERKS2_"
    fn lexically_relative(result: StringPointer, p: StringPointer, o: StringPointer) -> StringPointer {
        let (data, b) = (bytes(p), bytes(o));
        let abs = |s: &[u8]| s.first() == Some(&b'/');
        if abs(data) != abs(b) {
            return give(result, b"");
        }
        let (a, b) = (parts(data), parts(b));
        let index = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        if index == a.len() && index == b.len() {
            return give(result, b".");
        }
        let number: i64 = b[index..]
            .iter()
            .map(|bytes| match *bytes {
                b".." => -1,
                b"." | b"" => 0,
                _ => 1,
            })
            .sum();
        if number < 0 {
            return give(result, b"");
        }
        if number == 0 && (index == a.len() || a[index].is_empty()) {
            return give(result, b".");
        }
        let mut v: Vec<&[u8]> = vec![b".."; number as usize];
        v.extend(&a[index..]);
        give(result, &v.join(&b'/'))
    }

    "_ZNSt3__14__fs10filesystem4path17replace_extensionERKS2_"
    fn replace_extension(p: StringPointer, x: StringPointer) -> StringPointer {
        let data = bytes(p);
        let mut list = data[..extension(data)].to_vec();
        let x = bytes(x);
        if !x.is_empty() {
            if x[0] != b'.' {
                list.push(b'.');
            }
            list.extend(x);
        }
        text::end(p);
        give(p, &list)
    }

    "_ZNSt3__14__fs10filesystem8__statusERKNS1_4pathEPNS_10error_codeE"
    fn status(result: *mut Status, p: StringPointer, ec: ErrorCode) -> *mut Status {
        *result = status_of(call("status", ec, p), fs::metadata(path(p)));
        result
    }

    "_ZNSt3__14__fs10filesystem16__symlink_statusERKNS1_4pathEPNS_10error_codeE"
    fn symlink_status(result: *mut Status, p: StringPointer, ec: ErrorCode) -> *mut Status {
        *result = status_of(call("symlink_status", ec, p), fs::symlink_metadata(path(p)));
        result
    }

    "_ZNSt3__14__fs10filesystem11__file_sizeERKNS1_4pathEPNS_10error_codeE"
    fn file_size(p: StringPointer, ec: ErrorCode) -> u64 {
        let c = call("file_size", ec, p);
        match fs::metadata(path(p)) {
            Ok(info) if info.is_file() => {
                c.clear();
                info.len()
            }
            r => {
                match r {
                    Ok(m) => c.code::<()>(if m.is_dir() { 21 } else { 45 }),
                    Err(e) => c.fail(e),
                }
                u64::MAX
            }
        }
    }

    "_ZNSt3__14__fs10filesystem17__hard_link_countERKNS1_4pathEPNS_10error_codeE"
    fn hard_link_count(p: StringPointer, ec: ErrorCode) -> u64 {
        let c = call("hard_link_count", ec, p);
        match fs::metadata(path(p)) {
            Ok(info) => {
                c.clear();
                info.nlink()
            }
            Err(error) => {
                c.fail::<()>(error);
                u64::MAX
            }
        }
    }

    "_ZNSt3__14__fs10filesystem17__last_write_timeERKNS1_4pathEPNS_10error_codeE"
    fn last_write_time(p: StringPointer, ec: ErrorCode) -> i128 {
        let c = call("last_write_time", ec, p);
        match fs::metadata(path(p)) {
            Ok(info) => {
                c.clear();
                wrote(&info)
            }
            Err(error) => {
                c.fail::<()>(error);
                i128::MIN
            }
        }
    }

    "_ZNSt3__14__fs10filesystem17__last_write_timeERKNS1_4pathENS_6chrono10time_pointINS1_16_FilesystemClockENS5_8durationInNS_5ratioILl1ELl1000000000EEEEEEEPNS_10error_codeE"
    fn set_last_write_time(p: StringPointer, low: u64, high: i64, ec: ErrorCode) {
        let t = (high as i128) << 64 | low as i128;
        let k = [
            [0, 0x3fff_fffei64],
            [
                t.div_euclid(1_000_000_000) as i64,
                t.rem_euclid(1_000_000_000) as i64,
            ],
        ];
        call("last_write_time", ec, p).checked(done(utimensat(-100, zero(p).as_ptr(), k.as_ptr(), 0)))
    }

    "_ZNSt3__14__fs10filesystem16_FilesystemClock3nowEv"
    fn now() -> i128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as i128)
    }

    "_ZNSt3__14__fs10filesystem12__equivalentERKNS1_4pathES4_PNS_10error_codeE"
    fn equivalent(p: StringPointer, q: StringPointer, ec: ErrorCode) -> bool {
        let call = call2("equivalent", ec, p, q);
        match (fs::metadata(path(p)), fs::metadata(path(q))) {
            (Ok(a), Ok(b)) => {
                call.clear();
                same_file(&a, &b)
            }
            (Err(e), _) | (_, Err(e)) => call.fail(e),
        }
    }

    "_ZNSt3__14__fs10filesystem7__spaceERKNS1_4pathEPNS_10error_codeE"
    fn space(result: *mut [u64; 3], p: StringPointer, ec: ErrorCode) -> *mut [u64; 3] {
        let mut b = [0u64; 32];
        *result = [u64::MAX; 3];
        let c = call("space", ec, p);
        match done(statvfs(zero(p).as_ptr(), b.as_mut_ptr())) {
            Ok(()) => {
                c.clear();
                *result = [b[2] * b[1], b[3] * b[1], b[4] * b[1]];
            }
            Err(e) => c.fail(e),
        }
        result
    }

    "_ZNSt3__14__fs10filesystem13__fs_is_emptyERKNS1_4pathEPNS_10error_codeE"
    fn is_empty(p: StringPointer, ec: ErrorCode) -> bool {
        let p2 = path(p);
        call("is_empty", ec, p).checked(fs::metadata(p2).and_then(|info| {
            if info.is_dir() {
                fs::read_dir(p2).map(|mut d| d.next().is_none())
            } else {
                Ok(info.len() == 0)
            }
        }))
    }

    "_ZNSt3__14__fs10filesystem13__permissionsERKNS1_4pathENS1_5permsENS1_12perm_optionsEPNS_10error_codeE"
    fn permissions(p: StringPointer, mask: u32, how: u8, ec: ErrorCode) {
        let f = path(p);
        call("permissions", ec, p).checked(fs::metadata(f).and_then(|info| {
            let o = info.mode() & 0o7777;
            let m = mask & 0o7777;
            fs::set_permissions(
                f,
                fs::Permissions::from_mode(match how & 7 {
                    2 => o | m,
                    4 => o & !m,
                    _ => m,
                }),
            )
        }))
    }

    "_ZNSt3__14__fs10filesystem10__absoluteERKNS1_4pathEPNS_10error_codeE"
    fn absolute(result: StringPointer, string: StringPointer, ec: ErrorCode) -> StringPointer {
        let c = call("absolute", ec, string);
        if bytes(string).first() == Some(&b'/') {
            c.clear();
            return give(result, bytes(string));
        }
        c.path(
            result,
            std::env::current_dir().map(|d| {
                if bytes(string).is_empty() {
                    d
                } else {
                    d.join(path(string))
                }
            }),
        )
    }

    "_ZNSt3__14__fs10filesystem11__canonicalERKNS1_4pathEPNS_10error_codeE"
    fn canonical(result: StringPointer, p: StringPointer, ec: ErrorCode) -> StringPointer {
        call("canonical", ec, p).path(result, fs::canonicalize(path(p)))
    }

    "_ZNSt3__14__fs10filesystem18__weakly_canonicalERKNS1_4pathEPNS_10error_codeE"
    fn weakly_canonical(result: StringPointer, p: StringPointer, ec: ErrorCode) -> StringPointer {
        let data = bytes(p);
        let c = call("weakly_canonical", ec, p);
        let mut end = data.len();
        loop {
            let part = Path::new(OsStr::from_bytes(&data[..end]));
            if end == 0 || part.exists() {
                let mut bytes = if end == 0 {
                    vec![]
                } else {
                    match fs::canonicalize(part) {
                        Ok(p) => p.into_os_string().into_encoded_bytes(),
                        Err(x) => {
                            c.fail::<()>(x);
                            return give(result, b"");
                        }
                    }
                };
                c.clear();
                if end < data.len() && end > 0 && bytes.last() != Some(&b'/') {
                    bytes.push(b'/');
                }
                let k = data[end..].iter().take_while(|c| **c == b'/' && end > 0).count();
                bytes.extend(&data[end + k..]);
                return give(result, &normal(&bytes));
            }
            let a = before(data, end).0;
            end = if a == end { a - 1 } else { before(data, a).1.min(a) };
            if a == 0 {
                end = 0;
            }
        }
    }

    "_ZNSt3__14__fs10filesystem14__current_pathEPNS_10error_codeE"
    fn current_path(result: StringPointer, ec: ErrorCode) -> StringPointer {
        call("current_path", ec, std::ptr::null_mut()).path(result, std::env::current_dir())
    }

    "_ZNSt3__14__fs10filesystem14__current_pathERKNS1_4pathEPNS_10error_codeE"
    fn set_current_path(p: StringPointer, ec: ErrorCode) {
        call("current_path", ec, p).checked(std::env::set_current_dir(path(p)))
    }

    "_ZNSt3__14__fs10filesystem21__temp_directory_pathEPNS_10error_codeE"
    fn temp_directory(result: StringPointer, ec: ErrorCode) -> StringPointer {
        let path = ["TMPDIR", "TMP", "TEMP", "TEMPDIR"]
            .iter()
            .find_map(std::env::var_os)
            .map_or("/tmp".into(), PathBuf::from);
        let is = fs::metadata(&path).and_then(|info| {
            if info.is_dir() {
                Ok(path)
            } else {
                Err(io::Error::from_raw_os_error(20))
            }
        });
        call("temp_directory_path", ec, std::ptr::null_mut()).path(result, is)
    }

    "_ZNSt3__14__fs10filesystem14__read_symlinkERKNS1_4pathEPNS_10error_codeE"
    fn read_symlink(result: StringPointer, p: StringPointer, ec: ErrorCode) -> StringPointer {
        call("read_symlink", ec, p).path(result, fs::read_link(path(p)))
    }

    "_ZNSt3__14__fs10filesystem18__create_directoryERKNS1_4pathEPNS_10error_codeE"
    fn create_directory(p: StringPointer, ec: ErrorCode) -> bool {
        call("create_directory", ec, p).checked(made(path(p)))
    }

    "_ZNSt3__14__fs10filesystem18__create_directoryERKNS1_4pathES4_PNS_10error_codeE"
    fn create_directory_like(p: StringPointer, like: StringPointer, ec: ErrorCode) -> bool {
        let f = path(p);
        call2("create_directory", ec, p, like).checked(fs::metadata(path(like)).and_then(|info| {
            if !info.is_dir() {
                Err(io::Error::from_raw_os_error(20))
            } else {
                let r = made(f)?;
                if r {
                    fs::set_permissions(f, info.permissions())?;
                }
                Ok(r)
            }
        }))
    }

    "_ZNSt3__14__fs10filesystem20__create_directoriesERKNS1_4pathEPNS_10error_codeE"
    fn create_directories(p: StringPointer, ec: ErrorCode) -> bool {
        let f = path(p);
        let there = f.is_dir();
        call("create_directories", ec, p).checked(if there {
            Ok(false)
        } else {
            fs::create_dir_all(f).map(|_| true)
        })
    }

    "_ZNSt3__14__fs10filesystem16__create_symlinkERKNS1_4pathES4_PNS_10error_codeE"
    fn create_symlink(to: StringPointer, at: StringPointer, ec: ErrorCode) {
        call2("create_symlink", ec, to, at).checked(std::os::unix::fs::symlink(path(to), path(at)))
    }

    "_ZNSt3__14__fs10filesystem26__create_directory_symlinkERKNS1_4pathES4_PNS_10error_codeE"
    fn create_directory_symlink(to: StringPointer, at: StringPointer, ec: ErrorCode) {
        call2("create_directory_symlink", ec, to, at)
            .checked(std::os::unix::fs::symlink(path(to), path(at)))
    }

    "_ZNSt3__14__fs10filesystem18__create_hard_linkERKNS1_4pathES4_PNS_10error_codeE"
    fn create_hard_link(to: StringPointer, at: StringPointer, ec: ErrorCode) {
        call2("create_hard_link", ec, to, at).checked(fs::hard_link(path(to), path(at)))
    }

    "_ZNSt3__14__fs10filesystem14__copy_symlinkERKNS1_4pathES4_PNS_10error_codeE"
    fn copy_symlink(from: StringPointer, to: StringPointer, ec: ErrorCode) {
        call2("copy_symlink", ec, from, to)
            .checked(fs::read_link(path(from)).and_then(|l| std::os::unix::fs::symlink(l, path(to))))
    }

    "_ZNSt3__14__fs10filesystem11__copy_fileERKNS1_4pathES4_NS1_12copy_optionsEPNS_10error_codeE"
    fn copy_file(from: StringPointer, to: StringPointer, how: u16, ec: ErrorCode) -> bool {
        copy_one(&call2("copy_file", ec, from, to), path(from), path(to), how)
    }

    "_ZNSt3__14__fs10filesystem6__copyERKNS1_4pathES4_NS1_12copy_optionsEPNS_10error_codeE"
    fn copy(from: StringPointer, to: StringPointer, how: u16, ec: ErrorCode) {
        let c = call2("copy", ec, from, to);
        c.clear();
        copy_all(&c, path(from), path(to), how);
    }

    "_ZNSt3__14__fs10filesystem8__renameERKNS1_4pathES4_PNS_10error_codeE"
    fn rename(from: StringPointer, to: StringPointer, ec: ErrorCode) {
        call2("rename", ec, from, to).checked(fs::rename(path(from), path(to)))
    }

    "_ZNSt3__14__fs10filesystem13__resize_fileERKNS1_4pathEmPNS_10error_codeE"
    fn resize_file(p: StringPointer, count: u64, ec: ErrorCode) {
        call("resize_file", ec, p).checked(fs::OpenOptions::new()
            .write(true)
            .open(path(p))
            .and_then(|f| f.set_len(count)))
    }

    "_ZNSt3__14__fs10filesystem8__removeERKNS1_4pathEPNS_10error_codeE"
    fn remove(p: StringPointer, ec: ErrorCode) -> bool {
        let f = path(p);
        call("remove", ec, p).checked(
            match fs::symlink_metadata(f).and_then(|info| {
                if info.is_dir() {
                    fs::remove_dir(f)
                } else {
                    fs::remove_file(f)
                }
            }) {
                Ok(()) => Ok(true),
                Err(e) if e.raw_os_error() == Some(2) => Ok(false),
                Err(e) => Err(e),
            },
        )
    }

    "_ZNSt3__14__fs10filesystem12__remove_allERKNS1_4pathEPNS_10error_codeE"
    fn remove_all(p: StringPointer, ec: ErrorCode) -> u64 {
        let c = call("remove_all", ec, p);
        match remove_tree(path(p)) {
            Ok(n) => {
                c.clear();
                n
            }
            Err(error) => {
                c.fail::<()>(error);
                u64::MAX
            }
        }
    }

    "_ZNSt3__14__fs10filesystem15directory_entry12__do_refreshEv"
    fn refresh(e: usize) -> Code {
        let f = path(e as StringPointer);
        std::ptr::write_bytes((e + 32) as *mut u8, 0, 48);
        let code = |x: io::Error| Code {
            val: to_mac(x.raw_os_error().unwrap_or(5)),
            cat: generic_category(),
        };
        let none = Code {
            val: 0,
            cat: generic_category(),
        };
        let fill = |info: &fs::Metadata, how: u8| {
            write_at(e + 32, info.len());
            write_at(e + 40, info.nlink());
            write_at(e + 48, wrote(info));
            write_at(e + 68, info.mode() & 0o7777);
            write_at(e + 72, kind(info.file_type()));
            write_at(e + 73, how);
        };
        match fs::symlink_metadata(f) {
            Err(x) => {
                if absent(&x) {
                    write_at(e + 72, -1i8);
                }
                code(x)
            }
            Ok(info) if !info.is_symlink() => {
                fill(&info, 5);
                none
            }
            Ok(l) => {
                let p = l.mode() & 0o7777;
                match fs::metadata(f) {
                    Ok(info) => {
                        fill(&info, 3);
                        write_at(e + 64, p);
                        none
                    }
                    Err(x) => {
                        write_at(e + 64, p);
                        write_at(e + 72, -1i8);
                        write_at(e + 73, 4u8);
                        if absent(&x) {
                            none
                        } else {
                            code(x)
                        }
                    }
                }
            }
        }
    }

    "_ZNSt3__14__fs10filesystem18directory_iteratorC1ERKNS1_4pathEPNS_10error_codeENS1_17directory_optionsE"
    fn directory_new(it: *mut usize, p: StringPointer, ec: ErrorCode, how: u8) {
        walk_new(
            it,
            call("directory_iterator::directory_iterator(...)", ec, p),
            p,
            how,
        )
    }

    "_ZNSt3__14__fs10filesystem18directory_iteratorC2ERKNS1_4pathEPNS_10error_codeENS1_17directory_optionsE"
    fn directory_new2(it: *mut usize, p: StringPointer, ec: ErrorCode, how: u8) {
        directory_new(it, p, ec, how)
    }

    "_ZNSt3__14__fs10filesystem18directory_iterator11__incrementEPNS_10error_codeE"
    fn directory_next(it: *mut usize, ec: ErrorCode) -> *mut usize {
        advance(
            it,
            &call("directory_iterator::operator++()", ec, std::ptr::null_mut()),
        );
        it
    }

    "_ZNKSt3__14__fs10filesystem18directory_iterator13__dereferenceEv"
    fn directory_entry(it: *const usize) -> usize {
        *it
    }

    "_ZNSt3__14__fs10filesystem28recursive_directory_iteratorC1ERKNS1_4pathENS1_17directory_optionsEPNS_10error_codeE"
    fn tree_new(it: *mut usize, p: StringPointer, how: u8, ec: ErrorCode) {
        write_at(it as usize + 16, true);
        walk_new(it, call("recursive_directory_iterator", ec, p), p, how)
    }

    "_ZNSt3__14__fs10filesystem28recursive_directory_iteratorC2ERKNS1_4pathENS1_17directory_optionsEPNS_10error_codeE"
    fn tree_new2(it: *mut usize, p: StringPointer, how: u8, ec: ErrorCode) {
        tree_new(it, p, how, ec)
    }

    "_ZNKSt3__14__fs10filesystem28recursive_directory_iterator13__dereferenceEv"
    fn tree_entry(it: *const usize) -> usize {
        *it
    }

    "_ZNKSt3__14__fs10filesystem28recursive_directory_iterator5depthEv"
    fn tree_depth(it: *const usize) -> i32 {
        walk(*it.add(1)).open.len() as i32 - 1
    }

    "_ZNKSt3__14__fs10filesystem28recursive_directory_iterator7optionsEv"
    fn tree_options(it: *const usize) -> u32 {
        walk(*it.add(1)).how as u32
    }

    "_ZNSt3__14__fs10filesystem28recursive_directory_iterator5__popEPNS_10error_codeE"
    fn tree_pop(it: *mut usize, ec: ErrorCode) {
        walk(*it.add(1)).open.pop();
        advance(
            it,
            &call(
                "recursive_directory_iterator::pop()",
                ec,
                std::ptr::null_mut(),
            ),
        );
    }

    "_ZNSt3__14__fs10filesystem28recursive_directory_iterator11__incrementEPNS_10error_codeE"
    fn tree_next(it: *mut usize, ec: ErrorCode) -> *mut usize {
        let b = *it.add(1);
        let c = call(
            "recursive_directory_iterator::operator++()",
            ec,
            std::ptr::null_mut(),
        );
        let into = std::mem::replace(&mut *((it as usize + 16) as *mut bool), true);
        let w = walk(b);
        let e = path((b + 32) as StringPointer);
        if into
            && match read_at::<i8>(b + 104) {
                2 => true,
                3 | 0 => (w.how & 1 != 0 || !e.is_symlink()) && e.is_dir(),
                _ => false,
            }
        {
            match folder(e, w.how) {
                Ok(Some(d)) => w.open.push((d, e.to_path_buf())),
                Ok(None) => {}
                Err(x) => {
                    write_at(it as usize, [0usize; 2]);
                    release_both(b);
                    c.fail::<()>(x);
                    return it;
                }
            }
        }
        advance(it, &c);
        it
    }
}

unsafe fn finish(r: *mut usize, bytes: &[u8], e: (usize, usize)) -> *mut usize {
    *r.add(4) = bytes.as_ptr() as usize + e.0;
    *r.add(5) = e.1 - e.0;
    text::end(r as StringPointer);
    give(r as StringPointer, shown(bytes, e));
    write_at(
        r as usize + 48,
        if e.0 == bytes.len() {
            6u8
        } else if bytes[e.0] == b'/' {
            if e.0 == 0 {
                3
            } else {
                5
            }
        } else {
            4
        },
    );
    r
}
