use std::collections::HashSet;
use std::fs::{read_dir, read_to_string};

use crate::mac::posix::info::{Cpu, Value};

const MAKERS: [(u32, &str); 11] = [
    (0x41, "ARM"),
    (0x42, "Broadcom"),
    (0x43, "Cavium"),
    (0x46, "Fujitsu"),
    (0x48, "HiSilicon"),
    (0x4e, "NVIDIA"),
    (0x51, "Qualcomm"),
    (0x53, "Samsung"),
    (0x61, "Apple"),
    (0x6d, "Microsoft"),
    (0xc0, "Ampere"),
];

const PARTS: [(u32, u32, &str); 38] = [
    (0x41, 0xd03, "Cortex-A53"),
    (0x41, 0xd04, "Cortex-A35"),
    (0x41, 0xd05, "Cortex-A55"),
    (0x41, 0xd07, "Cortex-A57"),
    (0x41, 0xd08, "Cortex-A72"),
    (0x41, 0xd09, "Cortex-A73"),
    (0x41, 0xd0a, "Cortex-A75"),
    (0x41, 0xd0b, "Cortex-A76"),
    (0x41, 0xd0c, "Neoverse-N1"),
    (0x41, 0xd0d, "Cortex-A77"),
    (0x41, 0xd40, "Neoverse-V1"),
    (0x41, 0xd41, "Cortex-A78"),
    (0x41, 0xd44, "Cortex-X1"),
    (0x41, 0xd46, "Cortex-A510"),
    (0x41, 0xd47, "Cortex-A710"),
    (0x41, 0xd48, "Cortex-X2"),
    (0x41, 0xd49, "Neoverse-N2"),
    (0x41, 0xd4b, "Cortex-A78C"),
    (0x41, 0xd4c, "Cortex-X1C"),
    (0x41, 0xd4d, "Cortex-A715"),
    (0x41, 0xd4e, "Cortex-X3"),
    (0x41, 0xd4f, "Neoverse-V2"),
    (0x41, 0xd80, "Cortex-A520"),
    (0x41, 0xd81, "Cortex-A720"),
    (0x41, 0xd82, "Cortex-X4"),
    (0x51, 0x001, "Oryon"),
    (0x51, 0x802, "Kryo 3XX Gold"),
    (0x51, 0x804, "Kryo 4XX Gold"),
    (0x61, 0x022, "M1 Icestorm"),
    (0x61, 0x023, "M1 Firestorm"),
    (0x61, 0x024, "M1 Pro Icestorm"),
    (0x61, 0x025, "M1 Pro Firestorm"),
    (0x61, 0x028, "M1 Max Icestorm"),
    (0x61, 0x029, "M1 Max Firestorm"),
    (0x61, 0x032, "M2 Blizzard"),
    (0x61, 0x033, "M2 Avalanche"),
    (0x61, 0x042, "M3 Sawtooth"),
    (0x61, 0x043, "M3 Everest"),
];

fn numbers(text: &str, key: &str) -> Vec<u32> {
    text.lines()
        .filter(|line| line.starts_with(key))
        .filter_map(|line| line.split_once(':'))
        .filter_map(|(_, number)| {
            let number = number.trim();
            match number.strip_prefix("0x") {
                Some(digits) => u32::from_str_radix(digits, 16).ok(),
                None => number.parse().ok(),
            }
        })
        .collect()
}

fn maker_name(maker: u32) -> String {
    MAKERS
        .iter()
        .find(|known| known.0 == maker)
        .map_or(format!("Maker {maker:#04x}"), |known| known.1.to_string())
}

fn core_name(maker: u32, part: u32) -> String {
    PARTS
        .iter()
        .find(|known| (known.0, known.1) == (maker, part))
        .map_or(format!("Core {part:#05x}"), |known| known.2.to_string())
}

fn processor_name(text: &str) -> String {
    let makers = numbers(text, "CPU implementer");
    let mut kinds: Vec<(u32, u32)> = vec![];
    for kind in makers.iter().copied().zip(numbers(text, "CPU part")) {
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    let Some(first) = kinds.first() else {
        return "ARM processor".into();
    };
    let cores: Vec<String> = kinds
        .iter()
        .rev()
        .map(|(maker, part)| core_name(*maker, *part))
        .collect();
    format!("{} {}", maker_name(first.0), cores.join(" + "))
}

fn topology(name: &str) -> HashSet<String> {
    let folders = read_dir("/sys/devices/system/cpu")
        .into_iter()
        .flatten()
        .flatten();
    folders
        .filter_map(|folder| read_to_string(folder.path().join("topology").join(name)).ok())
        .collect()
}

pub fn complete(cpu: &mut Cpu, text: &str) {
    let physical = topology("thread_siblings_list").len() as u32;
    if physical > 0 {
        cpu.physical = physical.min(cpu.logical);
    }
    cpu.packages = (topology("physical_package_id").len() as u32).max(1);
    if cpu.name.is_empty() || text.contains("CPU implementer") {
        cpu.name = processor_name(text);
    }
    let first = |key: &str| numbers(text, key).first().copied().unwrap_or(0);
    cpu.vendor = maker_name(first("CPU implementer"));
    cpu.family = first("CPU architecture");
    cpu.model = first("CPU part");
    cpu.stepping = first("CPU revision");
    cpu.flags = text
        .lines()
        .find(|line| line.starts_with("Features"))
        .and_then(|line| line.split_once(':'))
        .map_or(String::new(), |(_, flags)| format!(" {} ", flags.trim()));
}

const NEEDED: [&str; 2] = ["atomics", "lrcpc"];

pub fn missing(cpu: &Cpu) -> Option<String> {
    let missing: Vec<&str> = NEEDED
        .into_iter()
        .filter(|feature| !cpu.has(feature))
        .collect();
    (!missing.is_empty()).then(|| missing.join(", "))
}

const OPTIONAL: [(&str, &str); 45] = [
    ("floatingpoint", "fp"),
    ("AdvSIMD", "asimd"),
    ("AdvSIMD_HPFPCvt", "asimd"),
    ("neon", "asimd"),
    ("neon_hpfp", "asimd"),
    ("neon_fp16", "asimdhp"),
    ("armv8_crc32", "crc32"),
    ("armv8_1_atomics", "atomics"),
    ("armv8_2_fhm", "asimdfhm"),
    ("armv8_2_sha512", "sha512"),
    ("armv8_2_sha3", "sha3"),
    ("armv8_3_compnum", "fcma"),
    ("arm.AdvSIMD", "asimd"),
    ("arm.AdvSIMD_HPFPCvt", "asimd"),
    ("arm.FEAT_AES", "aes"),
    ("arm.FEAT_PMULL", "pmull"),
    ("arm.FEAT_SHA1", "sha1"),
    ("arm.FEAT_SHA256", "sha2"),
    ("arm.FEAT_SHA512", "sha512"),
    ("arm.FEAT_SHA3", "sha3"),
    ("arm.FEAT_CRC32", "crc32"),
    ("arm.FEAT_LSE", "atomics"),
    ("arm.FEAT_LSE2", "uscat"),
    ("arm.FEAT_FP16", "fphp"),
    ("arm.FEAT_FHM", "asimdfhm"),
    ("arm.FEAT_RDM", "asimdrdm"),
    ("arm.FEAT_JSCVT", "jscvt"),
    ("arm.FEAT_FCMA", "fcma"),
    ("arm.FEAT_LRCPC", "lrcpc"),
    ("arm.FEAT_LRCPC2", "ilrcpc"),
    ("arm.FEAT_DPB", "dcpop"),
    ("arm.FEAT_DPB2", "dcpodp"),
    ("arm.FEAT_DotProd", "asimddp"),
    ("arm.FEAT_DIT", "dit"),
    ("arm.FEAT_FlagM", "flagm"),
    ("arm.FEAT_FlagM2", "flagm2"),
    ("arm.FEAT_FRINTTS", "frint"),
    ("arm.FEAT_SB", "sb"),
    ("arm.FEAT_SSBS", "ssbs"),
    ("arm.FEAT_BF16", "bf16"),
    ("arm.FEAT_I8MM", "i8mm"),
    ("arm.FEAT_BTI", "bti"),
    ("arm.FEAT_PAuth", "paca"),
    ("arm.FEAT_ECV", "ecv"),
    ("arm.FEAT_AFP", "afp"),
];

pub fn value(name: &str, cpu: &Cpu) -> Option<Value> {
    use Value::*;
    if let Some(name) = name.strip_prefix("hw.optional.") {
        if name == "arm64" {
            return Some(I(1));
        }
        let (_, flag) = OPTIONAL.iter().find(|known| known.0 == name)?;
        return Some(I(cpu.has(flag) as u32));
    }
    Some(match name {
        "hw.cputype" => I(super::MAC_PROCESSOR as u32),
        "hw.cpusubtype" => I(0),
        _ => return None,
    })
}
