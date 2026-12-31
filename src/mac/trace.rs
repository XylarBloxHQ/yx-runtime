use crate::order::*;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, OnceLock};

use super::cpu::{self, Code};
use super::objc::{isa, runtime_of, sel_name};
use crate::sys::*;
use crate::util::*;

#[repr(C)]
pub struct Gate {
    to: usize,
    kind: usize,
    name: String,
}

type Key = (usize, usize, usize, usize, bool);

pub static ON: AtomicBool = AtomicBool::new(false);
static SEEN: Mutex<Option<HashMap<Key, (u64, [usize; 4])>>> = Mutex::new(None);

fn file() -> Option<&'static String> {
    static F: OnceLock<Option<String>> = OnceLock::new();
    F.get_or_init(|| std::env::var("YX_TRACE").ok()).as_ref()
}

pub unsafe extern "C" fn note(gate: *const Gate, fp: usize) {
    let r = |k: usize| read_at::<usize>(fp - 8 * k);
    let (object, s) = match (*gate).kind {
        1 => (r(1), r(2)),
        2 => (r(2), r(3)),
        3 => (read_at(r(1)), r(2)),
        _ => (0, 0),
    };
    let main = getpid() as u32 == crate::sys::gettid();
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

    static CODE: Mutex<Code> = Mutex::new(Code::new());
    static GATES: Mutex<Option<HashMap<usize, usize>>> = Mutex::new(None);
    let mut gates = GATES.lock().unwrap();
    let gates = gates.get_or_insert_default();
    if let Some(a) = gates.get(&to) {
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
    let code = cpu::stubs::gate(r, cpu::trace::pass as *const () as usize);
    let address = unsafe { CODE.lock().unwrap().add(code) };
    gates.insert(to, address);
    address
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
