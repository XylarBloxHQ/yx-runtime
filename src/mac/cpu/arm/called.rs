use std::arch::naked_asm;
use std::sync::Mutex;

use super::stubs;
use crate::mac::cpu::Code;

static CODE: Mutex<Code> = Mutex::new(Code::new());

pub fn from_cxx(parameters: &str, function: usize) -> usize {
    if parameters.starts_with("result ") {
        through(result_first as *const () as usize, function)
    } else {
        function
    }
}

pub fn returns_this(name: &str, function: usize) -> usize {
    if is_constructor_or_destructor(name) {
        through(keep_this as *const () as usize, function)
    } else {
        function
    }
}

fn is_constructor_or_destructor(name: &str) -> bool {
    name.starts_with("_ZN")
        && (["D1Ev", "D2Ev"].iter().any(|end| name.ends_with(end))
            || ["C1E", "C2E"].iter().any(|middle| name.contains(middle)))
}

fn through(adapter: usize, function: usize) -> usize {
    unsafe { CODE.lock().unwrap().add(stubs::adapter(adapter, function)) }
}

#[unsafe(naked)]
unsafe extern "C" fn result_first() {
    naked_asm!(
        "mov x7, x6",
        "mov x6, x5",
        "mov x5, x4",
        "mov x4, x3",
        "mov x3, x2",
        "mov x2, x1",
        "mov x1, x0",
        "mov x0, x8",
        "br x16"
    )
}

#[unsafe(naked)]
unsafe extern "C" fn keep_this() {
    naked_asm!(
        ".cfi_startproc",
        "stp x29, x30, [sp, #-32]!",
        ".cfi_def_cfa_offset 32",
        ".cfi_offset x29, -32",
        ".cfi_offset x30, -24",
        "str x0, [sp, #16]",
        "blr x16",
        "ldr x0, [sp, #16]",
        "ldp x29, x30, [sp], #32",
        ".cfi_def_cfa_offset 0",
        ".cfi_restore x29",
        ".cfi_restore x30",
        "ret",
        ".cfi_endproc"
    )
}
