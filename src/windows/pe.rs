use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::sys::*;
use crate::util::*;

pub struct Module {
    pub base: usize,
    pub size: usize,
    pub entry: usize,
    pub path: PathBuf,
    pub name: String,
    pub is_dll: bool,
    pub pdata: (usize, usize),
    pub tls: Option<Tls>,
    exports: HashMap<String, usize>,
    ordinals: HashMap<u32, usize>,
    pub stack: usize,
}

#[derive(Clone, Copy)]
pub struct Tls {
    pub start: usize,
    pub len: usize,
    pub zero: usize,
    pub index: u32,
    pub callbacks: usize,
}

static MODULES: Mutex<Vec<&'static Module>> = Mutex::new(Vec::new());
static TABLE: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();

pub fn modules() -> Vec<&'static Module> {
    MODULES.lock().unwrap().clone()
}

pub fn main_module() -> &'static Module {
    MODULES.lock().unwrap()[0]
}

pub fn module_at(a: usize) -> Option<&'static Module> {
    MODULES
        .lock()
        .unwrap()
        .iter()
        .find(|m| a >= m.base && a < m.base + m.size)
        .copied()
}

pub const BUILTIN: [&str; 21] = [
    "kernel32",
    "kernelbase",
    "ntdll",
    "user32",
    "gdi32",
    "ucrtbase",
    "msvcrt",
    "bcryptprimitives",
    "advapi32",
    "ws2_32",
    "shell32",
    "ole32",
    "winmm",
    "userenv",
    "opengl32",
    "shcore",
    "version",
    "avrt",
    "d3d11",
    "dxgi",
    "rpcrt4",
];

pub fn stem(n: &str) -> String {
    let n = n.rsplit(['\\', '/']).next().unwrap().to_lowercase();
    n.strip_suffix(".dll").unwrap_or(&n).to_string()
}

pub fn builtin(name: &str) -> Option<usize> {
    let text = stem(name);
    if text.starts_with("api-ms-win-crt") {
        return Some(0x7ff0_0000_0000 + 5 * 0x10000);
    }
    if text.starts_with("api-ms-win-") || text.starts_with("ext-ms-") {
        return Some(0x7ff0_0000_0000);
    }
    BUILTIN
        .iter()
        .position(|b| *b == text)
        .map(|i| 0x7ff0_0000_0000 + i * 0x10000)
}

fn table() -> &'static HashMap<&'static str, usize> {
    TABLE.get_or_init(|| {
        let mut map = HashMap::new();
        crate::windows::kernel::table(&mut map);
        crate::windows::files::table(&mut map);
        crate::windows::crt::table(&mut map);
        crate::windows::seh::table(&mut map);
        crate::windows::gui::table(&mut map);
        crate::windows::wgl::table(&mut map);
        crate::windows::audio::table(&mut map);
        crate::windows::d3d::table(&mut map);
        map
    })
}

pub fn api(name: &str) -> Option<usize> {
    table().get(name).copied()
}

unsafe extern "win64" fn missing(name: *const u8) -> ! {
    crate::windows::crt::flush_all();
    eprintln!(
        "yx: the program called {}, which is not written yet",
        astr(name)
    );
    _exit(127)
}

pub fn stub(name: String) -> usize {
    static PAGE: Mutex<(usize, usize)> = Mutex::new((0, 0));
    let mut page = PAGE.lock().unwrap();
    unsafe {
        if page.1 < 40 {
            page.0 = mmap(
                std::ptr::null_mut(),
                0x10000,
                PROT_RWX,
                MAP_PRIVATE_ANON,
                -1,
                0,
            ) as usize;
            page.1 = 0x10000;
        }
        let n = std::ffi::CString::new(name).unwrap().into_raw() as usize;
        let address = page.0;
        let mut bytes = vec![0x48, 0xb9];
        bytes.extend(n.to_le_bytes());
        bytes.extend([0x48, 0xb8]);
        bytes.extend((missing as *const () as usize).to_le_bytes());
        bytes.extend([0x48, 0x83, 0xe4, 0xf0, 0x48, 0x83, 0xec, 0x20, 0xff, 0xd0]);
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, bytes.len());
        page.0 += 40;
        page.1 -= 40;
        address
    }
}

type Fallible<T> = Result<T, String>;

fn u16at(bytes: &[u8], o: usize) -> Fallible<usize> {
    Ok(u16::from_le_bytes(
        bytes
            .get(o..o + 2)
            .ok_or("file is cut off")?
            .try_into()
            .unwrap(),
    ) as usize)
}

fn u32at(bytes: &[u8], o: usize) -> Fallible<usize> {
    Ok(u32::from_le_bytes(
        bytes
            .get(o..o + 4)
            .ok_or("file is cut off")?
            .try_into()
            .unwrap(),
    ) as usize)
}

fn u64at(bytes: &[u8], o: usize) -> Fallible<usize> {
    Ok(u64::from_le_bytes(
        bytes
            .get(o..o + 8)
            .ok_or("file is cut off")?
            .try_into()
            .unwrap(),
    ) as usize)
}

struct Head {
    pe_offset: usize,
    sections: usize,
    nsec: usize,
    base: usize,
    size: usize,
    entry: usize,
    hsize: usize,
    dirs: Vec<(usize, usize)>,
    dll: bool,
    stack: usize,
}

fn head(bytes: &[u8]) -> Fallible<Head> {
    if bytes.get(..2) != Some(b"MZ") {
        return Err("not a Windows program".into());
    }
    let pe = u32at(bytes, 0x3c)?;
    if bytes.get(pe..pe + 4) != Some(b"PE\0\0") {
        return Err("not a Windows program".into());
    }
    let o = pe + 24;
    match (u16at(bytes, pe + 4)?, u16at(bytes, o)?) {
        (0x8664, 0x20b) => {}
        (0x14c, _) => return Err("32-bit Windows programs are not supported, only 64-bit".into()),
        _ => return Err("not an x86-64 program".into()),
    }
    let nd = u32at(bytes, o + 108)?.min(16);
    let mut dirs = vec![(0, 0); 16];
    for (i, d) in dirs.iter_mut().enumerate().take(nd) {
        *d = (
            u32at(bytes, o + 112 + i * 8)?,
            u32at(bytes, o + 116 + i * 8)?,
        );
    }
    Ok(Head {
        pe_offset: pe,
        sections: o + u16at(bytes, pe + 20)?,
        nsec: u16at(bytes, pe + 6)?,
        base: u64at(bytes, o + 24)?,
        size: u32at(bytes, o + 56)?,
        entry: u32at(bytes, o + 16)?,
        hsize: u32at(bytes, o + 60)?,
        dirs,
        dll: u16at(bytes, pe + 22)? & 0x2000 != 0,
        stack: u64at(bytes, o + 72)?,
    })
}

pub fn load(path: &Path) -> Fallible<&'static Module> {
    let file = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let h = head(&file)?;
    let size = (h.size + 0xfff) & !0xfff;
    unsafe {
        let mut base = mmap(
            h.base as *mut c_void,
            size,
            PROT_RW,
            MAP_PRIVATE_ANON | MAP_FIXED_NOREPLACE,
            -1,
            0,
        ) as usize;
        if base != h.base {
            base = crate::windows::kernel::map_aligned(size, PROT_RW, 0).ok_or("out of memory")?;
        }
        let img = std::slice::from_raw_parts_mut(base as *mut u8, size);
        let hs = h.hsize.min(file.len()).min(size);
        img[..hs].copy_from_slice(&file[..hs]);
        let mut prot = vec![];
        for i in 0..h.nsec {
            let s = h.sections + i * 40;
            let (vs, va, rs, ro, fl) = (
                u32at(&file, s + 8)?,
                u32at(&file, s + 12)?,
                u32at(&file, s + 16)?,
                u32at(&file, s + 20)?,
                u32at(&file, s + 36)?,
            );
            let n = rs.min(if vs == 0 { rs } else { vs });
            if n > 0 {
                img.get_mut(va..va + n)
                    .ok_or("bad section")?
                    .copy_from_slice(file.get(ro..ro + n).ok_or("file is cut off")?);
            }
            prot.push((
                va,
                vs.max(rs),
                (fl >> 30 & 1) as i32 | ((fl >> 31 & 1) as i32) << 1 | ((fl >> 29 & 1) as i32) << 2,
            ));
        }

        let delta = base.wrapping_sub(h.base);
        if delta != 0 {
            let (mut p, end) = (h.dirs[5].0, h.dirs[5].0 + h.dirs[5].1);
            if h.dirs[5].1 == 0 {
                return Err("the program cannot be moved in memory and its place is taken".into());
            }
            while p + 8 <= end {
                let (page, n) = (u32at(img, p)?, u32at(img, p + 4)?);
                if n < 8 {
                    break;
                }
                for e in (p + 8..p + n).step_by(2) {
                    let v = u16at(img, e)?;
                    if v >> 12 == 10 {
                        let a = page + (v & 0xfff);
                        let x = u64at(img, a)?.wrapping_add(delta);
                        img[a..a + 8].copy_from_slice(&x.to_le_bytes());
                    }
                }
                p += n;
            }
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let (mut exports, mut ordinals, mut forwards) = (HashMap::new(), HashMap::new(), vec![]);
        if h.dirs[0].1 != 0 {
            let e = h.dirs[0].0;
            let (ob, nf, nn, f, n, o) = (
                u32at(img, e + 16)?,
                u32at(img, e + 20)?,
                u32at(img, e + 24)?,
                u32at(img, e + 28)?,
                u32at(img, e + 32)?,
                u32at(img, e + 36)?,
            );
            let inside = |a: usize| a >= h.dirs[0].0 && a < h.dirs[0].0 + h.dirs[0].1;
            for i in 0..nf {
                let a = u32at(img, f + i * 4)?;
                if a != 0 && !inside(a) {
                    ordinals.insert((ob + i) as u32, base + a);
                }
            }
            for i in 0..nn {
                let nm = astr((base + u32at(img, n + i * 4)?) as *const u8);
                let a = u32at(img, f + u16at(img, o + i * 2)? * 4)?;
                if inside(a) {
                    forwards.push((nm, astr((base + a) as *const u8)));
                } else {
                    exports.insert(nm, base + a);
                }
            }
        }
        for (n, to) in forwards {
            if let Some((d, f)) = to.rsplit_once('.') {
                exports.insert(n, resolve(d, f, 0, path));
            }
        }

        static NEXT_TLS: Mutex<u32> = Mutex::new(0);
        let tls = if h.dirs[9].1 != 0 {
            let t = base + h.dirs[9].0;
            let mut n = NEXT_TLS.lock().unwrap();
            let index = *n;
            *n += 1;
            let (s, e, ix, cb): (usize, usize, usize, usize) =
                (read_at(t), read_at(t + 8), read_at(t + 16), read_at(t + 24));
            write_at(ix, index);
            Some(Tls {
                start: s,
                len: e - s,
                zero: read_at::<u32>(t + 32) as usize,
                index,
                callbacks: cb,
            })
        } else {
            None
        };
        let module: &'static Module = Box::leak(Box::new(Module {
            base,
            size,
            entry: if h.entry == 0 { 0 } else { base + h.entry },
            path: path.canonicalize().unwrap_or(path.into()),
            name,
            is_dll: h.dll,
            pdata: (base + h.dirs[3].0, h.dirs[3].1 / 12),
            tls,
            exports,
            ordinals,
            stack: h.stack,
        }));
        let _ = h.pe_offset;
        MODULES.lock().unwrap().push(module);
        imports(img, base, h.dirs[1].0, h.dirs[1].1, 20, path)?;
        for (va, n, p) in prot {
            mprotect((base + va) as *mut c_void, (n + 0xfff) & !0xfff, p.max(1));
        }
        mprotect(base as *mut c_void, 0x1000, 1);
        Ok(module)
    }
}

unsafe fn imports(
    img: &mut [u8],
    base: usize,
    dir: usize,
    len: usize,
    step: usize,
    path: &Path,
) -> Fallible<()> {
    if len == 0 {
        return Ok(());
    }
    let mut d = dir;
    loop {
        let (names, dll, slots) = (u32at(img, d)?, u32at(img, d + 12)?, u32at(img, d + 16)?);
        if dll == 0 {
            return Ok(());
        }
        let dll = astr((base + dll) as *const u8);
        let names = if names == 0 { slots } else { names };
        let mut i = 0;
        loop {
            let v = u64at(img, names + i * 8)?;
            if v == 0 {
                break;
            }
            let a = if v >> 63 != 0 {
                resolve(&dll, "", v as u32 & 0xffff, path)
            } else {
                resolve(&dll, &astr((base + v + 2) as *const u8), 0, path)
            };
            img[slots + i * 8..slots + i * 8 + 8].copy_from_slice(&a.to_le_bytes());
            i += 1;
        }
        d += step;
    }
}

fn resolve(dll: &str, name: &str, ord: u32, from: &Path) -> usize {
    if builtin(dll).is_none() {
        if let Ok(module) = load_dll(dll, from.parent().unwrap_or(Path::new("."))) {
            if let Some(a) = find(module, name, ord) {
                return a;
            }
        }
    }
    api(name).unwrap_or_else(|| {
        stub(if name.is_empty() {
            format!("{dll} #{ord}")
        } else {
            format!("{name} ({dll})")
        })
    })
}

pub fn find(module: &Module, name: &str, ord: u32) -> Option<usize> {
    if name.is_empty() {
        module.ordinals.get(&ord).copied()
    } else {
        module.exports.get(name).copied()
    }
}

pub fn loaded(name: &str) -> Option<&'static Module> {
    let text = stem(name);
    modules()
        .into_iter()
        .find(|m| stem(&m.name) == text || m.name.eq_ignore_ascii_case(&text))
}

pub fn load_dll(name: &str, dir: &Path) -> Fallible<&'static Module> {
    if let Some(m) = loaded(name) {
        return Ok(m);
    }
    let path = if name.contains(['\\', '/']) {
        crate::windows::files::host(name)
    } else {
        crate::windows::files::nocase(&dir.join(if name.contains('.') {
            name.to_string()
        } else {
            format!("{name}.dll")
        }))
    };
    load(&path)
}

pub fn check(path: &Path) -> Fallible<Vec<(String, String, bool)>> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let h = head(&bytes)?;
    let mut out = vec![];
    let off = |rva: usize| -> Fallible<usize> {
        for i in 0..h.nsec {
            let s = h.sections + i * 40;
            let (va, rs, ro) = (
                u32at(&bytes, s + 12)?,
                u32at(&bytes, s + 16)?,
                u32at(&bytes, s + 20)?,
            );
            if rva >= va && rva < va + rs {
                return Ok(rva - va + ro);
            }
        }
        Err("bad address".into())
    };
    let text = |rva: usize| -> Fallible<String> {
        let o = off(rva)?;
        let e = bytes[o..].iter().position(|c| *c == 0).ok_or("cut off")?;
        Ok(String::from_utf8_lossy(&bytes[o..o + e]).into())
    };
    for (dir, step, ni, di) in [(1, 20, 0, 12), (13, 32, 16, 4)] {
        if h.dirs[dir].1 == 0 {
            continue;
        }
        let mut d = off(h.dirs[dir].0)?;
        loop {
            let dn = u32at(&bytes, d + di)?;
            if dn == 0 {
                break;
            }
            let dll = text(dn)?;
            let mut p = off(u32at(&bytes, d + ni)?)?;
            loop {
                let v = u64at(&bytes, p)?;
                if v == 0 {
                    break;
                }
                let name = if v >> 63 != 0 {
                    format!("#{}", v & 0xffff)
                } else {
                    text(v + 2)?
                };
                out.push((dll.clone(), name.clone(), api(&name).is_some()));
                p += 8;
            }
            d += step;
        }
    }
    Ok(out)
}
