use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::*;
use std::sync::{Mutex, OnceLock};

use super::objc::{isa, runtime_of, sel_name};
use crate::sys::*;
use crate::util::*;

#[repr(C)]
struct Gate {
    to: usize,
    kind: usize,
    name: String,
}

type Key = (usize, usize, usize, usize, bool);

static ON: AtomicBool = AtomicBool::new(false);
static SEEN: Mutex<Option<HashMap<Key, (u64, [usize; 4])>>> = Mutex::new(None);

fn file() -> Option<&'static String> {
    static F: OnceLock<Option<String>> = OnceLock::new();
    F.get_or_init(|| std::env::var("YX_TRACE").ok()).as_ref()
}

unsafe extern "C" fn note(gate: *const Gate, fp: usize) {
    let r = |k: usize| read_at::<usize>(fp - 8 * k);
    let (object, s) = match (*gate).kind {
        1 => (r(1), r(2)),
        2 => (r(2), r(3)),
        3 => (read_at(r(1)), r(2)),
        _ => (0, 0),
    };
    let main = getpid() == ext_gettid();
    SEEN.lock()
        .unwrap()
        .get_or_insert_default()
        .entry((
            gate as usize,
            if object != 0 && object & 1 == 0 {
                isa(object)
            } else {
                0
            },
            s,
            read_at(fp + 8),
            main,
        ))
        .or_insert((0, [r(1), r(2), r(3), r(4)]))
        .0 += 1;
}

extern "C" {
    #[link_name = "gettid"]
    fn ext_gettid() -> i32;
}

#[unsafe(naked)]
unsafe extern "C" fn pass() {
    std::arch::naked_asm!(
        "cmp byte ptr [rip + {on}], 0",
        "jne 2f",
        "jmp [r11]",
        "2:",
        "push rbp",
        "mov rbp, rsp",
        "push rdi",
        "push rsi",
        "push rdx",
        "push rcx",
        "push r8",
        "push r9",
        "push rax",
        "push r11",
        "sub rsp, 128",
        "movups [rsp], xmm0",
        "movups [rsp+16], xmm1",
        "movups [rsp+32], xmm2",
        "movups [rsp+48], xmm3",
        "movups [rsp+64], xmm4",
        "movups [rsp+80], xmm5",
        "movups [rsp+96], xmm6",
        "movups [rsp+112], xmm7",
        "mov rdi, r11",
        "mov rsi, rbp",
        "call {note}",
        "movups xmm0, [rsp]",
        "movups xmm1, [rsp+16]",
        "movups xmm2, [rsp+32]",
        "movups xmm3, [rsp+48]",
        "movups xmm4, [rsp+64]",
        "movups xmm5, [rsp+80]",
        "movups xmm6, [rsp+96]",
        "movups xmm7, [rsp+112]",
        "add rsp, 128",
        "pop r11",
        "pop rax",
        "pop r9",
        "pop r8",
        "pop rcx",
        "pop rdx",
        "pop rsi",
        "pop rdi",
        "pop rbp",
        "jmp [r11]",
        on = sym ON,
        note = sym note
    )
}

fn code(a: usize) -> bool {
    static X: Mutex<Vec<(usize, usize)>> = Mutex::new(vec![]);
    let mut x = X.lock().unwrap();
    let has = |x: &[(usize, usize)]| x.iter().any(|r| a >= r.0 && a < r.1);
    if has(&x) {
        return true;
    }
    *x = std::fs::read_to_string("/proc/self/maps")
        .unwrap_or_default()
        .lines()
        .filter(|l| l.split(' ').nth(1).is_some_and(|p| p.contains('x')))
        .filter_map(|line| {
            let (a, b) = line.split(' ').next()?.split_once('-')?;
            Some((
                usize::from_str_radix(a, 16).ok()?,
                usize::from_str_radix(b, 16).ok()?,
            ))
        })
        .collect();
    has(&x)
}

pub fn gate(name: &str, to: usize) -> usize {
    if file().is_none()
        || to == 0
        || name.contains("chkstk")
        || name.contains("stub_binder")
        || !code(to)
    {
        return to;
    }

    static G: Mutex<(usize, usize, Option<HashMap<usize, usize>>)> = Mutex::new((0, 0, None));
    let mut g = G.lock().unwrap();
    if let Some(a) = g.2.get_or_insert_default().get(&to) {
        return *a;
    }
    let kind = match name {
        "_objc_msgSend" => 1,
        "_objc_msgSend_stret" => 2,
        "_objc_msgSendSuper2" => 3,
        _ => 0,
    };
    let r = Box::leak(Box::new(Gate {
        to,
        kind,
        name: name.into(),
    })) as *const Gate as usize;
    unsafe {
        if g.1 < 32 {
            g.0 = mmap(
                std::ptr::null_mut(),
                0x10000,
                PROT_RWX,
                MAP_PRIVATE_ANON,
                -1,
                0,
            ) as usize;
            g.1 = 0x10000;
        }
        let address = g.0;
        let mut bytes = vec![0x49, 0xbb];
        bytes.extend(r.to_le_bytes());
        bytes.extend([0x49, 0xba]);
        bytes.extend((pass as *const () as usize).to_le_bytes());
        bytes.extend([0x41, 0xff, 0xe2]);
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, bytes.len());
        g.0 += 32;
        g.1 -= 32;
        g.2.as_mut().unwrap().insert(to, address);
        address
    }
}

pub fn command(what: &str, name: &str) {
    if what == "on" {
        *SEEN.lock().unwrap() = None;
        ON.store(true, Release);
        return;
    }
    ON.store(false, Release);
    let seen = SEEN.lock().unwrap().take().unwrap_or_default();
    let mut list: Vec<String> = seen
        .iter()
        .map(|(k, (number, a))| unsafe {
            let gate = &*(k.0 as *const Gate);
            let what = if gate.kind == 0 {
                gate.name.trim_start_matches('_').to_string()
            } else {
                format!(
                    "{}[{} {}]",
                    if k.1 != 0 && runtime_of(k.1).name.is_empty() {
                        "?"
                    } else {
                        ""
                    },
                    if k.1 == 0 {
                        "nil"
                    } else {
                        runtime_of(k.1).name
                    },
                    sel_name(k.2)
                )
            };
            let at = super::image_at(k.3).map_or_else(
                || format!("{:#x}", k.3),
                |(i, m)| format!("{i}:{:x}", k.3 - m.base),
            );
            format!(
                "{what}\t{at}\t{}\t{number}\t{:x} {:x} {:x} {:x}\n",
                if k.4 { "main" } else { "other" },
                a[0],
                a[1],
                a[2],
                a[3]
            )
        })
        .collect();
    list.sort();
    let Some(f) = file() else { return };
    if let Err(e) = std::fs::write(format!("{f}.{name}"), list.concat()) {
        eprintln!("yx: trace: {e}");
    }
}
