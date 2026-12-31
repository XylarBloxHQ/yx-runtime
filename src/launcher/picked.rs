use super::auto::{choose, learn, Bounds, Choice, Limit};
use super::hardware::Hardware;
use super::history::Session;
use super::measure::Speed;
use super::settings::{Graphics, Settings};
use super::tune::Mode;
use crate::words::say;

const ON_MACOS: bool = cfg!(target_os = "macos");
const PLENTY_OF_MEMORY: u64 = 11 << 30;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Vulkan,
    OpenGl,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    Wished,
    Fastest,
    Headset,
    CardIsTooOld,
    DriverIsTooOld,
    DidNotStart,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub hardware: Hardware,
    pub speed: Option<Speed>,
    pub history: Vec<Session>,
    pub universe: Option<u64>,
    pub tuned: Option<u32>,
    pub by_hand: Option<u32>,
    pub most: Option<u32>,
    pub vulkan_failed: bool,
    pub on_battery: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Picked {
    pub way: Way,
    pub reason: Reason,
    pub choice: Option<Choice>,
    pub by_hand: Option<u32>,
    pub plenty_of_memory: bool,
}

fn way(settings: &Settings, facts: &Facts) -> (Way, Reason) {
    if ON_MACOS {
        return (Way::Vulkan, Reason::Fastest);
    }
    if settings.vr {
        return (Way::Vulkan, Reason::Headset);
    }
    match settings.graphics {
        Graphics::Vulkan => (Way::Vulkan, Reason::Wished),
        Graphics::OpenGl => (Way::OpenGl, Reason::Wished),
        Graphics::Auto if facts.hardware.card.is_none() => (Way::OpenGl, Reason::CardIsTooOld),
        Graphics::Auto if facts.speed.is_some_and(|speed| speed.card.is_none()) => {
            (Way::OpenGl, Reason::DriverIsTooOld)
        }
        Graphics::Auto if facts.vulkan_failed => (Way::OpenGl, Reason::DidNotStart),
        Graphics::Auto => (Way::Vulkan, Reason::Fastest),
    }
}

impl Picked {
    pub fn new(settings: &Settings, facts: &Facts) -> Picked {
        let (way, reason) = way(settings, facts);
        let on_battery = facts.on_battery && settings.saves_battery;
        let machine = facts
            .hardware
            .machine(facts.speed, way == Way::OpenGl, on_battery);
        let choice = settings.mode.wish(settings.far_view).map(|wish| {
            let costs = learn(&facts.history, &machine, facts.universe);
            let bounds = Bounds {
                before: facts.tuned,
                most: facts.most.filter(|_| settings.mode == Mode::Auto),
                percent: settings.sharpness,
                sharpness_stays: way == Way::OpenGl,
            };
            choose(wish, &machine, &costs, bounds)
        });
        Picked {
            way,
            reason,
            choice,
            by_hand: facts.by_hand.filter(|_| choice.is_some()),
            plenty_of_memory: facts.hardware.memory >= PLENTY_OF_MEMORY,
        }
    }

    pub fn level(&self) -> u32 {
        let chosen = self.choice.map_or(0, |choice| choice.level);
        self.by_hand.unwrap_or(chosen)
    }

    pub fn percent(&self, settings: &Settings) -> u32 {
        let chosen = self.choice.map_or(100, |choice| choice.percent);
        settings.sharpness.unwrap_or(chosen)
    }

    pub fn goal(&self) -> f64 {
        self.choice.map_or(60.0, |choice| choice.goal)
    }

    pub fn about_the_way(&self) -> String {
        match self.way {
            Way::Vulkan if ON_MACOS => "Metal".into(),
            Way::Vulkan => "Vulkan".into(),
            Way::OpenGl => "OpenGL".into(),
        }
    }

    pub fn why_this_way(&self) -> String {
        match self.reason {
            Reason::Wished => say!("You chose it."),
            Reason::Fastest => say!("The fastest way for your graphics card."),
            Reason::Headset => say!("VR headsets need Vulkan."),
            Reason::CardIsTooOld => {
                say!("yx found no graphics card with a driver for Vulkan 1.3.")
            }
            Reason::DriverIsTooOld => {
                say!("Vulkan needs a newer driver: NVIDIA 550, Mesa 24.0 or later.")
            }
            Reason::DidNotStart => {
                say!("Roblox did not start with Vulkan here, so yx took OpenGL.")
            }
        }
    }

    pub fn why_this_choice(&self) -> String {
        if let Some(level) = self.by_hand {
            return if level == 0 {
                say!("You set the graphics to automatic in Roblox's menu, and that counts.")
            } else {
                say!(
                    "You set graphics {} in Roblox's menu, and that counts.",
                    level
                )
            };
        }
        let Some(choice) = &self.choice else {
            return say!("What you set in Roblox's own menu counts.");
        };
        match choice.limit {
            Limit::Nothing => say!("This PC has power to spare."),
            Limit::Card => say!("More would be too much for the graphics card."),
            Limit::Processor => say!("More would be too much for the processor."),
            Limit::Memory => say!("More would need more memory."),
            Limit::HeavyGames => say!("More could be too much in heavy games."),
            Limit::Wish => say!(
                "Not higher, because you once set graphics {} in Roblox's menu. Choose Auto again to \
                 lift that.",
                choice.level
            ),
        }
    }

    pub fn where_from(&self) -> String {
        match &self.choice {
            None => String::new(),
            Some(choice) if choice.learned => say!("Learned from your last games."),
            Some(_) => say!("A first guess. yx learns from every game."),
        }
    }
}

pub fn processor_is_slow(facts: &Facts, picked: &Picked) -> bool {
    let learned = picked.choice.is_some_and(|choice| choice.learned);
    let last = facts.history.iter().rev().take(5);
    let played: Vec<_> = last.filter(|game| !game.limited).collect();
    let by_the_processor = played.iter().filter(|game| game.card_was_slow < 0.2);
    let slower_than_wished = played.iter().any(|game| game.pictures < picked.goal());
    let count = by_the_processor.count();
    learned && count > 0 && count * 2 > played.len() && slower_than_wished
}

pub fn card_is_slow(facts: &Facts, picked: &Picked) -> bool {
    let last = facts.history.iter().rev().take(5);
    let played: Vec<_> = last.filter(|game| !game.limited).collect();
    let by_the_card = played.iter().filter(|game| game.card_was_slow > 0.6);
    let slower_than_wished = played.iter().any(|game| game.pictures < picked.goal());
    by_the_card.count() * 2 > played.len() && slower_than_wished
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher::hardware::{Card, Screen};

    fn facts() -> Facts {
        Facts {
            hardware: Hardware {
                card: Some(Card {
                    name: "NVIDIA GeForce RTX 5050".into(),
                    shares_memory: false,
                    memory: 8151 << 20,
                    driver: "NVIDIA 595".into(),
                }),
                processor: "Ryzen 7 7800X3D".into(),
                cores: 8,
                threads: 8,
                memory: 16 << 30,
                screens: vec![Screen {
                    size: [1920, 1080],
                    scale: 1.0,
                    rate: 200.0,
                }],
                laptop: false,
            },
            speed: Some(Speed {
                card: Some(1.0),
                processor: 1.0,
            }),
            ..Facts::default()
        }
    }

    #[test]
    fn the_way_to_draw() {
        let of = |graphics, change: &dyn Fn(&mut Facts)| {
            let mut facts = facts();
            change(&mut facts);
            let settings = Settings {
                graphics,
                ..Settings::default()
            };
            let picked = Picked::new(&settings, &facts);
            (picked.way, picked.reason)
        };
        if ON_MACOS {
            return;
        }
        let nothing = |_: &mut Facts| {};
        assert_eq!(of(Graphics::Auto, &nothing), (Way::Vulkan, Reason::Fastest));
        assert_eq!(
            of(Graphics::OpenGl, &nothing),
            (Way::OpenGl, Reason::Wished)
        );
        let old = |facts: &mut Facts| facts.hardware.card = None;
        assert_eq!(
            of(Graphics::Auto, &old),
            (Way::OpenGl, Reason::CardIsTooOld)
        );
        assert_eq!(of(Graphics::Vulkan, &old), (Way::Vulkan, Reason::Wished));
        let old = |facts: &mut Facts| facts.speed.as_mut().unwrap().card = None;
        assert_eq!(
            of(Graphics::Auto, &old),
            (Way::OpenGl, Reason::DriverIsTooOld)
        );
        let failed = |facts: &mut Facts| facts.vulkan_failed = true;
        assert_eq!(
            of(Graphics::Auto, &failed),
            (Way::OpenGl, Reason::DidNotStart)
        );
        let with_a_headset = Settings {
            vr: true,
            graphics: Graphics::OpenGl,
            ..Settings::default()
        };
        assert_eq!(Picked::new(&with_a_headset, &facts()).way, Way::Vulkan);
    }

    #[test]
    fn hands_and_modes() {
        let settings = Settings::default();
        let picked = Picked::new(&settings, &facts());
        assert_eq!((picked.level(), picked.percent(&settings)), (10, 100));
        assert!(picked.plenty_of_memory);

        let changed = Facts {
            by_hand: Some(4),
            ..facts()
        };
        assert_eq!(Picked::new(&settings, &changed).level(), 4);
        let held = Facts {
            most: Some(6),
            ..facts()
        };
        assert_eq!(Picked::new(&settings, &held).level(), 6);

        let own = Settings {
            mode: Mode::Own,
            ..Settings::default()
        };
        let picked = Picked::new(&own, &changed);
        assert_eq!((picked.choice, picked.by_hand), (None, None));
        assert_eq!(picked.percent(&own), 100);
        let soft = Settings {
            sharpness: Some(75),
            ..own
        };
        assert_eq!(Picked::new(&soft, &facts()).percent(&soft), 75);
    }
}
