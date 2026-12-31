const NOTHING: u32 = 0xd503_201f;

fn code(load_first: u32, load_function: u32, go: u32, first: usize, function: usize) -> [u8; 32] {
    let mut code = [0; 32];
    for (place, word) in [load_first, load_function, go, NOTHING].iter().enumerate() {
        code[place * 4..place * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    code[16..24].copy_from_slice(&first.to_le_bytes());
    code[24..].copy_from_slice(&function.to_le_bytes());
    code
}

pub fn missing(name: usize, function: usize) -> [u8; 32] {
    const LOAD_X0: u32 = 0x5800_0080;
    const LOAD_X16: u32 = 0x5800_00b0;
    const GO_TO_X16: u32 = 0xd61f_0200;
    code(LOAD_X0, LOAD_X16, GO_TO_X16, name, function)
}

pub fn gate(gate: usize, function: usize) -> [u8; 32] {
    const LOAD_X16: u32 = 0x5800_0090;
    const LOAD_X17: u32 = 0x5800_00b1;
    const GO_TO_X17: u32 = 0xd61f_0220;
    code(LOAD_X16, LOAD_X17, GO_TO_X17, gate, function)
}

pub fn adapter(adapter: usize, function: usize) -> [u8; 32] {
    const LOAD_X17: u32 = 0x5800_0091;
    const LOAD_X16: u32 = 0x5800_00b0;
    const GO_TO_X17: u32 = 0xd61f_0220;
    code(LOAD_X17, LOAD_X16, GO_TO_X17, adapter, function)
}

pub fn jump(function: usize) -> [u8; 32] {
    const LOAD_X16: u32 = 0x5800_00b0;
    const GO_TO_X16: u32 = 0xd61f_0200;
    code(NOTHING, LOAD_X16, GO_TO_X16, 0, function)
}
