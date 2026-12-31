use std::arch::x86_64::{__cpuid_count, CpuidResult};

use crate::mac::posix::info::{Cpu, Value};

pub fn complete(_cpu: &mut Cpu, _text: &str) {}

pub fn missing(_cpu: &Cpu) -> Option<String> {
    None
}

fn leaf(number: u32) -> CpuidResult {
    __cpuid_count(number, 0)
}

const FEATURES: [(&str, &str); 13] = [
    ("fpu", "FPU"),
    ("mmx", "MMX"),
    ("sse", "SSE"),
    ("sse2", "SSE2"),
    ("pni", "SSE3"),
    ("ssse3", "SSSE3"),
    ("fma", "FMA"),
    ("sse4_1", "SSE4.1"),
    ("sse4_2", "SSE4.2"),
    ("popcnt", "POPCNT"),
    ("aes", "AES"),
    ("f16c", "F16C"),
    ("avx", "AVX1.0"),
];

const NEWER_FEATURES: [(&str, &str); 5] = [
    ("bmi1", "BMI1"),
    ("avx2", "AVX2"),
    ("bmi2", "BMI2"),
    ("adx", "ADX"),
    ("avx512f", "AVX512F"),
];

fn names(cpu: &Cpu, table: &[(&str, &str)]) -> Value {
    let found: Vec<&str> = table
        .iter()
        .filter(|(flag, _)| cpu.has(flag))
        .map(|(_, name)| *name)
        .collect();
    Value::S(found.join(" "))
}

fn optional(name: &str, cpu: &Cpu) -> Option<Value> {
    let flag = match name {
        "floatingpoint" => "fpu",
        "x86_64" => "lm",
        "sse3" => "pni",
        "supplementalsse3" => "ssse3",
        "avx1_0" => "avx",
        "avx2_0" => "avx2",
        "enfstrg" => "erms",
        "sse" | "sse2" | "mmx" | "sse4_1" | "sse4_2" | "aes" | "rdrand" | "f16c" | "fma"
        | "bmi1" | "bmi2" | "rtm" | "hle" | "adx" | "mpx" | "sgx" | "avx512f" | "avx512cd"
        | "avx512dq" | "avx512bw" | "avx512vl" | "avx512ifma" | "avx512vbmi" => name,
        _ => return None,
    };
    Some(Value::I(cpu.has(flag) as u32))
}

pub fn value(name: &str, cpu: &Cpu) -> Option<Value> {
    use Value::*;
    if let Some(name) = name.strip_prefix("hw.optional.") {
        return optional(name, cpu);
    }
    let both = |low: u32, high: u32| Q(low as u64 | (high as u64) << 32);
    Some(match name {
        "hw.cputype" => I(7),
        "hw.cpusubtype" => I(if cpu.has("avx2") { 8 } else { 3 }),
        "machdep.cpu.vendor" => S(cpu.vendor.clone()),
        "machdep.cpu.family" => I(cpu.family),
        "machdep.cpu.model" => I(cpu.model),
        "machdep.cpu.stepping" => I(cpu.stepping),
        "machdep.cpu.signature" => I(leaf(1).eax),
        "machdep.cpu.brand" => I(leaf(1).ebx & 255),
        "machdep.cpu.max_basic" => I(leaf(0).eax),
        "machdep.cpu.cache.linesize" => I(cpu.line as u32),
        "machdep.cpu.cache.size" => I((cpu.l2 / 1024) as u32),
        "machdep.cpu.feature_bits" => both(leaf(1).edx, leaf(1).ecx),
        "machdep.cpu.extfeature_bits" => both(leaf(0x8000_0001).edx, leaf(0x8000_0001).ecx),
        "machdep.cpu.leaf7_feature_bits" => both(leaf(7).ebx, leaf(7).ecx),
        "machdep.cpu.features" => names(cpu, &FEATURES),
        "machdep.cpu.leaf7_features" => names(cpu, &NEWER_FEATURES),
        _ => return None,
    })
}
