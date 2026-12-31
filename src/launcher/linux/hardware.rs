use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::launcher::hardware::{short_name, Card, Hardware};
use crate::launcher::measure::milliseconds_of_work;
use crate::mac::posix::info;
use crate::mac::{metal, without_a_program};

fn memory(meminfo: &str) -> u64 {
    meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))
        .and_then(|rest| rest.trim().strip_suffix(" kB")?.parse::<u64>().ok())
        .map_or(0, |kilobytes| kilobytes << 10)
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

pub fn print_speed() {
    let work = milliseconds_of_work();
    if metal::card().is_some() {
        without_a_program();
        if let Some(time) = metal::measure::milliseconds_for_a_picture() {
            println!("picture = {time:.4}");
        }
    }
    println!("work = {work:.4}");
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

pub fn read() -> Hardware {
    let processor = info::cpu();
    Hardware {
        card: ask_for_card(),
        processor: short_name(&processor.name),
        cores: processor.physical as usize,
        memory: memory(&fs::read_to_string("/proc/meminfo").unwrap_or_default()),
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
    fn answers_of_the_system() {
        assert_eq!(
            memory("MemFree: 1 kB\nMemTotal:       15942396 kB\n"),
            15942396 << 10
        );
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
