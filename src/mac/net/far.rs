use std::sync::atomic::AtomicU64;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::mac::system::uptime;
use crate::order::Relaxed;
use crate::util::read_at;

type Addr = ([u8; 16], u16);

struct Way {
    to: Addr,
    asked: Instant,
    last: Instant,
    ms: f64,
    got: u32,
}

struct Seen {
    tied: Vec<(i32, Addr)>,
    asks: Vec<([u8; 12], Instant)>,
    near: f64,
    places: Vec<Addr>,
    ways: Vec<Way>,
    second: u64,
    packets: u32,
}

static SEEN: Mutex<Seen> = Mutex::new(Seen {
    tied: vec![],
    asks: vec![],
    near: f64::INFINITY,
    places: vec![],
    ways: vec![],
    second: 0,
    packets: 0,
});

const GAME: u32 = 200;
const NOT: u32 = 1 << 30;
const STUN: u16 = 3478;
const DNS: u16 = 53;

const SECOND: u64 = 1_000_000_000;
const PACKETS_OF_A_GAME: u32 = 5;
const LONGEST_SILENCE: u64 = 10 * SECOND;

static LAST_OF_A_GAME: AtomicU64 = AtomicU64::new(0);
static TIED: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];

unsafe fn addr(a: usize) -> Option<Addr> {
    if a == 0 {
        return None;
    }
    let port = read_at::<u16>(a + 2).to_be();
    match crate::mac::posix::net::host_family(a) {
        2 => {
            let mut b = [0; 16];
            b[12..].copy_from_slice(&read_at::<[u8; 4]>(a + 4));
            Some((b, port))
        }
        10 | 28 => Some((read_at(a + 8), port)),
        _ => None,
    }
}

unsafe fn stun(d: usize, n: usize) -> Option<(u16, [u8; 12])> {
    (n >= 20 && read_at::<u8>(d) < 64 && read_at::<[u8; 4]>(d + 4) == [0x21, 0x12, 0xa4, 0x42])
        .then(|| (read_at::<u16>(d).to_be(), read_at(d + 8)))
}

impl Seen {
    fn count(&mut self) {
        let now = uptime();
        if now - self.second > SECOND {
            (self.second, self.packets) = (now, 0);
        }
        self.packets += 1;
        if self.packets >= PACKETS_OF_A_GAME {
            LAST_OF_A_GAME.store(now, Relaxed);
        }
    }
}

pub fn only_menus() -> bool {
    static CALM: OnceLock<bool> = OnceLock::new();
    *CALM.get_or_init(|| std::env::var("YX_MENUS").as_deref() == Ok("calm"))
        && uptime().saturating_sub(LAST_OF_A_GAME.load(Relaxed)) > LONGEST_SILENCE
}

fn tied_bit(f: i32) -> Option<(&'static AtomicU64, u64)> {
    Some((TIED.get(f as usize / 64)?, 1 << (f % 64)))
}

fn is_tied(f: i32) -> bool {
    tied_bit(f).is_some_and(|(word, bit)| word.load(Relaxed) & bit != 0)
}

pub fn heard(f: i32) {
    if is_tied(f) {
        SEEN.lock().unwrap().count();
    }
}

pub unsafe fn tie(f: i32, a: usize) {
    let a = addr(a);
    if let Some((word, bit)) = tied_bit(f) {
        if a.is_some_and(|(_, port)| !matches!(port, DNS | STUN)) {
            word.fetch_or(bit, Relaxed);
        } else {
            word.fetch_and(!bit, Relaxed);
        }
    }
    let mut seen = SEEN.lock().unwrap();
    seen.tied.retain(|t| t.0 != f);
    if let Some(a) = a {
        if seen.tied.len() > 63 {
            seen.tied.remove(0);
        }
        seen.tied.push((f, a));
    }
}

pub unsafe fn sent(f: i32, a: usize, d: usize, count: usize) {
    let mut seen = SEEN.lock().unwrap();
    let Some(to) = addr(a).or_else(|| seen.tied.iter().find(|t| t.0 == f).map(|t| t.1)) else {
        return;
    };
    let now = Instant::now();
    let mut got = 0;
    if let Some((kind, id)) = stun(d, count) {
        if to.1 == STUN {
            if kind == 1 {
                if seen.asks.len() > 255 {
                    seen.asks.remove(0);
                }
                seen.asks.push((id, now));
            }
            return;
        }
        got = NOT;
    }
    if matches!(to.1, DNS | 80 | 443 | STUN) {
        return;
    }
    if let Some(w) = seen.ways.iter_mut().find(|w| w.to == to) {
        w.got |= got;
        if w.got == 0 && now - w.asked > Duration::from_millis(200)
            || w.got < NOT && w.got > 0 && now - w.last > Duration::from_secs(10)
        {
            (w.asked, w.last, w.got) = (now, now, 0);
        }
        return;
    }
    if seen.ways.len() > 15 {
        seen.ways.remove(0);
    }
    seen.ways.push(Way {
        to,
        asked: now,
        last: now,
        ms: 0.0,
        got,
    });
}

pub unsafe fn got(a: usize, d: usize, count: usize) {
    let now = Instant::now();
    let Some(from) = addr(a) else { return };
    let mut seen = SEEN.lock().unwrap();
    let ms = |t: Instant| (now - t).as_secs_f64() * 1e3;
    if let Some((kind, id)) = stun(d, count) {
        if let (0x101, Some(i)) = (kind, seen.asks.iter().position(|x| x.0 == id)) {
            let time = ms(seen.asks.swap_remove(i).1);
            seen.near = seen.near.min(time);
            if !seen.places.contains(&from) {
                seen.places.push(from);
            }
        }
        return;
    }
    if from.1 != DNS {
        seen.count();
    }
    let Some(w) = seen.ways.iter_mut().find(|w| w.to == from) else {
        return;
    };
    w.last = now;
    if w.got == 0 {
        w.ms = ms(w.asked);
    }
    w.got += 1;
    if w.got != GAME {
        return;
    }
    let (ms, near, places) = (w.ms, seen.near, seen.places.len());
    drop(seen);
    if places == 0 {
        eprintln!("yx: this game server answers after {ms:.0} ms");
        return;
    }
    eprintln!(
        "yx: this game server answers after {ms:.0} ms, the nearest of {places} Roblox locations \
         after {near:.0} ms"
    );
    super::near::measured(ms, near);
}
