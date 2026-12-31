use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::mac::metal::{self, Card};

const GIGABYTE: u64 = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum Class {
    Weak,
    Middle,
    Strong,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hardware {
    pub card: Option<Card>,
    pub processor: String,
    pub cores: usize,
    pub memory: u64,
}

fn processor(cpuinfo: &str) -> (String, usize) {
    let mut name = "";
    let mut cores = vec![];
    let mut package = "";
    for (key, value) in cpuinfo.lines().filter_map(|line| line.split_once(':')) {
        match (key.trim(), value.trim()) {
            ("model name", value) => name = value,
            ("physical id", value) => package = value,
            ("core id", value) if !cores.contains(&(package, value)) => {
                cores.push((package, value));
            }
            _ => {}
        }
    }
    let threads = cpuinfo.matches("processor\t").count();
    let count = if cores.is_empty() {
        threads
    } else {
        cores.len()
    };
    (short_name(name), count)
}

pub fn short_name(name: &str) -> String {
    let mut name = name.to_string();
    for noise in ["(R)", "(TM)", "(r)", "(tm)"] {
        name = name.replace(noise, "");
    }
    for end in [" (", " @", " with ", " CPU"] {
        name.truncate(name.find(end).unwrap_or(name.len()));
    }
    if let Some((_, rest)) = name.split_once("th Gen ") {
        name = rest.into();
    }
    let makers = ["Mesa", "NVIDIA", "GeForce", "AMD", "Intel", "Processor"];
    name.split_whitespace()
        .filter(|word| !makers.contains(word) && !word.ends_with("-Core"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn memory(meminfo: &str) -> u64 {
    meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))
        .and_then(|rest| rest.trim().strip_suffix(" kB")?.parse::<u64>().ok())
        .map_or(0, |kilobytes| kilobytes << 10)
}

fn gigabytes(bytes: u64) -> u64 {
    let half = GIGABYTE / 2;
    (bytes + half) / GIGABYTE
}

fn as_sold(bytes: u64) -> u64 {
    const SIZES: [u64; 15] = [2, 4, 6, 8, 12, 16, 20, 24, 32, 40, 48, 64, 96, 128, 192];
    let least = bytes.div_ceil(GIGABYTE);
    SIZES
        .into_iter()
        .find(|size| *size >= least)
        .unwrap_or(least)
}

fn read_card(text: &str) -> Option<Card> {
    let mut lines = text.lines();
    Some(Card {
        name: lines.next().filter(|name| !name.is_empty())?.into(),
        shares_memory: lines.next()? == "shared",
        memory: lines.next()?.parse().ok()?,
        driver: lines.next().unwrap_or("").into(),
    })
}

pub fn print_card() {
    if let Some(card) = metal::card() {
        let kind = if card.shares_memory { "shared" } else { "own" };
        println!("{}\n{kind}\n{}\n{}", card.name, card.memory, card.driver);
    }
}

fn this_program() -> Option<PathBuf> {
    let other = std::env::var_os("YX_PROGRAM").filter(|_| cfg!(test));
    other
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
}

fn ask_for_card() -> Option<Card> {
    let output = Command::new(this_program()?)
        .arg("card")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    read_card(&String::from_utf8_lossy(&output.stdout))
}

impl Hardware {
    pub fn read() -> Hardware {
        let text = |path| fs::read_to_string(path).unwrap_or_default();
        let (processor, cores) = processor(&text("/proc/cpuinfo"));
        Hardware {
            card: ask_for_card(),
            processor,
            cores,
            memory: memory(&text("/proc/meminfo")),
        }
    }

    pub fn class(&self) -> Class {
        let Some(card) = self.card.as_ref().filter(|card| !card.shares_memory) else {
            return Class::Weak;
        };
        match card.memory as f64 / GIGABYTE as f64 {
            memory if memory > 7.5 => Class::Strong,
            memory if memory > 3.5 => Class::Middle,
            _ => Class::Weak,
        }
    }

    pub fn card_name(&self) -> Option<String> {
        self.card.as_ref().map(|card| short_name(&card.name))
    }

    pub fn lines(&self) -> [String; 3] {
        let card = match (&self.card, self.card_name()) {
            (Some(card), Some(name)) if !card.shares_memory => {
                format!("{name}  ·  {} GB", gigabytes(card.memory))
            }
            (_, Some(name)) => format!("{name}  ·  shares the RAM"),
            _ => "No graphics card for Vulkan".into(),
        };
        [
            card,
            format!("{}  ·  {} cores", self.processor, self.cores),
            format!("{} GB of RAM", as_sold(self.memory)),
        ]
    }
}

fn numbers(list: &str) -> Vec<usize> {
    list.trim()
        .split(',')
        .filter_map(|part| {
            let (first, last) = part.split_once('-').unwrap_or((part, part));
            Some(first.parse().ok()?..=last.parse().ok()?)
        })
        .flatten()
        .collect()
}

pub fn cores_with_most_cache(processors: &Path) -> Option<Vec<usize>> {
    let mut groups: Vec<(u64, Vec<usize>)> = vec![];
    for index in 0.. {
        let cache = processors.join(format!("cpu{index}/cache/index3"));
        let Ok(list) = fs::read_to_string(cache.join("shared_cpu_list")) else {
            break;
        };
        let size = fs::read_to_string(cache.join("size")).ok()?;
        let size = size.trim().trim_end_matches('K').parse().ok()?;
        let group = (size, numbers(&list));
        if !groups.contains(&group) {
            groups.push(group);
        }
    }
    groups.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
    match &groups[..] {
        [(most, cores), (next, _), ..] if *most >= next * 3 / 2 && cores.len() >= 6 => {
            Some(cores.clone())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_without_the_noise() {
        for (full, short) in [
            ("NVIDIA GeForce RTX 5050", "RTX 5050"),
            ("AMD Radeon RX 6700 XT (RADV NAVI22)", "Radeon RX 6700 XT"),
            ("Intel(R) UHD Graphics 630 (CFL GT2)", "UHD Graphics 630"),
            ("AMD Ryzen 7 7800X3D 8-Core Processor", "Ryzen 7 7800X3D"),
            ("AMD Ryzen 5 5600G with Radeon Graphics", "Ryzen 5 5600G"),
            ("Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz", "Core i7-9700K"),
            ("12th Gen Intel(R) Core(TM) i5-12400F", "Core i5-12400F"),
        ] {
            assert_eq!(short_name(full), short);
        }
    }

    #[test]
    fn processors_and_memory() {
        let thread = |number: usize, core: usize| {
            format!(
                "processor\t: {number}\nmodel name\t: AMD Ryzen 5 5600 6-Core Processor\n\
                 physical id\t: 0\ncore id\t\t: {core}\n\n"
            )
        };
        let info: String = (0..12).map(|number| thread(number, number % 6)).collect();
        assert_eq!(processor(&info), ("Ryzen 5 5600".into(), 6));
        assert_eq!(
            memory("MemFree: 1 kB\nMemTotal:       15942396 kB\n"),
            15942396 << 10
        );
        assert_eq!(as_sold(15942396 << 10), 16);
        assert_eq!(as_sold(64 << 30), 64);
        assert_eq!(gigabytes(8151 << 20), 8);
    }

    #[test]
    fn classes_of_cards() {
        let with = |shares_memory, megabytes: u64| Hardware {
            card: Some(Card {
                name: "x".into(),
                shares_memory,
                memory: megabytes << 20,
                driver: String::new(),
            }),
            ..Hardware::default()
        };
        assert_eq!(with(false, 8151).class(), Class::Strong);
        assert_eq!(with(false, 6144).class(), Class::Middle);
        assert_eq!(with(false, 2048).class(), Class::Weak);
        assert_eq!(with(true, 16000).class(), Class::Weak);
        assert_eq!(Hardware::default().class(), Class::Weak);
        assert_eq!(read_card("A card\nown\n5\n").unwrap().memory, 5);
        assert_eq!(read_card(""), None);
    }

    #[test]
    fn the_part_with_more_cache() {
        let root = std::env::temp_dir().join(format!("yx-cores-{}", std::process::id()));
        let write = |sizes: [u32; 2]| {
            for index in 0..16 {
                let cache = root.join(format!("cpu{index}/cache/index3"));
                fs::create_dir_all(&cache).unwrap();
                let part = index / 8;
                let list = ["0-7", "8-15"][part];
                fs::write(cache.join("shared_cpu_list"), format!("{list}\n")).unwrap();
                fs::write(cache.join("size"), format!("{}K\n", sizes[part])).unwrap();
            }
        };
        assert_eq!(cores_with_most_cache(&root), None);
        write([32768, 98304]);
        assert_eq!(cores_with_most_cache(&root), Some((8..16).collect()));
        write([32768, 32768]);
        assert_eq!(cores_with_most_cache(&root), None);
        fs::remove_dir_all(root).unwrap();
        assert_eq!(numbers("0-2,8,10-11\n"), [0, 1, 2, 8, 10, 11]);
    }
}
