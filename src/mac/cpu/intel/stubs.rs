pub fn missing(name: usize, function: usize) -> [u8; 32] {
    let mut code = [0; 32];
    code[..2].copy_from_slice(&[0x48, 0xbf]);
    code[2..10].copy_from_slice(&name.to_le_bytes());
    code[10..12].copy_from_slice(&[0x48, 0xb8]);
    code[12..20].copy_from_slice(&function.to_le_bytes());
    code[20..26].copy_from_slice(&[0x48, 0x83, 0xe4, 0xf0, 0xff, 0xd0]);
    code
}

pub fn gate(gate: usize, function: usize) -> [u8; 32] {
    let mut code = [0; 32];
    code[..2].copy_from_slice(&[0x49, 0xbb]);
    code[2..10].copy_from_slice(&gate.to_le_bytes());
    code[10..12].copy_from_slice(&[0x49, 0xba]);
    code[12..20].copy_from_slice(&function.to_le_bytes());
    code[20..23].copy_from_slice(&[0x41, 0xff, 0xe2]);
    code
}

pub fn jump(function: usize) -> [u8; 32] {
    const LOAD_RAX: [u8; 2] = [0x48, 0xb8];
    const GO_TO_RAX: [u8; 2] = [0xff, 0xe0];
    let mut code = [0; 32];
    code[..2].copy_from_slice(&LOAD_RAX);
    code[2..10].copy_from_slice(&function.to_le_bytes());
    code[10..12].copy_from_slice(&GO_TO_RAX);
    code
}
