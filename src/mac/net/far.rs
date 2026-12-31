use std::sync::Mutex;
use std::time::{Duration, Instant};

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
}

static SEEN: Mutex<Seen> = Mutex::new(Seen {
    tied: vec![],
    asks: vec![],
    near: f64::INFINITY,
    places: vec![],
    ways: vec![],
});

const GAME: u32 = 200;
const NOT: u32 = 1 << 30;
const STUN: u16 = 3478;

unsafe fn addr(a: usize) -> Option<Addr> {
    if a == 0 {
        return None;
    }
    let port = read_at::<u16>(a + 2).to_be();
    match read_at::<u16>(a) {
        2 => {
            let mut b = [0; 16];
            b[12..].copy_from_slice(&read_at::<[u8; 4]>(a + 4));
            Some((b, port))
        }
        10 => Some((read_at(a + 8), port)),
        _ => None,
    }
}

unsafe fn stun(d: usize, n: usize) -> Option<(u16, [u8; 12])> {
    (n >= 20 && read_at::<u8>(d) < 64 && read_at::<[u8; 4]>(d + 4) == [0x21, 0x12, 0xa4, 0x42])
        .then(|| (read_at::<u16>(d).to_be(), read_at(d + 8)))
}

pub unsafe fn tie(f: i32, a: usize) {
    let a = addr(a);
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
    if matches!(to.1, 53 | 80 | 443 | STUN) {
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
    if ms >= 60.0 && ms >= near + 25.0 {
        crate::mac::misc::tell(
            "This server is far away",
            &format!(
                "It answers after {ms:.0} ms, your nearest Roblox location after {near:.0} ms. \
                 Roblox picks the server; the game's page on roblox.com lists others under \
                 Servers."
            ),
        );
    }
}
