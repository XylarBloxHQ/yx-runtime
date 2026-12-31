const GIGABYTE: u64 = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum Class {
    Weak,
    Middle,
    Strong,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub name: String,
    pub shares_memory: bool,
    pub memory: u64,
    pub driver: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hardware {
    pub card: Option<Card>,
    pub processor: String,
    pub cores: usize,
    pub memory: u64,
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

fn graphics() -> &'static str {
    if cfg!(target_os = "macos") {
        "Metal"
    } else {
        "Vulkan"
    }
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

fn class_of_apples_chip(name: &str) -> Option<Class> {
    let chip = name.strip_prefix("Apple M")?;
    let strong = ["Pro", "Max", "Ultra"]
        .iter()
        .any(|kind| chip.contains(kind));
    Some(if strong { Class::Strong } else { Class::Middle })
}

impl Hardware {
    pub fn class(&self) -> Class {
        let Some(card) = &self.card else {
            return Class::Weak;
        };
        if let Some(class) = class_of_apples_chip(&card.name) {
            return class;
        }
        if card.shares_memory {
            return Class::Weak;
        }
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
            _ => format!("No graphics card for {}", graphics()),
        };
        [
            card,
            format!("{}  ·  {} cores", self.processor, self.cores),
            format!("{} GB of RAM", as_sold(self.memory)),
        ]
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
    fn sizes_of_memory() {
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
        assert_eq!(
            class_of_apples_chip("Apple M1 (G13G B1)"),
            Some(Class::Middle)
        );
        assert_eq!(class_of_apples_chip("Apple M2 Pro"), Some(Class::Strong));
        assert_eq!(class_of_apples_chip("Intel Iris Pro Graphics"), None);
    }
}
