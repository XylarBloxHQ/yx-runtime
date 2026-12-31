use std::cell::Cell;
use std::ffi::c_int;

use crate::mac::objc::Id;
use crate::util::*;

pub struct VarArgs(Cell<usize>);

impl VarArgs {
    pub fn from_list(list: usize) -> VarArgs {
        VarArgs(Cell::new(list))
    }

    unsafe fn next<T: Copy>(&self) -> T {
        let at = self.0.get();
        self.0.set(at + 8);
        read_at(at)
    }

    pub unsafe fn int(&self) -> usize {
        self.next()
    }

    pub unsafe fn float(&self) -> f64 {
        self.next()
    }

    pub unsafe fn long(&self) -> f64 {
        self.next()
    }

    pub unsafe fn objects(&self, first: Id) -> Vec<Id> {
        let mut list = vec![];
        let mut object = first;
        while object != 0 {
            list.push(object);
            object = self.int();
        }
        list
    }
}

macro_rules! variadic_function {
    (
        $visible:vis fn $name:ident, $with_list:ident (
            $($argument:ident: $type:ty),* ; $list:ident
        ) $(-> $result:ty)? $body:block
    ) => {
        #[allow(unused_variables)]
        unsafe extern "C" fn $with_list($($argument: $type),*, $list: usize) $(-> $result)? {
            let $list = $crate::mac::cpu::arguments::VarArgs::from_list($list);
            $body
        }

        #[unsafe(naked)]
        $visible unsafe extern "C" fn $name() {
            std::arch::naked_asm!(
                "mov x{count}, sp",
                "b {with_list}",
                count = const [$(stringify!($argument)),*].len(),
                with_list = sym $with_list
            )
        }
    };
}
pub(crate) use variadic_function;

#[repr(C)]
struct LinuxList {
    stack: usize,
    general_top: usize,
    vector_top: usize,
    general_offset: c_int,
    vector_offset: c_int,
}

fn linux_list(stack: usize) -> LinuxList {
    LinuxList {
        stack,
        general_top: 0,
        vector_top: 0,
        general_offset: 0,
        vector_offset: 0,
    }
}

unsafe fn without_long_double(format: *const u8, replacement: Option<u8>) -> Option<Vec<u8>> {
    let format = bytes_of(format);
    if !format.contains(&b'L') {
        return None;
    }
    let mut out = Vec::with_capacity(format.len() + 1);
    let mut inside = false;
    for (place, letter) in format.iter().enumerate() {
        if *letter == b'%' {
            inside = !inside;
        } else if inside && *letter == b'L' && is_float(format.get(place + 1)) {
            out.extend(replacement);
            continue;
        } else if inside && letter.is_ascii_alphabetic() && !b"hljztqL".contains(letter) {
            inside = false;
        }
        out.push(*letter);
    }
    out.push(0);
    Some(out)
}

fn is_float(letter: Option<&u8>) -> bool {
    letter.is_some_and(|letter| b"aAeEfFgG".contains(letter))
}

unsafe fn bytes_of(text: *const u8) -> &'static [u8] {
    std::ffi::CStr::from_ptr(text.cast()).to_bytes()
}

pub unsafe fn printing(
    format: *const u8,
    list: usize,
    print: impl FnOnce(*const u8, usize) -> c_int,
) -> c_int {
    let changed = without_long_double(format, None);
    let mut list = linux_list(list);
    print(
        changed.as_ref().map_or(format, |text| text.as_ptr()),
        &raw mut list as usize,
    )
}

pub unsafe fn reading(
    format: *const u8,
    list: usize,
    read: impl FnOnce(*const u8, usize) -> c_int,
) -> c_int {
    let changed = without_long_double(format, Some(b'l'));
    let mut list = linux_list(list);
    read(
        changed.as_ref().map_or(format, |text| text.as_ptr()),
        &raw mut list as usize,
    )
}
