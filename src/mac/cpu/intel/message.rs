use std::arch::naked_asm;

use crate::mac::objc::slow;

macro_rules! send {
    ($n:ident, $o:literal, $s:literal, $first:literal, $nil:literal) => {
        #[allow(non_snake_case)]
        #[unsafe(naked)]
        pub unsafe extern "C" fn $n() {
            naked_asm!(
                $first,
                concat!("mov r11, ", $s),
                "shr r11, 4",
                "and r11, [r10]",
                "shl r11, 4",
                "lea r11, [r10+r11+16]",
                "2:",
                concat!("cmp ", $s, ", [r11]"),
                "jne 3f",
                "jmp [r11+8]",
                "3:",
                "cmp qword ptr [r11], 0",
                "je 4f",
                "add r11, 16",
                "jmp 2b",
                "4:",
                "push rbp",
                "mov rbp, rsp",
                "push rdi",
                "push rsi",
                "push rdx",
                "push rcx",
                "push r8",
                "push r9",
                "push rax",
                "sub rsp, 136",
                "movups [rsp], xmm0",
                "movups [rsp+16], xmm1",
                "movups [rsp+32], xmm2",
                "movups [rsp+48], xmm3",
                "movups [rsp+64], xmm4",
                "movups [rsp+80], xmm5",
                "movups [rsp+96], xmm6",
                "movups [rsp+112], xmm7",
                concat!("mov rax, ", $o),
                concat!("mov rsi, ", $s),
                "mov rdi, rax",
                "mov rdx, [r10+8]",
                "call {f}",
                "mov r11, rax",
                "movups xmm0, [rsp]",
                "movups xmm1, [rsp+16]",
                "movups xmm2, [rsp+32]",
                "movups xmm3, [rsp+48]",
                "movups xmm4, [rsp+64]",
                "movups xmm5, [rsp+80]",
                "movups xmm6, [rsp+96]",
                "movups xmm7, [rsp+112]",
                "add rsp, 136",
                "pop rax",
                "pop r9",
                "pop r8",
                "pop rcx",
                "pop rdx",
                "pop rsi",
                "pop rdi",
                "pop rbp",
                "jmp r11",
                "5:",
                $nil,
                "ret",
                f = sym slow
            )
        }
    };
}
send!(
    objc_msgSend,
    "rdi",
    "rsi",
    "test rdi, rdi\njz 5f\nmov r10, [rdi]\nmov r10, [r10+16]",
    "xor eax, eax\nxor edx, edx\nxorps xmm0, xmm0\nxorps xmm1, xmm1"
);

send!(
    objc_msgSend_stret,
    "rsi",
    "rdx",
    "test rsi, rsi\njz 5f\nmov r10, [rsi]\nmov r10, [r10+16]",
    "mov rax, rdi"
);

send!(
    objc_msgSendSuper2,
    "rdi",
    "rsi",
    "mov r10, [rdi+8]\nmov r10, [r10+8]\nmov r10, [r10+16]\nmov rdi, [rdi]",
    ""
);
send!(
    objc_msgSendSuper2_stret,
    "rsi",
    "rdx",
    "mov r10, [rsi+8]\nmov r10, [r10+8]\nmov r10, [r10+16]\nmov rsi, [rsi]",
    ""
);

pub fn sender(result_size: usize) -> *const () {
    if result_size > 16 {
        objc_msgSend_stret as *const ()
    } else {
        objc_msgSend as *const ()
    }
}

pub unsafe fn large_result(object: usize, message: usize, size: usize, _floats: bool) -> Vec<u8> {
    type Send = unsafe extern "C" fn(*mut u8, usize, usize);
    let send: Send = std::mem::transmute(objc_msgSend_stret as *const ());
    let mut data = vec![0u8; size];
    send(data.as_mut_ptr(), object, message);
    data
}

pub fn list(names: &mut std::collections::HashMap<&'static str, usize>) {
    for (name, function) in [
        ("objc_msgSend", objc_msgSend as *const ()),
        ("objc_msgSend_stret", objc_msgSend_stret as *const ()),
        ("objc_msgSendSuper2", objc_msgSendSuper2 as *const ()),
        (
            "objc_msgSendSuper2_stret",
            objc_msgSendSuper2_stret as *const (),
        ),
    ] {
        names.insert(name, function as usize);
    }
}
