use std::fmt::Write;

use super::sync::{self, Pass};
use super::*;

struct Tally {
    process: u32,
    from: f64,
    last: f64,
    pictures: u32,
    card: f64,
    waited: u32,
    cpu: f64,
    steps: [u32; 96],
}

static TALLY: Mutex<Tally> = Mutex::new(Tally {
    process: 0,
    from: 0.0,
    last: 0.0,
    pictures: 0,
    card: 0.0,
    waited: 0,
    cpu: 0.0,
    steps: [0; 96],
});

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

pub fn picture(start: f64, time: f64, waited: bool) {
    let mut tally = TALLY.lock().unwrap();
    if tally.last == 0.0 {
        tally.start(time);
        return;
    }
    let step = time - tally.last;
    tally.last = time;
    tally.pictures += 1;
    tally.card += time - start;
    tally.waited += waited as u32;
    let k = ((step / 0.00025).log2() * 8.0).clamp(0.0, 95.0);
    tally.steps[k as usize] += 1;
    if time - tally.from > every() {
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
            pictures: 0,
            card: 0.0,
            waited: 0,
            cpu: used(),
            steps: [0; 96],
        };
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
        let (time, n) = (self.last - self.from, self.pictures.max(1) as f64);
        let pages = std::fs::read_to_string("/proc/self/statm")
            .ok()
            .and_then(|s| s.split(' ').nth(1)?.parse::<f64>().ok())
            .unwrap_or(0.0);
        eprintln!(
            "yx: {:.1} minutes: {:.0} pictures a second, 1 in 100 took longer than {:.1} ms. The \
             card needed {:.2} ms for each and was the slow part for {:.0} %. {:.1} processors, \
             {:.0} MB",
            time / 60.0,
            n / time,
            self.slow(),
            self.card / n * 1e3,
            self.waited as f64 / n * 100.0,
            (used() - self.cpu) / time,
            pages * 4096.0 / 1e6
        );
    }
}

pub fn end() {
    if let Ok(tally) = TALLY.try_lock() {
        if tally.process == std::process::id() && tally.last - tally.from > every() / 30.0 {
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
