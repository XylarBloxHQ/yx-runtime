use std::arch::{asm, naked_asm};
use std::collections::HashMap;

use crate::mac::objc::slow;

macro_rules! send {
    ($name:ident, $first:literal, $nil:literal) => {
        #[allow(non_snake_case)]
        #[unsafe(naked)]
        pub unsafe extern "C" fn $name() {
            naked_asm!(
                $first,
                "ldr x9, [x16]",
                "and x9, x9, x1, lsr #4",
                "add x9, x16, x9, lsl #4",
                "add x9, x9, #16",
                "2:",
                "ldr x10, [x9]",
                "eor x11, x10, x1",
                "cbnz x11, 3f",
                "add x9, x9, x11",
                "ldr x16, [x9, #8]",
                "br x16",
                "3:",
                "cbz x10, 4f",
                "add x9, x9, #16",
                "b 2b",
                "4:",
                "stp x29, x30, [sp, #-224]!",
                "mov x29, sp",
                "stp x0, x1, [sp, #16]",
                "stp x2, x3, [sp, #32]",
                "stp x4, x5, [sp, #48]",
                "stp x6, x7, [sp, #64]",
                "str x8, [sp, #80]",
                "stp q0, q1, [sp, #96]",
                "stp q2, q3, [sp, #128]",
                "stp q4, q5, [sp, #160]",
                "stp q6, q7, [sp, #192]",
                "ldr x2, [x16, #8]",
                "bl {slow}",
                "mov x16, x0",
                "ldp q0, q1, [sp, #96]",
                "ldp q2, q3, [sp, #128]",
                "ldp q4, q5, [sp, #160]",
                "ldp q6, q7, [sp, #192]",
                "ldp x0, x1, [sp, #16]",
                "ldp x2, x3, [sp, #32]",
                "ldp x4, x5, [sp, #48]",
                "ldp x6, x7, [sp, #64]",
                "ldr x8, [sp, #80]",
                "ldp x29, x30, [sp], #224",
                "br x16",
                "5:",
                $nil,
                "ret",
                slow = sym slow
            )
        }
    };
}

send!(
    objc_msgSend,
    "cbz x0, 5f\nldr x16, [x0]\nldr x16, [x16, #16]",
    "mov x1, #0\nmovi v0.2d, #0\nmovi v1.2d, #0\nmovi v2.2d, #0\nmovi v3.2d, #0"
);
send!(
    objc_msgSendSuper2,
    "ldp x0, x16, [x0]\nldr x16, [x16, #8]\nldr x16, [x16, #16]",
    ""
);

pub fn sender(_result_size: usize) -> *const () {
    objc_msgSend as *const ()
}

#[repr(C)]
struct Four([f64; 4]);

pub unsafe fn large_result(object: usize, message: usize, size: usize, floats: bool) -> Vec<u8> {
    let mut data = vec![0u8; size];
    if floats && size <= 32 {
        type Send = unsafe extern "C" fn(usize, usize) -> Four;
        let send: Send = std::mem::transmute(objc_msgSend as *const ());
        let four = send(object, message);
        std::ptr::copy_nonoverlapping(four.0.as_ptr() as *const u8, data.as_mut_ptr(), size);
    } else {
        asm!(
            "blr {send}",
            send = in(reg) objc_msgSend as *const (),
            in("x0") object,
            in("x1") message,
            in("x8") data.as_mut_ptr(),
            clobber_abi("C"),
        );
    }
    data
}

pub fn list(names: &mut HashMap<&'static str, usize>) {
    names.insert("objc_msgSend", objc_msgSend as *const () as usize);
    names.insert(
        "objc_msgSendSuper2",
        objc_msgSendSuper2 as *const () as usize,
    );
}
