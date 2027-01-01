use super::*;
use crate::launcher::least_percent;
use crate::mac::appkit::screen;

const BLOCK: f64 = 0.5;
const BLOCKS_FOR_LOWS: usize = 8;
const PICTURES_IN_A_BLOCK: usize = 4096;

#[derive(Clone, Copy, Default, Debug)]
pub struct Numbers {
    pub pictures: f64,
    pub low: f64,
    pub card: f64,
    pub card_was_slow: f64,
}

struct Tally {
    time: f64,
    card: f64,
    waited: u32,
    steps: Vec<f32>,
    before: [Vec<f32>; BLOCKS_FOR_LOWS],
    sorted_steps: Vec<f32>,
    turn: usize,
    numbers: Option<Numbers>,
    sharpness: Option<Sharpness>,
}

static TALLY: Mutex<Tally> = Mutex::new(Tally {
    time: 0.0,
    card: 0.0,
    waited: 0,
    steps: vec![],
    before: [const { vec![] }; BLOCKS_FOR_LOWS],
    sorted_steps: vec![],
    turn: 0,
    numbers: None,
    sharpness: None,
});

static SHOWN: AtomicBool = AtomicBool::new(false);
static ADAPTIVE: AtomicBool = AtomicBool::new(false);

pub fn start() {
    let on = |name: &str| std::env::var(name).as_deref() == Ok("on");
    SHOWN.store(on("YX_COUNTER"), Relaxed);
    if screen::sharpness_moves() {
        let lines = screen::all().iter().map(|(_, lines, ..)| *lines).max();
        let least = least_percent(lines.unwrap_or(0).max(0) as u32);
        let percent = screen::render_percent().max(least);
        let mut tally = TALLY.lock().unwrap();
        tally.sharpness = Some(Sharpness::new(goal(), percent, least));
        ADAPTIVE.store(true, Relaxed);
    }
}

fn goal() -> f64 {
    let given = std::env::var("YX_GOAL")
        .ok()
        .and_then(|text| text.parse().ok());
    given.unwrap_or(60.0_f64).clamp(30.0, 500.0)
}

pub fn is_slower_than_the_screen() -> bool {
    let rates = screen::all().into_iter().map(|(.., rate)| rate);
    let rate = rates.fold(60.0, f64::max);
    let wished = match screen::wish() {
        0.0 => rate,
        limit => limit.min(rate),
    };
    let numbers = TALLY.lock().unwrap().numbers;
    numbers.is_some_and(|now| now.pictures < 0.9 * wished)
}

pub fn stay_sharp() {
    {
        let mut tally = TALLY.lock().unwrap();
        tally.sharpness = None;
        ADAPTIVE.store(false, Relaxed);
    }
    screen::change_render_percent(100);
}

pub fn toggle() {
    SHOWN.fetch_xor(true, Relaxed);
}

pub fn counts() -> bool {
    SHOWN.load(Relaxed)
}

pub fn add(step: f64, card: f64, waited: bool, aside: bool) {
    if !counts() && !ADAPTIVE.load(Relaxed) {
        return;
    }
    let mut tally = TALLY.lock().unwrap();
    if !counts() && tally.sharpness.is_none() {
        return;
    }
    tally.time += step;
    tally.card += card;
    tally.waited += waited as u32;
    if tally.steps.len() < PICTURES_IN_A_BLOCK {
        tally.steps.push(step as f32);
    }
    if tally.time < BLOCK {
        return;
    }
    let numbers = tally.finish_block();
    if aside {
        return;
    }
    let enough = crate::mac::boost::enough_pictures();
    let percent = tally
        .sharpness
        .as_mut()
        .and_then(|now| now.next(numbers, enough));
    if let Some(percent) = percent {
        drop(tally);
        screen::change_render_percent(percent);
    }
}

impl Tally {
    fn finish_block(&mut self) -> Numbers {
        let count = self.steps.len().max(1) as f64;
        let turn = self.turn % BLOCKS_FOR_LOWS;
        std::mem::swap(&mut self.before[turn], &mut self.steps);
        self.steps.clear();
        self.turn += 1;
        let numbers = Numbers {
            pictures: count / self.time,
            low: self.low(),
            card: self.card / count,
            card_was_slow: self.waited as f64 / count,
        };
        (self.time, self.card, self.waited) = (0.0, 0.0, 0);
        self.numbers = Some(numbers);
        numbers
    }

    fn low(&mut self) -> f64 {
        let steps = &mut self.sorted_steps;
        steps.clear();
        for block in &self.before {
            steps.extend_from_slice(block);
        }
        let place = steps.len() / 100;
        if steps.is_empty() {
            return 0.0;
        }
        let (_, step, _) = steps.select_nth_unstable_by(place, |a, b| b.total_cmp(a));
        1.0 / (*step as f64).max(1e-5)
    }
}

pub fn lines() -> Option<[String; 3]> {
    if !counts() {
        return None;
    }
    let Numbers {
        pictures,
        low,
        card,
        ..
    } = TALLY.lock().unwrap().numbers?;
    let busy = (card * pictures * 100.0).min(100.0);
    Some([
        format!("{pictures:.0} FPS"),
        format!("{low:.0} LOW"),
        format!("{busy:.0}% GPU"),
    ])
}

const STEP: u32 = 5;
const LARGEST_DROP: u32 = 20;
const FIXED_SHARE: f64 = 0.25;
const FULL: f64 = 0.9;
const ROOMY: f64 = 0.75;
const PATIENCE: u32 = 10;
const MOST_PATIENCE: u32 = 240;
const BLOCKS_UNTIL_A_DROP: u32 = 2;
const SOON: u32 = 60;

struct Sharpness {
    goal: f64,
    percent: u32,
    least: u32,
    slow: u32,
    roomy: u32,
    since_raise: u32,
    patience: u32,
}

impl Sharpness {
    fn new(goal: f64, percent: u32, least: u32) -> Sharpness {
        Sharpness {
            goal,
            percent,
            least,
            slow: 0,
            roomy: 0,
            since_raise: SOON,
            patience: PATIENCE,
        }
    }

    fn cost_at(&self, percent: u32, card: f64) -> f64 {
        let side = percent as f64 / self.percent as f64;
        card * (FIXED_SHARE + (1.0 - FIXED_SHARE) * side * side)
    }

    fn next(&mut self, now: Numbers, enough: Option<f64>) -> Option<u32> {
        let goal = enough.map_or(self.goal, |enough| enough.min(self.goal));
        let budget = 1.0 / goal;
        self.since_raise = self.since_raise.saturating_add(1);
        let card_is_slow = now.card_was_slow > 0.5 && now.card > FULL * budget;
        if card_is_slow && now.pictures < 0.97 * goal {
            self.roomy = 0;
            self.slow += 1;
            if self.slow < BLOCKS_UNTIL_A_DROP || self.percent <= self.least {
                return None;
            }
            return Some(self.drop_to_fit(now.card, FULL * budget));
        }
        self.slow = 0;
        let next = self.percent + STEP;
        if next > 100 || self.cost_at(next, now.card) > ROOMY * budget {
            self.roomy = 0;
            return None;
        }
        self.roomy += 1;
        if self.roomy < self.patience {
            return None;
        }
        self.since_raise = 0;
        self.set(next)
    }

    fn drop_to_fit(&mut self, card: f64, most: f64) -> u32 {
        if self.since_raise < SOON {
            self.patience = (self.patience * 2).min(MOST_PATIENCE);
        }
        let floor = self.percent.saturating_sub(LARGEST_DROP).max(self.least);
        let mut percent = self.percent - STEP;
        while percent > floor && self.cost_at(percent, card) > most {
            percent -= STEP;
        }
        let percent = percent.max(floor);
        self.set(percent);
        percent
    }

    fn set(&mut self, percent: u32) -> Option<u32> {
        (self.slow, self.roomy) = (0, 0);
        self.percent = percent;
        Some(percent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(goal: f64, start: u32, blocks: usize, card_at_full: impl Fn(usize) -> f64) -> Vec<u32> {
        const PROCESSOR: f64 = 0.004;
        let mut sharpness = Sharpness::new(goal, start, 50);
        (0..blocks)
            .map(|block| {
                let side = sharpness.percent as f64 / 100.0;
                let card = card_at_full(block) * (0.3 + 0.7 * side * side);
                let step = card.max(PROCESSOR);
                let numbers = Numbers {
                    pictures: 1.0 / step,
                    low: 0.0,
                    card,
                    card_was_slow: (card > PROCESSOR) as u32 as f64,
                };
                sharpness.next(numbers, None);
                sharpness.percent
            })
            .collect()
    }

    #[test]
    fn a_fast_card_stays_sharp() {
        assert!(play(120.0, 100, 200, |_| 0.003)
            .iter()
            .all(|percent| *percent == 100));
    }

    #[test]
    fn a_weak_card_reaches_the_goal() {
        let list = play(60.0, 100, 200, |_| 0.024);
        let last = *list.last().unwrap();
        assert!((55..=80).contains(&last), "{list:?}");
        let side = last as f64 / 100.0;
        assert!(0.024 * (0.3 + 0.7 * side * side) < 1.0 / 60.0);
        let changes = list.windows(2).filter(|pair| pair[0] != pair[1]).count();
        assert!(changes <= 6, "{list:?}");
    }

    #[test]
    fn a_hopeless_card_ends_at_the_least() {
        let list = play(60.0, 100, 40, |_| 0.2);
        assert_eq!(*list.last().unwrap(), 50);
    }

    #[test]
    fn sharpness_comes_back_after_a_heavy_place() {
        let list = play(
            60.0,
            100,
            400,
            |block| if block < 40 { 0.03 } else { 0.008 },
        );
        assert!(list[39] < 80, "{list:?}");
        assert_eq!(*list.last().unwrap(), 100);
    }

    #[test]
    fn a_slow_processor_costs_no_sharpness() {
        let mut sharpness = Sharpness::new(60.0, 100, 50);
        for _ in 0..50 {
            let numbers = Numbers {
                pictures: 30.0,
                low: 20.0,
                card: 0.008,
                card_was_slow: 0.1,
            };
            assert_eq!(sharpness.next(numbers, None), None);
        }
    }

    #[test]
    fn a_battery_asks_for_less() {
        let slow = Numbers {
            pictures: 70.0,
            low: 60.0,
            card: 0.014,
            card_was_slow: 1.0,
        };
        let mut sharpness = Sharpness::new(120.0, 100, 50);
        assert_eq!(sharpness.next(slow, Some(60.0)), None);
        assert_eq!(sharpness.next(slow, Some(60.0)), None);
        assert_eq!(sharpness.next(slow, None), None);
        assert!(sharpness
            .next(slow, None)
            .is_some_and(|percent| percent < 100));
    }

    #[test]
    fn lows_and_averages() {
        let mut tally = Tally {
            time: 1.0,
            card: 0.5,
            waited: 50,
            steps: [vec![0.01; 98], vec![0.05; 2]].concat(),
            before: Default::default(),
            sorted_steps: vec![],
            turn: 0,
            numbers: None,
            sharpness: None,
        };
        let numbers = tally.finish_block();
        assert_eq!(numbers.pictures, 100.0);
        assert!((numbers.low - 20.0).abs() < 0.01, "{numbers:?}");
        assert!((numbers.card - 0.005).abs() < 1e-9);
        assert_eq!(numbers.card_was_slow, 0.5);

        for _ in 0..BLOCKS_FOR_LOWS {
            assert!(tally.steps.is_empty());
            tally.steps.extend([0.01; 100]);
            tally.time = 1.0;
            tally.finish_block();
        }
        assert!((tally.numbers.unwrap().low - 100.0).abs() < 0.01);
    }
}
