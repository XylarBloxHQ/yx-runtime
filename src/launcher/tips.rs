use super::picked::{card_is_slow, got_hot, processor_is_slow, Facts, Picked, Reason, Way};
use super::settings::Settings;
use super::tune::Mode;
use crate::words::say;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub free_memory: Option<u64>,
    pub most_pictures_of_the_screen: Option<f64>,
    pub saves_power: bool,
    pub processor_is_held_back: bool,
    pub nvidia_driver: Option<u32>,
    pub screen_hangs_on_a_weaker_card: bool,
    pub details: Vec<String>,
}

const MOST_TIPS: usize = 4;
const LITTLE_FREE_MEMORY: u64 = 2 << 30;
const LITTLE_MEMORY: u64 = 7 << 30;
const FIRST_NVIDIA_DRIVER: u32 = 550;

pub fn tips(settings: &Settings, facts: &Facts, picked: &Picked, state: &State) -> Vec<String> {
    let mut tips = vec![];
    let driver = facts.hardware.card.as_ref().map_or("", |card| &card.driver);
    let old_nvidia_driver = state
        .nvidia_driver
        .filter(|version| *version < FIRST_NVIDIA_DRIVER);
    if let (Way::OpenGl, Some(version)) = (picked.way, old_nvidia_driver) {
        tips.push(say!(
            "The NVIDIA driver is version {}. From 550 on, yx can use Vulkan, which is faster.",
            version
        ));
    } else if picked.reason == Reason::DriverIsTooOld {
        tips.push(say!(
            "A newer graphics driver would let yx use Vulkan, which is faster."
        ));
    }
    if driver.contains("NVK") || driver.contains("nouveau") {
        tips.push(say!(
            "Your NVIDIA card runs with the free driver. NVIDIA's own driver is faster in games."
        ));
    }

    if state.screen_hangs_on_a_weaker_card && !facts.hardware.laptop {
        tips.push(say!(
            "Your screen is plugged into the mainboard and not into the graphics card. Every picture \
             takes a detour that costs speed, so move the cable."
        ));
    }
    if picked.stays_cool {
        tips.push(say!(
            "The laptop got so hot in your last games that it slowed down. Auto now stays at the rate \
             of your screen, which keeps it cooler and steadier."
        ));
    } else if got_hot(facts) && facts.hardware.laptop {
        tips.push(say!(
            "The laptop got so hot in your last games that it slowed down. Raise its back a little, \
             or set the frame rate to that of your screen."
        ));
    } else if got_hot(facts) {
        tips.push(say!(
            "The PC got so hot in your last games that it slowed down. Clean its fans and filters."
        ));
    }

    let rate = facts.hardware.largest_screen().rate;
    if let Some(most) = state.most_pictures_of_the_screen {
        if most > rate * 1.3 && facts.hardware.screens.len() == 1 {
            tips.push(say!(
                "Your screen runs at {} Hz but can do up to {}. Raise it in your desktop's display \
                 settings.",
                format!("{rate:.0}"),
                format!("{most:.0}")
            ));
        }
    }
    if state.saves_power && !facts.on_battery {
        tips.push(say!(
            "Your PC is set to save power. Choose balanced or performance in its power settings."
        ));
    }
    if state.processor_is_held_back {
        tips.push(say!(
            "The processor is held at its lowest speed (governor powersave). Schedutil or \
             performance is better for games."
        ));
    }
    if let Some(free) = state.free_memory {
        if free < LITTLE_FREE_MEMORY && facts.hardware.memory > 0 {
            tips.push(say!(
                "Only {} GB of memory are free. Close other programs, such as the browser, before you \
                 play.",
                format!("{:.1}", free as f64 / (1u64 << 30) as f64)
            ));
        } else if facts.hardware.memory < LITTLE_MEMORY && facts.hardware.memory > 0 {
            tips.push(say!(
                "This PC has little memory, so close the browser while you play."
            ));
        }
    }
    if facts.on_battery && settings.saves_battery {
        tips.push(say!(
            "The laptop runs on battery, so 60 fps are enough for yx. Plug it in for full speed."
        ));
    }
    if card_is_slow(facts, picked) {
        tips.push(if settings.sharpness == Some(100) {
            say!("The graphics card is the slow part in your games. Sharpness on Auto helps most.")
        } else if settings.mode == Mode::Quality {
            say!("The graphics card is the slow part in your games. Auto picks graphics that fit it.")
        } else {
            say!("The graphics card is the slow part in your games.")
        });
    } else if processor_is_slow(facts, picked) {
        tips.push(say!(
            "The processor is the slow part in your games. Fewer programs beside the game help more \
             than a lower sharpness."
        ));
    }
    tips.truncate(MOST_TIPS);
    tips
}

pub fn most_pictures_in(edid: &[u8]) -> Option<f64> {
    const HEADER: [u8; 8] = [0, 255, 255, 255, 255, 255, 255, 0];
    const FIRST_PART: usize = 54;
    const PART: usize = 18;
    const LIMITS: u8 = 0xfd;
    const ONLY_THE_HIGHEST_IS_ABOVE_255: u8 = 2;
    if edid.len() < 128 || edid[..8] != HEADER {
        return None;
    }
    let mut most = 0.0f64;
    for part in edid[FIRST_PART..126].chunks_exact(PART) {
        if part[..3] == [0, 0, 0] && part[3] == LIMITS {
            let more = if part[4] & ONLY_THE_HIGHEST_IS_ABOVE_255 != 0 {
                255.0
            } else {
                0.0
            };
            most = most.max(part[6] as f64 + more);
        }
        let clock = u16::from_le_bytes([part[0], part[1]]) as f64 * 1e4;
        if clock > 0.0 {
            let number = |low: usize, high: u8| (part[low] as u32 | (high as u32) << 8) as f64;
            let wide = number(2, part[4] >> 4) + number(3, part[4] & 15);
            let high = number(5, part[7] >> 4) + number(6, part[7] & 15);
            most = most.max(clock / (wide * high).max(1.0));
        }
    }
    (30.0..1000.0).contains(&most).then_some(most)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher::hardware::{Card, Hardware, Screen};
    use crate::launcher::history::Session;
    use crate::launcher::measure::Speed;

    fn facts() -> Facts {
        Facts {
            hardware: Hardware {
                card: Some(Card {
                    name: "x".into(),
                    shares_memory: false,
                    memory: 8 << 30,
                    driver: "Mesa".into(),
                }),
                memory: 16 << 30,
                screens: vec![Screen {
                    size: [1920, 1080],
                    scale: 1.0,
                    rate: 60.0,
                }],
                ..Hardware::default()
            },
            speed: Some(Speed {
                card: Some(1.0),
                processor: 1.0,
            }),
            ..Facts::default()
        }
    }

    fn of(facts: &Facts, state: &State) -> Vec<String> {
        let settings = Settings::default();
        tips(&settings, facts, &Picked::new(&settings, facts), state)
    }

    #[test]
    fn a_good_computer_needs_none() {
        let state = State {
            free_memory: Some(9 << 30),
            most_pictures_of_the_screen: Some(61.0),
            nvidia_driver: Some(595),
            ..State::default()
        };
        assert_eq!(of(&facts(), &state), Vec::<String>::new());
    }

    #[test]
    fn what_holds_a_computer_back() {
        let has = |tips: &[String], word: &str| tips.iter().any(|tip| tip.contains(word));
        let state = State {
            free_memory: Some(1 << 30),
            most_pictures_of_the_screen: Some(144.0),
            saves_power: true,
            processor_is_held_back: true,
            nvidia_driver: None,
            ..State::default()
        };
        let tips = of(&facts(), &state);
        assert_eq!(tips.len(), MOST_TIPS);
        for word in ["144", "save power", "governor", "1.0 GB"] {
            assert!(has(&tips, word), "{word}: {tips:?}");
        }

        let state = State {
            screen_hangs_on_a_weaker_card: true,
            ..State::default()
        };
        let mut hot = facts();
        hot.history = vec![Session {
            minutes: 20.0,
            pictures: 200.0,
            hot: 0.5,
            ..Session::default()
        }];
        assert!(has(&of(&hot, &state), "mainboard"));
        assert!(has(&of(&hot, &state), "fans and filters"));
        hot.hardware.laptop = true;
        assert!(!has(&of(&hot, &state), "mainboard"));
        assert!(has(&of(&hot, &state), "Auto now stays"));

        let mut old = facts();
        old.hardware.card = None;
        let state = State {
            nvidia_driver: Some(470),
            ..State::default()
        };
        if !cfg!(target_os = "macos") {
            assert!(has(&of(&old, &state), "470"));
        }

        let mut slow = facts();
        slow.history = vec![
            Session {
                minutes: 20.0,
                pictures: 40.0,
                card: Some(20.0),
                card_was_slow: 0.9,
                level: 8,
                size: [1920, 1080],
                ..Session::default()
            };
            2
        ];
        assert!(has(
            &of(&slow, &State::default()),
            "graphics card is the slow"
        ));
        for game in &mut slow.history {
            game.card = Some(3.0);
            game.card_was_slow = 0.05;
        }
        assert!(has(&of(&slow, &State::default()), "processor is the slow"));
    }

    #[test]
    fn what_a_screen_says_about_itself() {
        let mut edid = [0u8; 128];
        edid[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        assert_eq!(most_pictures_in(&edid), None);
        let full_hd_at_60 = [0x02, 0x3a, 0x80, 0x18, 0x71, 0x38, 0x2d, 0x40];
        edid[54..62].copy_from_slice(&full_hd_at_60);
        assert_eq!(most_pictures_in(&edid).map(f64::round), Some(60.0));
        edid[72..79].copy_from_slice(&[0, 0, 0, 0xfd, 0, 48, 165]);
        assert_eq!(most_pictures_in(&edid), Some(165.0));
        edid[76] = 2;
        edid[78] = 105;
        assert_eq!(most_pictures_in(&edid), Some(360.0));
        assert_eq!(most_pictures_in(&edid[..100]), None);
        edid[0] = 1;
        assert_eq!(most_pictures_in(&edid), None);
    }
}
