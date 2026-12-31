use std::collections::VecDeque;

use super::encode::Cmd;
use super::*;
use crate::mac::appkit::ui::now;

const RING: usize = 16;
const NEEDS: usize = 32;
const COSTS: usize = 8;

const SPARE: f64 = 0.0004;
const LATE: f64 = 0.0015;
const SLOW: f64 = 0.1;
const WORTH: f64 = 0.0002;

#[derive(Default)]
struct Line {
    committed: u64,
    done: u64,
    told: u64,
    line: u64,
    first: [f64; RING],
    given: [f64; RING],
    end: [f64; RING],
    ahead: [f64; RING],
    cost: [f64; COSTS],
    costs: usize,
    need: [f64; NEEDS],
    needs: usize,
    guess: (u64, f64),
}

fn at_(n: u64) -> usize {
    n as usize % RING
}

impl Line {
    fn commit(&mut self, time: f64) -> u64 {
        self.committed += 1;
        let n = self.committed;
        self.line = self.line.max(n - self.told);
        let i = at_(n);
        (self.first[i], self.given[i], self.end[i], self.ahead[i]) = (time, 0.0, 0.0, f64::NAN);
        if self.told + 1 >= n {
            self.ahead[i] = self.expected(n, time) - time;
        }
        n
    }

    fn given(&mut self, count: u64, first: f64, time: f64) {
        let i = at_(count);
        self.first[i] = first;
        self.given[i] = time;
        self.learn(count);
    }

    fn ended(&mut self, count: u64, time: f64) -> (f64, bool) {
        let i = at_(count);
        let before = if count > 1 {
            self.end[at_(count - 1)]
        } else {
            0.0
        };
        self.end[i] = time;
        self.done = count;
        self.cost[self.costs % COSTS] = time - before.max(self.first[i]);
        self.costs += 1;
        self.learn(count + 1);
        (before.max(self.first[i]), before > self.first[i])
    }

    fn learn(&mut self, count: u64) {
        if count < 2 || count > self.committed {
            return;
        }
        let (i, b) = (at_(count), at_(count - 1));
        if self.given[i] == 0.0 || self.end[b] == 0.0 || self.ahead[b].is_nan() {
            return;
        }
        self.need[self.needs % NEEDS] = self.ahead[b] - (self.end[b] - self.given[i]);
        self.needs += 1;
    }

    fn least(&self) -> f64 {
        self.cost.into_iter().fold(f64::INFINITY, f64::min)
    }

    fn expected(&self, count: u64, time: f64) -> f64 {
        if self.done >= count {
            return self.end[at_(count)];
        }
        let c = self.least();
        let mut e = self.end[at_(self.done)];
        for k in self.done + 1..=count {
            e = (e.max(self.first[at_(k)]) + c).max(time);
        }
        e
    }

    fn lead(&self) -> f64 {
        if self.needs < 8 || self.costs < COSTS {
            return f64::INFINITY;
        }
        let mut list = self.need;
        let needs = self.needs.min(NEEDS);
        let l = &mut list[..needs];
        l.sort_by(|a, b| b.total_cmp(a));
        l[needs / 12] + SPARE
    }

    fn keep(&mut self, k: u64, time: f64) -> Option<f64> {
        let (number, lead, least) = (self.committed, self.lead(), self.least());
        if least > SLOW || time > self.end[at_(k)] + SLOW {
            return None;
        }
        let expected = self.expected(number, time);

        if number - self.told < self.line {
            if least < lead + WORTH {
                return None;
            }
            let w = expected + LATE;
            if w > time {
                return Some(w);
            }
            self.line = number - self.told;
            return None;
        }
        if self.done >= number {
            return None;
        }
        self.guess = (number, expected);
        let w = expected - lead;
        (w > time + 0.00002).then_some(w)
    }

    fn tell(&mut self, k: u64, time: f64) {
        self.told = k;
        let n = self.committed;
        if n > k {
            self.ahead[at_(n)] = if self.guess.0 == n {
                self.guess.1
            } else {
                self.expected(n, time)
            } - time;
        }
    }
}

static LINE: (Mutex<Line>, Condvar) = (
    Mutex::new(Line {
        committed: 0,
        done: 0,
        told: 0,
        line: 0,
        first: [0.0; RING],
        given: [0.0; RING],
        end: [0.0; RING],
        ahead: [0.0; RING],
        cost: [0.0; COSTS],
        costs: 0,
        need: [0.0; NEEDS],
        needs: 0,
        guess: (0, 0.0),
    }),
    Condvar::new(),
);

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("YX_PACE").as_deref() != Ok("off"))
}

static NEWS: AtomicUsize = AtomicUsize::new(0);
static HELD: AtomicUsize = AtomicUsize::new(0);
static HURRY: AtomicUsize = AtomicUsize::new(0);

pub fn commit() -> u64 {
    let n = LINE.0.lock().unwrap().commit(now());
    if NEWS.load(Acquire) > 0 {
        LINE.1.notify_all();
    }
    n
}

pub fn given(n: u64, first: f64, t: f64) {
    LINE.0.lock().unwrap().given(n, first, t);
}

pub unsafe fn ended(count: u64, cmd: Id, time: f64) {
    let wait = {
        let mut line = LINE.0.lock().unwrap();
        let (start, waited) = line.ended(count, time);
        stats::picture(start, time, waited);
        let w = NEWS.load(Acquire) > 0
            || enabled() && HURRY.load(Acquire) == 0 && line.keep(count, time).is_some();
        if !w {
            line.tell(count, time);
        }
        w
    };
    if !wait {
        return pooled(|| Cmd::tell(cmd));
    }
    HELD.store((*data_of::<Cmd>(cmd)).queue(), Relaxed);
    line_up(count, cmd);
}

pub unsafe fn other(cmd: Id) {
    if NEWS.load(Acquire) > 0 && (*data_of::<Cmd>(cmd)).queue() == HELD.load(Relaxed) {
        line_up(0, cmd);
    } else {
        pooled(|| Cmd::tell(cmd));
    }
}

unsafe fn line_up(count: u64, cmd: Id) {
    static Q: (Mutex<(VecDeque<(u64, Id)>, bool)>, Condvar) =
        (Mutex::new((VecDeque::new(), false)), Condvar::new());
    NEWS.fetch_add(1, AcqRel);
    LINE.1.notify_all();
    let mut q = Q.0.lock().unwrap();
    q.0.push_back((count, cmd));
    if !q.1 {
        q.1 = true;
        sync::thread("Metal pace", || {
            #[cfg(target_os = "linux")]
            prctl(29, 1, 0, 0, 0);
            loop {
                let (number, cmd) = {
                    let mut q = Q.0.lock().unwrap();
                    loop {
                        if let Some(x) = q.0.pop_front() {
                            break x;
                        }
                        q = Q.1.wait(q).unwrap();
                    }
                };
                if number != 0 {
                    let mut line = LINE.0.lock().unwrap();
                    let mut time = now();
                    while HURRY.load(Acquire) == 0 {
                        let Some(w) = line.keep(number, time) else {
                            break;
                        };
                        line = LINE
                            .1
                            .wait_timeout(
                                line,
                                std::time::Duration::from_secs_f64((w - time).max(0.0)),
                            )
                            .unwrap()
                            .0;
                        time = now();
                    }
                    line.tell(number, time);
                }
                pooled(|| Cmd::tell(cmd));
                NEWS.fetch_sub(1, AcqRel);
            }
        });
    }
    Q.1.notify_one();
}

pub fn hurry<R>(f: impl FnOnce() -> R) -> R {
    HURRY.fetch_add(1, AcqRel);
    if NEWS.load(Acquire) > 0 {
        drop(LINE.0.lock().unwrap());
        LINE.1.notify_all();
    }
    let r = f();
    HURRY.fetch_sub(1, AcqRel);
    r
}

#[cfg(target_os = "linux")]
extern "C" {
    fn prctl(what: i32, ...) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(
        pace: bool,
        line: usize,
        cpu: impl Fn(usize) -> f64,
        gpu: impl Fn(usize) -> f64,
    ) -> (f64, f64) {
        const N: usize = 1200;
        const HOP: f64 = 3e-5;
        let mut l = Line::default();
        let (mut end, mut told): (Vec<f64>, Vec<f64>) = (vec![], vec![]);
        let mut ends = 0;
        let mut from = 1.0;
        let mut ready = Some(1.0 + cpu(0) / 1e3);
        let mut delay = vec![];
        let mut t = 1.0;
        while end.len() < N {
            while ends < end.len() && end[ends] <= t {
                ends += 1;
                l.ended(ends as u64, end[ends - 1]);
            }
            let mut wake = f64::INFINITY;
            while told.len() < ends {
                let k = told.len() as u64 + 1;
                match if pace { l.keep(k, t) } else { None } {
                    Some(w) => {
                        wake = w.max(t + 1e-6);
                        break;
                    }
                    None => {
                        l.tell(k, t);
                        told.push(t + HOP);
                    }
                }
            }
            if let Some(c) = ready.filter(|c| *c <= t) {
                let n = l.commit(c);
                l.given(n, c + 5e-5, c + 5e-5);
                end.push(
                    end.last().copied().unwrap_or(0.0).max(c + 5e-5) + gpu(n as usize - 1) / 1e3,
                );
                delay.push((end[n as usize - 1] - from) * 1e3);
                ready = None;
                continue;
            }
            let k = end.len();
            if ready.is_none() && told.len() + line > k {
                from = f64::max(t, if k >= line { told[k - line] } else { 0.0 });
                ready = Some(from + cpu(k) / 1e3);
            }
            t = [
                ready.unwrap_or(f64::INFINITY),
                end.get(ends).copied().unwrap_or(f64::INFINITY),
                wake,
            ]
            .into_iter()
            .fold(f64::INFINITY, f64::min)
            .max(t);
        }
        let mut d = delay[N / 4..].to_vec();
        d.sort_by(f64::total_cmp);
        (
            (N - N / 4 - 1) as f64 / (end[N - 1] - end[N / 4]),
            d[d.len() / 2],
        )
    }

    fn noise(k: usize) -> f64 {
        let mut x = (k as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        x ^= x >> 29;
        x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        (x >> 40) as f64 / (1 << 23) as f64 - 1.0
    }

    fn compare(
        name: &str,
        cpu: impl Fn(usize) -> f64 + Copy,
        gpu: impl Fn(usize) -> f64 + Copy,
        slower: f64,
        delay: f64,
    ) -> bool {
        (2..=3)
            .map(|line| {
                let (a, b) = (play(false, line, cpu, gpu), play(true, line, cpu, gpu));
                let ok = b.0 > a.0 * (1.0 - slower) && b.1 < delay;
                println!(
                    "{name}, {line} in line: {:.1} -> {:.1} fps, {:.1} -> {:.1} ms{}",
                    a.0,
                    b.0,
                    a.1,
                    b.1,
                    if ok { "" } else { "  NOT GOOD ENOUGH" }
                );
                ok
            })
            .fold(true, |a, b| a & b)
    }

    #[test]
    fn just_in_time() {
        let all = [
            compare("the card is slow", |_| 3.0, |_| 10.0, 0.002, 14.0),
            compare("the processor is slow", |_| 10.0, |_| 4.0, 0.002, 14.2),
            compare("both the same", |_| 10.0, |_| 10.0, 0.01, 23.0),
            compare(
                "uneven processor",
                |k| 4.0 + 2.0 * noise(k),
                |_| 10.0,
                0.01,
                17.5,
            ),
            compare(
                "uneven card",
                |_| 3.0,
                |k| 10.0 + 2.0 * noise(k),
                0.02,
                17.5,
            ),
            compare(
                "every second picture is dear",
                |_| 3.0,
                |k| if k % 2 == 0 { 7.0 } else { 13.0 },
                0.01,
                21.0,
            ),
            compare(
                "every eighth picture is cheap",
                |_| 3.0,
                |k| if k % 8 == 0 { 7.0 } else { 13.0 },
                0.025,
                24.0,
            ),
            compare(
                "a stumble now and then",
                |k| if k % 50 == 0 { 25.0 } else { 3.0 },
                |_| 10.0,
                0.05,
                15.0,
            ),
            compare(
                "scenes change",
                |_| 3.0,
                |k| if k / 100 % 2 == 0 { 6.0 } else { 14.0 },
                0.01,
                19.0,
            ),
            compare(
                "fast",
                |k| 1.0 + 0.3 * noise(k),
                |k| 2.5 + 0.4 * noise(k + 9),
                0.02,
                5.5,
            ),
        ];
        assert!(all.iter().all(|x| *x));
    }
}
