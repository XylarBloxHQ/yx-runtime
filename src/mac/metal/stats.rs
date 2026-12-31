use std::fmt::Write;

use super::sync::{self, Pass};
use super::*;
use crate::mac::appkit::screen;

struct Tally {
    process: u32,
    from: f64,
    last: f64,
    aside: f64,
    pictures: u32,
    card: f64,
    waited: u32,
    cpu: f64,
    cpu_before: Option<f64>,
    threads: Vec<Thread>,
    steps: [u32; 96],
    without_card: bool,
}

static SIZE: AtomicU64 = AtomicU64::new(0);

pub fn drawn_size(wide: u32, high: u32) {
    SIZE.store((wide as u64) << 32 | high as u64, Relaxed);
}

pub fn is_drawn_size(wide: u32, high: u32) -> bool {
    SIZE.load(Relaxed) == (wide as u64) << 32 | high as u64
}

static TALLY: Mutex<Tally> = Mutex::new(Tally {
    process: 0,
    from: 0.0,
    last: 0.0,
    aside: 0.0,
    pictures: 0,
    card: 0.0,
    waited: 0,
    cpu: 0.0,
    cpu_before: None,
    threads: vec![],
    steps: [0; 96],
    without_card: false,
});

struct Thread {
    id: u32,
    name: String,
    own: u64,
    system: u64,
    faults: u64,
}

fn threads() -> Vec<Thread> {
    let folder = std::fs::read_dir("/proc/self/task");
    let ids = folder.into_iter().flatten().flatten();
    ids.filter_map(|entry| {
        let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
        let (start, rest) = stat.rsplit_once(") ")?;
        let (id, name) = start.split_once(" (")?;
        let mut numbers = rest.split(' ').map(|word| word.parse().unwrap_or(0));
        Some(Thread {
            id: id.parse().ok()?,
            name: name.into(),
            faults: numbers.nth(7)?,
            own: numbers.nth(3)?,
            system: numbers.next()?,
        })
    })
    .collect()
}

fn every() -> f64 {
    static E: OnceLock<f64> = OnceLock::new();
    *E.get_or_init(|| {
        std::env::var("YX_STATS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(300.0)
    })
}

extern "C" {
    fn clock_gettime(c: i32, t: *mut [i64; 2]) -> i32;
}

fn used() -> f64 {
    let mut t = [0; 2];
    unsafe {
        clock_gettime(2, &mut t);
    }
    t[0] as f64 + t[1] as f64 * 1e-9
}

pub fn picture_through_opengl(time: f64) {
    TALLY.lock().unwrap().without_card = true;
    picture(time, time, false);
}

pub fn picture(start: f64, time: f64, waited: bool) {
    let mut tally = TALLY.lock().unwrap();
    if tally.last == 0.0 {
        tally.start(time);
        return;
    }
    let step = time - tally.last;
    tally.last = time;
    live::add(step, time - start, waited, ASIDE.load(Relaxed));
    if ASIDE.load(Relaxed) {
        tally.aside += step;
        tally.cpu_before.get_or_insert_with(used);
        return;
    }
    if tally.goes_on() && tally.pictures == 0 {
        tally.start(time);
        return;
    }
    tally.pictures += 1;
    tally.card += time - start;
    tally.waited += waited as u32;
    let k = ((step / 0.00025).log2() * 8.0).clamp(0.0, 95.0);
    tally.steps[k as usize] += 1;
    if tally.watched() > every() {
        tally.say();
        tally.start(time);
        WANTED.store(true, Release);
    }
}

impl Tally {
    fn start(&mut self, time: f64) {
        *self = Tally {
            process: std::process::id(),
            from: time,
            last: time,
            aside: 0.0,
            pictures: 0,
            card: 0.0,
            waited: 0,
            cpu: used(),
            cpu_before: None,
            threads: threads(),
            steps: [0; 96],
            without_card: self.without_card,
        };
    }

    fn goes_on(&mut self) -> bool {
        let before = self.cpu_before.take();
        self.cpu += before.map_or(0.0, |before| used() - before);
        before.is_some()
    }

    fn watched(&self) -> f64 {
        self.last - self.from - self.aside
    }

    fn slow(&self) -> f64 {
        let mut left = self.pictures / 100;
        for (k, n) in self.steps.iter().enumerate().rev() {
            if *n > left {
                return 0.25 * 2f64.powf((k + 1) as f64 / 8.0);
            }
            left -= n;
        }
        0.0
    }

    fn say(&self) {
        let (time, n) = (self.watched(), self.pictures.max(1) as f64);
        let pages = std::fs::read_to_string("/proc/self/statm")
            .ok()
            .and_then(|s| s.split(' ').nth(1)?.parse::<f64>().ok())
            .unwrap_or(0.0);
        let minutes = time / 60.0;
        let pictures = n / time;
        let slow = self.slow();
        let card = self.card / n * 1e3;
        let waited = self.waited as f64 / n;
        let processors = (self.cpu_before.unwrap_or_else(used) - self.cpu) / time;
        let megabytes = pages * crate::sys::page_size() as f64 / 1e6;
        let percent = screen::render_percent();
        let about_the_card = if self.without_card {
            String::new()
        } else {
            format!(
                " The card needed {card:.2} ms for each and was the slow part for {:.0} %.",
                waited * 100.0
            )
        };
        eprintln!(
            "yx: {minutes:.1} minutes: {pictures:.0} pictures a second, 1 in 100 took longer than \
             {slow:.1} ms.{about_the_card} {processors:.1} processors, {megabytes:.0} MB"
        );
        if percent < 100 {
            eprintln!("yx: drawn at {percent} % of the window's size and made larger by yx");
        }
        let size = SIZE.load(Relaxed);
        let (wide, high) = (size >> 32, size & 0xffff_ffff);
        let low = 1000.0 / slow.max(0.1);
        let of_the_card = if self.without_card {
            String::new()
        } else {
            format!(" card={card:.4} slow={waited:.3}")
        };
        let heat = crate::heat::share_since_the_last_question().unwrap_or(0.0);
        eprintln!(
            "yx: numbers: minutes={minutes:.2} pictures={pictures:.1} low={low:.1}{of_the_card} \
             processors={processors:.2} memory={megabytes:.0} size={wide}x{high} \
             sharpness={percent} hot={heat:.2}"
        );
        self.say_where();
    }

    fn say_where(&self) {
        let seconds = self.last - self.from;
        let (mut system, mut faults) = (0, 0);
        let mut busy: Vec<_> = threads()
            .into_iter()
            .map(|now| {
                let before = self.threads.iter().find(|before| before.id == now.id);
                let since =
                    |now: u64, get: fn(&Thread) -> u64| now - before.map_or(0, get).min(now);
                let in_system = since(now.system, |thread| thread.system);
                system += in_system;
                faults += since(now.faults, |thread| thread.faults);
                (since(now.own, |thread| thread.own) + in_system, now.name)
            })
            .collect();
        busy.sort_by(|a, b| b.cmp(a));
        let share = |ticks: u64| ticks as f64 / seconds;
        let mut text = String::new();
        for (ticks, name) in busy.iter().take(6) {
            let _ = write!(text, "{name} {:.0} %, ", share(*ticks));
        }
        eprintln!(
            "yx: busiest threads: {text}{:.0} % of a processor in Linux itself, {:.0} new pages a \
             second. For the card: {} MB",
            share(system),
            faults as f64 / seconds,
            memory::used() >> 20
        );
    }
}

static ASIDE: AtomicBool = AtomicBool::new(false);

pub fn aside(is: bool) {
    ASIDE.store(is, Relaxed);
}

pub fn end() {
    if let Ok(tally) = TALLY.try_lock() {
        if tally.process == std::process::id() && tally.watched() > every() / 30.0 {
            tally.say();
        }
    }
}

static WANTED: AtomicBool = AtomicBool::new(false);
static POOL: OnceLock<Handle> = OnceLock::new();

const MARKS: u32 = 128;

pub struct Look {
    marks: u32,
    what: Vec<String>,
}

impl Look {
    pub unsafe fn wanted() -> Option<Look> {
        if !WANTED.load(Relaxed) || !WANTED.swap(false, AcqRel) || gpu().limits.timestamps == 0 {
            return None;
        }
        let device = gpu().dev;
        let pool = *POOL.get_or_init(|| {
            let mut h = 0;
            vk::CreateQueryPool(
                device,
                &vk::QueryPoolCreateInfo {
                    kind: 2,
                    count: MARKS,
                    ..Default::default()
                },
                0,
                &mut h,
            );
            h
        });
        if pool == 0 {
            return None;
        }
        vk::ResetQueryPool(device, pool, 0, MARKS);
        Some(Look {
            marks: 0,
            what: vec![],
        })
    }

    pub unsafe fn mark(&mut self, c: usize, pass: Option<&Pass>) {
        if self.marks == MARKS {
            return;
        }
        vk::CmdWriteTimestamp2(c, 0x10000, POOL.get().copied().unwrap_or(0), self.marks);
        self.marks += 1;
        let Some(p) = pass else { return };
        let [w, h, colors, depth, samples] = p.size;
        self.what.push(if w == 0 {
            (if p.on & sync::T != 0 {
                "copies"
            } else {
                "computing"
            })
            .to_string()
        } else {
            format!(
                "{w}x{h}{}{}{} {} draws",
                if samples > 1 {
                    format!(" x{samples}")
                } else {
                    String::new()
                },
                if colors > 0 {
                    format!(" {colors}c")
                } else {
                    String::new()
                },
                if depth > 0 { " depth" } else { "" },
                p.draws
            )
        });
    }

    pub unsafe fn say(self) {
        let mut t = vec![0u64; self.marks as usize];
        if self.marks < 2
            || vk::GetQueryPoolResults(
                gpu().dev,
                POOL.get().copied().unwrap_or(0),
                0,
                self.marks,
                t.len() * 8,
                t.as_mut_ptr() as usize,
                8,
                1,
            ) != 0
        {
            return;
        }
        let ms =
            |a: u64, b: u64| b.wrapping_sub(a) as f64 * gpu().limits.timestamp_period as f64 / 1e6;
        let all = ms(t[0], t[t.len() - 1]);
        let (mut out, mut rest, mut few) = (String::new(), 0.0, 0);
        for (w, t) in self.what.iter().zip(t.windows(2)) {
            let m = ms(t[0], t[1]);
            if m < all * 0.01 {
                rest += m;
                few += 1;
            } else {
                let _ = write!(out, "{w} {m:.2}, ");
            }
        }
        eprintln!("yx: one picture on the card, {all:.2} ms: {out}{few} small steps {rest:.2}");
    }
}
