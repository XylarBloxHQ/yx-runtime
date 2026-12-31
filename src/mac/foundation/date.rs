use std::cell::{Cell, UnsafeCell};
use std::sync::Arc;

use super::*;

pub fn days(y: i64, m: i64, d: i64) -> i64 {
    let (y, m) = (y + (m - 1).div_euclid(12), (m - 1).rem_euclid(12) + 1);
    let y = if m <= 2 { y - 1 } else { y };
    let e = y.div_euclid(400);
    let o = y - e * 400;
    let n = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    e * 146097 + o * 365 + o / 4 - o / 100 + n - 719468
}

pub fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let e = z.div_euclid(146097);
    let d = z - e * 146097;
    let o = (d - d / 1460 + d / 36524 - d / 146096) / 365;
    let n = d - (365 * o + o / 4 - o / 100);
    let m = (5 * n + 2) / 153;
    let (day, m) = (
        n - (153 * m + 2) / 5 + 1,
        if m < 10 { m + 3 } else { m - 9 },
    );
    (o + e * 400 + (m <= 2) as i64, m, day)
}

fn month_days(y: i64, m: i64) -> i64 {
    days(y, m + 1, 1) - days(y, m, 1)
}

#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub nanos: i64,
    pub weekday: i64,
    pub year_day: i64,
    pub off: i64,
}

pub fn clock(time: f64, zone: &Zone) -> Clock {
    let u = time + EPOCH_2001;
    let mut w = u.floor();
    let mut ns = ((u - w) * 1e9).round() as i64;
    if ns >= 1_000_000_000 {
        w += 1.0;
        ns = 0;
    }
    let w = w.clamp(-1e15, 1e15) as i64;
    let off = zone.offset_at(w).0;
    let l = w + off;
    let day = l.div_euclid(86400);
    let result = l.rem_euclid(86400);
    let (y, mo, d) = civil(day);
    Clock {
        year: y,
        month: mo,
        day: d,
        hour: result / 3600,
        minute: result / 60 % 60,
        second: result % 60,
        nanos: ns,
        weekday: (day + 4).rem_euclid(7),
        year_day: day - days(y, 1, 1) + 1,
        off,
    }
}

pub fn unclock(y: i64, mo: i64, d: i64, sec: i64, zone: &Zone) -> f64 {
    let l = days(y, mo, 1) * 86400 + (d - 1) * 86400 + sec;
    let a = l - zone.offset_at(l - zone.offset_at(l - 86400).0).0;
    let b = l - zone.offset_at(l - 86400).0;
    (if zone.offset_at(b).0 == l - b {
        b
    } else if zone.offset_at(a).0 == l - a {
        a
    } else {
        b
    }) as f64
        - EPOCH_2001
}

#[derive(Default)]
pub struct Zone {
    pub name: String,
    times: Vec<i64>,
    kinds: Vec<u8>,
    types: Vec<(i64, bool, String)>,
    rule: Option<Rule>,
}

struct Rule {
    std: (i64, String),
    dst: Option<(i64, String, [i64; 4], [i64; 4])>,
}

fn rule(text: &str) -> Option<Rule> {
    fn name(s: &mut &str) -> String {
        if let Some(rest) = s.strip_prefix('<') {
            let (n, r) = rest.split_once('>').unwrap_or((rest, ""));
            *s = r;
            return n.into();
        }
        let i = s
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(s.len());
        let n = s[..i].to_string();
        *s = &s[i..];
        n
    }

    fn time(s: &mut &str) -> Option<i64> {
        let i = s
            .find(|c: char| !(c.is_ascii_digit() || ":+-".contains(c)))
            .unwrap_or(s.len());
        let t = &s[..i];
        *s = &s[i..];
        if t.is_empty() {
            return None;
        }
        let neg = t.starts_with('-');
        let mut value = 0;
        let mut f = 3600;
        for p in t.trim_start_matches(['+', '-']).split(':') {
            value += p.parse::<i64>().ok()? * f;
            f /= 60;
        }
        Some(if neg { -value } else { value })
    }

    fn day(s: &str) -> Option<[i64; 4]> {
        let (d, t) = s.split_once('/').unwrap_or((s, "2"));
        let t = time(&mut &*t)?;
        if let Some(m) = d.strip_prefix('M') {
            let v: Vec<i64> = m.split('.').filter_map(|x| x.parse().ok()).collect();
            return (v.len() == 3).then(|| [v[0], v[1], v[2], t]);
        }
        Some(match d.strip_prefix('J') {
            Some(n) => [-1, n.parse().ok()?, 0, t],
            None => [-2, d.parse().ok()?, 0, t],
        })
    }
    let mut s = text;
    let n = name(&mut s);
    let o = -time(&mut s)?;
    if s.is_empty() {
        return Some(Rule {
            std: (o, n),
            dst: None,
        });
    }
    let dn = name(&mut s);
    let d = if s.starts_with(',') {
        o + 3600
    } else {
        -time(&mut s)?
    };
    let mut rest = s.trim_start_matches(',').split(',');
    Some(Rule {
        std: (o, n),
        dst: Some((d, dn, day(rest.next()?)?, day(rest.next()?)?)),
    })
}

fn rule_day(r: &[i64; 4], y: i64) -> i64 {
    let d = match r[0] {
        -1 => days(y, 1, 1) + r[1] - 1 + (r[1] >= 60 && month_days(y, 2) == 29) as i64,
        -2 => days(y, 1, 1) + r[1],
        m => {
            let f = days(y, m, 1);
            let w = (f + 4).rem_euclid(7);
            let mut d = f + (r[2] - w).rem_euclid(7) + (r[1] - 1) * 7;
            if d >= f + month_days(y, m) {
                d -= 7;
            }
            d
        }
    };
    d * 86400 + r[3]
}

impl Zone {
    pub fn fixed(off: i64, name: &str) -> Zone {
        Zone {
            name: name.into(),
            types: vec![(off, false, name.into())],
            ..Default::default()
        }
    }

    fn read(name: &str, bytes: &[u8]) -> Option<Zone> {
        let n = |b: &[u8], i: usize| -> usize {
            u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as usize
        };
        if bytes.len() < 44 || &bytes[..4] != b"TZif" {
            return None;
        }
        let size = |data: &[u8], w: usize| {
            let c: Vec<usize> = (0..6).map(|i| n(data, 20 + i * 4)).collect();
            (
                44 + c[3] * w + c[3] + c[4] * 6 + c[5] + c[2] * (w + 4) + c[1] + c[0],
                c,
            )
        };
        let (skip, _) = size(bytes, 4);
        let (data, w) = if bytes[4] >= b'2' {
            (bytes.get(skip..)?, 8)
        } else {
            (bytes, 4)
        };
        if data.len() < 44 {
            return None;
        }
        let (end, c) = size(data, w);
        if data.len() < end {
            return None;
        }
        let mut place = 44;
        let times = (0..c[3])
            .map(|i| {
                if w == 8 {
                    i64::from_be_bytes(data[place + i * 8..place + i * 8 + 8].try_into().unwrap())
                } else {
                    n(data, place + i * 4) as i32 as i64
                }
            })
            .collect();
        place += c[3] * w;
        let kinds = data[place..place + c[3]].to_vec();
        place += c[3];
        let names = &data[place + c[4] * 6..place + c[4] * 6 + c[5]];
        let types: Vec<_> = (0..c[4])
            .map(|i| {
                let q = place + i * 6;
                (
                    n(data, q) as i32 as i64,
                    data[q + 4] != 0,
                    names
                        .get(data[q + 5] as usize..)
                        .map_or(String::new(), |s| {
                            String::from_utf8_lossy(s.split(|c| *c == 0).next().unwrap()).into()
                        }),
                )
            })
            .collect();
        if types.is_empty() || kinds.iter().any(|k| *k as usize >= types.len()) {
            return None;
        }
        Some(Zone {
            name: name.into(),
            times,
            kinds,
            types,
            rule: if w == 8 {
                rule(String::from_utf8_lossy(&data[end..]).trim())
            } else {
                None
            },
        })
    }

    pub fn named(name: &str) -> Option<Arc<Zone>> {
        static T: Mutex<Option<HashMap<String, Arc<Zone>>>> = Mutex::new(None);
        let mut t = T.lock().unwrap();
        let map = t.get_or_insert_default();
        if let Some(z) = map.get(name) {
            return Some(z.clone());
        }
        let zone = if name == "UTC" || name == "GMT" {
            Zone::fixed(0, "GMT")
        } else if let Some(out) = name.strip_prefix("GMT").or(name.strip_prefix("UTC")) {
            let s = if out.starts_with('-') { -1 } else { 1 };
            let d: String = out.chars().filter(|c| c.is_ascii_digit()).collect();
            let value: i64 = d.parse().ok()?;
            let (h, m) = if d.len() > 2 {
                (value / 100, value % 100)
            } else {
                (value, 0)
            };
            Zone::fixed(s * (h * 3600 + m * 60), name)
        } else if name.contains("..") || name.starts_with('/') || name.is_empty() {
            return None;
        } else {
            Zone::read(
                name,
                &std::fs::read(format!("/usr/share/zoneinfo/{name}")).ok()?,
            )?
        };
        let z = Arc::new(zone);
        map.insert(name.into(), z.clone());
        Some(z)
    }

    pub fn local() -> Arc<Zone> {
        static L: OnceLock<Arc<Zone>> = OnceLock::new();
        L.get_or_init(|| {
            if let Some(zone) = std::env::var("TZ")
                .ok()
                .and_then(|n| Zone::named(n.trim_start_matches(':')))
            {
                return zone;
            }
            let link = std::fs::canonicalize("/etc/localtime")
                .ok()
                .and_then(|path| {
                    path.to_str()
                        .and_then(|p| p.split_once("zoneinfo/"))
                        .map(|p| p.1.to_string())
                });
            let link = link.or_else(|| {
                std::fs::read_to_string("/etc/timezone")
                    .ok()
                    .map(|t| t.trim().to_string())
            });
            if let Some(z) = link.as_deref().and_then(Zone::named) {
                return z;
            }
            std::fs::read("/etc/localtime")
                .ok()
                .and_then(|b| Zone::read("GMT", &b))
                .map_or_else(|| Zone::named("GMT").unwrap(), Arc::new)
        })
        .clone()
    }

    pub fn offset_at(&self, t: i64) -> (i64, bool, &str) {
        let i = self.times.partition_point(|x| *x <= t);
        if i == self.times.len() {
            if let Some(rule) = &self.rule {
                let Some((o, name, a, b)) = &rule.dst else {
                    return (rule.std.0, false, &rule.std.1);
                };
                let y = civil((t + rule.std.0).div_euclid(86400)).0;
                let (a, b) = (rule_day(a, y) - rule.std.0, rule_day(b, y) - o);
                let summer = if a < b {
                    t >= a && t < b
                } else {
                    t >= a || t < b
                };
                return if summer {
                    (*o, true, name)
                } else {
                    (rule.std.0, false, &rule.std.1)
                };
            }
        }
        let index = if i > 0 {
            self.kinds[i - 1] as usize
        } else {
            self.types.iter().position(|t| !t.1).unwrap_or(0)
        };
        let t = &self.types[index];
        (t.0, t.1, &t.2)
    }
}

#[derive(Default)]
pub struct Moment(Cell<f64>);

pub fn date(t: f64) -> Id {
    unsafe { auto(put(create(cls!("NSDate")), t)) }
}

unsafe fn put(o: Id, t: f64) -> Id {
    ivars::<Moment>(o).0.set(t);
    o
}

pub unsafe fn time_of(object: Id) -> f64 {
    if object == 0 {
        0.0
    } else {
        msg!(object, "timeIntervalSinceReferenceDate", () -> f64)
    }
}

const PAST: f64 = -63_114_076_800.0;
const FUTURE: f64 = 63_113_904_000.0;

#[derive(Default)]
pub struct ZoneVars(UnsafeCell<Option<Arc<Zone>>>);

fn zone_object(zone: Arc<Zone>) -> Id {
    unsafe {
        let o = create(cls!("NSTimeZone"));
        *ivars::<ZoneVars>(o).0.get() = Some(zone);
        auto(o)
    }
}

unsafe fn zone(object: Id) -> Arc<Zone> {
    try_ivars::<ZoneVars>(object)
        .and_then(|z| (*z.0.get()).clone())
        .unwrap_or_else(Zone::local)
}

fn iso(time: f64) -> String {
    let c = clock(time, &Zone::fixed(0, "GMT"));
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} +0000",
        c.year, c.month, c.day, c.hour, c.minute, c.second
    )
}

crate::classes! {
    class NSDate: NSObject [Moment] {
        + "date" "@@:"
        fn(me: Id, s: Sel) -> Id {
            auto(put(create(me), absolute_now()))
        }

        + "now" "@@:"
        fn(me: Id, s: Sel) -> Id {
            auto(put(create(me), absolute_now()))
        }

        + "dateWithTimeIntervalSinceNow:" "@@:d"
        fn(me: Id, s: Sel, t: f64) -> Id {
            auto(put(create(me), absolute_now() + t))
        }

        + "dateWithTimeIntervalSince1970:" "@@:d"
        fn(me: Id, s: Sel, t: f64) -> Id {
            auto(put(create(me), t - EPOCH_2001))
        }

        + "dateWithTimeIntervalSinceReferenceDate:" "@@:d"
        fn(me: Id, s: Sel, t: f64) -> Id {
            auto(put(create(me), t))
        }

        + "dateWithTimeInterval:sinceDate:" "@@:d@"
        fn(me: Id, s: Sel, t: f64, d: Id) -> Id {
            auto(put(create(me), time_of(d) + t))
        }

        + "distantPast" "@@:"
        fn(me: Id, s: Sel) -> Id {
            date(PAST)
        }

        + "distantFuture" "@@:"
        fn(me: Id, s: Sel) -> Id {
            date(FUTURE)
        }

        + "timeIntervalSinceReferenceDate" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            absolute_now()
        }

        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            put(me, absolute_now())
        }

        - "initWithTimeIntervalSinceNow:" "@@:d"
        fn(me: Id, s: Sel, t: f64) -> Id {
            put(me, absolute_now() + t)
        }

        - "initWithTimeIntervalSince1970:" "@@:d"
        fn(me: Id, s: Sel, t: f64) -> Id {
            put(me, t - EPOCH_2001)
        }

        - "initWithTimeIntervalSinceReferenceDate:" "@@:d"
        fn(me: Id, s: Sel, t: f64) -> Id {
            put(me, t)
        }

        - "initWithTimeInterval:sinceDate:" "@@:d@"
        fn(me: Id, s: Sel, t: f64, d: Id) -> Id {
            put(me, time_of(d) + t)
        }

        - "timeIntervalSinceReferenceDate" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            ivars::<Moment>(me).0.get()
        }

        - "timeIntervalSince1970" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            time_of(me) + EPOCH_2001
        }

        - "timeIntervalSinceNow" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            time_of(me) - absolute_now()
        }

        - "timeIntervalSinceDate:" "d@:@"
        fn(me: Id, s: Sel, d: Id) -> f64 {
            time_of(me) - time_of(d)
        }

        - "dateByAddingTimeInterval:" "@@:d"
        fn(me: Id, s: Sel, t: f64) -> Id {
            date(time_of(me) + t)
        }

        - "addTimeInterval:" "@@:d"
        fn(me: Id, s: Sel, t: f64) -> Id {
            date(time_of(me) + t)
        }

        - "compare:" "q@:@"
        fn(me: Id, s: Sel, d: Id) -> isize {
            time_of(me)
                .partial_cmp(&time_of(d))
                .map_or(0, |o| o as isize)
        }

        - "earlierDate:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            if time_of(d) < time_of(me) {
                d
            } else {
                me
            }
        }

        - "laterDate:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            if time_of(d) > time_of(me) {
                d
            } else {
                me
            }
        }

        - "isEqualToDate:" "c@:@"
        fn(me: Id, s: Sel, d: Id) -> bool {
            d != 0 && time_of(d) == time_of(me)
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, d: Id) -> bool {
            me == d || is!(d, "NSDate") && time_of(d) == time_of(me)
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            hash_num(Num::D(time_of(me)))
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&iso(time_of(me)))
        }

        - "descriptionWithLocale:" "@@:@"
        fn(me: Id, s: Sel, l: Id) -> Id {
            string(&show(
                time_of(me),
                "EEEE, MMMM d, y 'at' h:mm:ss a zzzz",
                &Zone::local(),
            ))
        }

        - "encodeWithCoder:" "v@:@"
        fn(me: Id, s: Sel, c: Id) {
            msg!(
                c,
                "encodeDouble:forKey:",
                (f64, Id) -> (),
                time_of(me),
                cfstr("NS.time")
            )
        }

        - "initWithCoder:" "@@:@"
        fn(me: Id, s: Sel, c: Id) -> Id {
            put(
                me,
                msg!(c, "decodeDoubleForKey:", (Id) -> f64, cfstr("NS.time")),
            )
        }

        + "supportsSecureCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }
    }

    class NSTimeZone: NSObject [ZoneVars] {
        + "localTimeZone" "@@:"
        fn(me: Id, s: Sel) -> Id {
            zone_object(Zone::local())
        }

        + "systemTimeZone" "@@:"
        fn(me: Id, s: Sel) -> Id {
            zone_object(Zone::local())
        }

        + "defaultTimeZone" "@@:"
        fn(me: Id, s: Sel) -> Id {
            zone_object(Zone::local())
        }

        + "resetSystemTimeZone" "v@:"
        fn(me: Id, s: Sel) {}

        + "timeZoneWithName:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            Zone::named(&text(n)).map_or(0, zone_object)
        }

        + "timeZoneWithAbbreviation:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            Zone::named(match &*text(n) {
                "PST" | "PDT" => "America/Los_Angeles",
                "EST" | "EDT" => "America/New_York",
                "CST" | "CDT" => "America/Chicago",
                "MST" | "MDT" => "America/Denver",
                "CET" | "CEST" => "Europe/Paris",
                "BST" => "Europe/London",
                "JST" => "Asia/Tokyo",
                "IST" => "Asia/Kolkata",
                "MSK" => "Europe/Moscow",
                n if n.starts_with("UTC") || n.starts_with("GMT") => n,
                _ => return 0,
            })
            .map_or(0, zone_object)
        }

        + "timeZoneForSecondsFromGMT:" "@@:q"
        fn(me: Id, s: Sel, o: i64) -> Id {
            let a = o.abs() / 60;
            zone_object(Arc::new(Zone::fixed(
                o,
                &if o == 0 {
                    "GMT".into()
                } else {
                    format!(
                        "GMT{}{:02}{:02}",
                        if o < 0 { '-' } else { '+' },
                        a / 60,
                        a % 60
                    )
                },
            )))
        }

        - "initWithName:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            match Zone::named(&text(n)) {
                Some(zone) => {
                    *ivars::<ZoneVars>(me).0.get() = Some(zone);
                    me
                }
                None => {
                    objc_release(me);
                    0
                }
            }
        }

        - "name" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&zone(me).name)
        }

        - "abbreviation" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&abbreviation(&zone(me), absolute_now()))
        }

        - "abbreviationForDate:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            string(&abbreviation(&zone(me), time_of(d)))
        }

        - "secondsFromGMT" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            zone(me).offset_at((absolute_now() + EPOCH_2001) as i64).0
        }

        - "secondsFromGMTForDate:" "q@:@"
        fn(me: Id, s: Sel, d: Id) -> i64 {
            zone(me).offset_at((time_of(d) + EPOCH_2001).floor() as i64).0
        }

        - "isDaylightSavingTime" "c@:"
        fn(me: Id, s: Sel) -> bool {
            zone(me).offset_at((absolute_now() + EPOCH_2001) as i64).1
        }

        - "isDaylightSavingTimeForDate:" "c@:@"
        fn(me: Id, s: Sel, d: Id) -> bool {
            zone(me).offset_at((time_of(d) + EPOCH_2001).floor() as i64).1
        }

        - "isEqualToTimeZone:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            zone(me).name == zone(o).name
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            is!(o, "NSTimeZone") && zone(me).name == zone(o).name
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            hash(string(&zone(me).name))
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let z = zone(me);
            let (o, _, n) = z.offset_at((absolute_now() + EPOCH_2001) as i64);
            string(&format!("{} ({n}) offset {o}", z.name))
        }
    }
}

fn abbreviation(zone: &Zone, time: f64) -> String {
    let (o, _, name) = zone.offset_at((time + EPOCH_2001).floor() as i64);
    if name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        name.into()
    } else {
        gmt(o, false)
    }
}

fn gmt(o: i64, long: bool) -> String {
    let a = o.abs() / 60;
    let letter = if o < 0 { '-' } else { '+' };
    if o == 0 {
        "GMT".into()
    } else if long {
        format!("GMT{letter}{:02}:{:02}", a / 60, a % 60)
    } else if a % 60 == 0 {
        format!("GMT{letter}{}", a / 60)
    } else {
        format!("GMT{letter}{}:{:02}", a / 60, a % 60)
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

fn fields(path: &str) -> Vec<(char, usize, String)> {
    let letter: Vec<char> = path.chars().collect();
    let mut list: Vec<(char, usize, String)> = vec![];
    let mut i = 0;
    let text = |v: &mut Vec<(char, usize, String)>, t: char| match v.last_mut() {
        Some(l) if l.1 == 0 => l.2.push(t),
        _ => v.push((' ', 0, t.into())),
    };
    while i < letter.len() {
        if letter[i] == '\'' {
            if letter.get(i + 1) == Some(&'\'') {
                text(&mut list, '\'');
                i += 2;
                continue;
            }
            i += 1;
            while i < letter.len() {
                if letter[i] == '\'' {
                    if letter.get(i + 1) == Some(&'\'') {
                        text(&mut list, '\'');
                        i += 2;
                        continue;
                    }
                    break;
                }
                text(&mut list, letter[i]);
                i += 1;
            }
            i += 1;
        } else if letter[i].is_ascii_alphabetic() {
            let s = i;
            while i < letter.len() && letter[i] == letter[s] {
                i += 1;
            }
            list.push((letter[s], i - s, String::new()));
        } else {
            text(&mut list, letter[i]);
            i += 1;
        }
    }
    list
}

fn iso_week(clock: &Clock) -> (i64, i64) {
    let wd = (clock.weekday + 6) % 7;
    let w = (clock.year_day - 1 - wd + 10) / 7;
    if w < 1 {
        let y = clock.year - 1;
        let l = days(y + 1, 1, 1) - days(y, 1, 1);
        (y, (clock.year_day - 1 + l - wd + 10) / 7)
    } else if w == 53
        && days(clock.year, 12, 31) - days(clock.year, 1, 1) + 1 - clock.year_day < 3 - wd
    {
        (clock.year + 1, 1)
    } else {
        (clock.year, w)
    }
}

pub fn show(time: f64, path: &str, zone: &Zone) -> String {
    let c = clock(time, zone);
    let mut out = String::new();
    let num = |v: i64, n: usize| format!("{v:0n$}");
    let word = |w: &str, n: usize| {
        if n <= 3 {
            w[..3].to_string()
        } else if n == 5 {
            w[..1].into()
        } else {
            w.to_string()
        }
    };
    for (letter, count, t0) in fields(path) {
        if count == 0 {
            out += &t0;
            continue;
        }
        out += &match letter {
            'y' | 'u' => {
                if count == 2 {
                    num(c.year.rem_euclid(100), 2)
                } else {
                    num(c.year, count)
                }
            }
            'Y' => {
                let y = iso_week(&c).0;
                if count == 2 {
                    num(y.rem_euclid(100), 2)
                } else {
                    num(y, count)
                }
            }
            'M' | 'L' => {
                if count <= 2 {
                    num(c.month, count)
                } else {
                    word(MONTHS[c.month as usize - 1], count)
                }
            }
            'd' => num(c.day, count),
            'D' => num(c.year_day, count),
            'E' => word(DAYS[c.weekday as usize], count),
            'e' | 'c' => {
                if count <= 2 {
                    num(c.weekday + 1, count)
                } else {
                    word(DAYS[c.weekday as usize], count)
                }
            }
            'w' => num(iso_week(&c).1, count),
            'a' => {
                if c.hour < 12 {
                    "AM".into()
                } else {
                    "PM".into()
                }
            }
            'H' => num(c.hour, count),
            'h' => num((c.hour + 11) % 12 + 1, count),
            'K' => num(c.hour % 12, count),
            'k' => num(if c.hour == 0 { 24 } else { c.hour }, count),
            'm' => num(c.minute, count),
            's' => num(c.second, count),
            'S' => {
                let mut text = format!("{:09}", c.nanos);
                while text.len() < count {
                    text.push('0');
                }
                text[..count].into()
            }
            'A' => num(
                (c.hour * 3600 + c.minute * 60 + c.second) * 1000 + c.nanos / 1_000_000,
                count,
            ),
            'G' => {
                if c.year > 0 {
                    "AD".into()
                } else {
                    "BC".into()
                }
            }
            'Q' | 'q' => {
                if count < 3 {
                    num((c.month + 2) / 3, count)
                } else {
                    format!("Q{}", (c.month + 2) / 3)
                }
            }
            'Z' | 'x' | 'X' => {
                let a = c.off.abs() / 60;
                let s = if c.off < 0 { '-' } else { '+' };
                if c.off == 0 && (letter == 'X' || letter == 'Z' && count == 5) {
                    "Z".into()
                } else if letter == 'Z' && count == 4 {
                    gmt(c.off, true)
                } else if count == 1 && letter != 'Z' && a % 60 == 0 {
                    format!("{s}{:02}", a / 60)
                } else if count == 3 && letter != 'Z' || count == 5 {
                    format!("{s}{:02}:{:02}", a / 60, a % 60)
                } else {
                    format!("{s}{:02}{:02}", a / 60, a % 60)
                }
            }
            'z' => {
                if count < 4 {
                    abbreviation(zone, time)
                } else {
                    gmt(c.off, true)
                }
            }
            'V' | 'v' | 'O' => zone.name.clone(),
            _ => String::new(),
        };
    }
    out
}

pub fn parse(text: &str, path: &str, zone: &Zone, lenient: bool) -> Option<(f64, usize)> {
    let letter: Vec<char> = text.chars().collect();
    let mut i = 0;
    let (mut y, mut mo, mut d, mut h, mut mi, mut sec, mut ns, mut pm, mut off, mut yd) = (
        2000i64, 1i64, 1i64, 0i64, 0i64, 0i64, 0f64, None, None, None,
    );
    let f = fields(path);
    let digits = |i: &mut usize, max: usize| -> Option<i64> {
        if lenient {
            while letter.get(*i) == Some(&' ') {
                *i += 1;
            }
        }
        let st = *i;
        while *i < letter.len() && *i - st < max && letter[*i].is_ascii_digit() {
            *i += 1;
        }
        letter[st..*i].iter().collect::<String>().parse().ok()
    };
    let names = |i: &mut usize, lines: &[&str], n: usize| -> Option<i64> {
        let rest: String = letter[*i..].iter().collect::<String>().to_lowercase();
        for (k, w) in lines.iter().enumerate() {
            let w = w.to_lowercase();
            if n != 3 && rest.starts_with(&w) || n == 3 && rest.starts_with(&w[..3]) {
                *i += if n == 3 { 3 } else { w.len() };
                return Some(k as i64);
            }
        }
        None
    };
    for (x, (k, n, t)) in f.iter().enumerate() {
        let tight = f
            .get(x + 1)
            .is_some_and(|q| q.1 > 0 && "yMdHhmsSDkK".contains(q.0) && !(q.0 == 'M' && q.1 > 2));
        let max = |w: usize| if tight { *n } else { w };
        match k {
            _ if *n == 0 => {
                for t in t.chars() {
                    if t.is_whitespace() {
                        while letter.get(i).is_some_and(|c| c.is_whitespace()) {
                            i += 1;
                        }
                    } else if letter.get(i).is_some_and(|c| c.eq_ignore_ascii_case(&t)) {
                        i += 1;
                    } else if !lenient || !t.is_ascii_punctuation() {
                        return None;
                    }
                }
            }
            'y' | 'u' | 'Y' => {
                let neg = letter.get(i) == Some(&'-') && {
                    i += 1;
                    true
                };
                let st = i;
                y = digits(&mut i, max(9))?;
                if *n == 2 && i - st <= 2 {
                    let now = clock(absolute_now(), zone).year;
                    y += (now - 80) / 100 * 100;
                    if y < now - 80 {
                        y += 100;
                    }
                }
                if neg {
                    y = -y;
                }
            }
            'M' | 'L' => {
                mo = if *n <= 2 {
                    digits(&mut i, max(2))?
                } else {
                    names(&mut i, &MONTHS, *n)? + 1
                }
            }
            'd' => d = digits(&mut i, max(2))?,
            'D' => yd = Some(digits(&mut i, max(3))?),
            'E' | 'e' | 'c' => {
                names(&mut i, &DAYS, if *n <= 3 { 3 } else { *n })?;
            }
            'H' | 'k' => {
                h = digits(&mut i, max(2))?;
                if *k == 'k' {
                    h %= 24;
                }
            }
            'h' | 'K' => h = digits(&mut i, max(2))? % 12,
            'm' => mi = digits(&mut i, max(2))?,
            's' => sec = digits(&mut i, max(2))?,
            'S' => {
                let st = i;
                let v = digits(&mut i, max(9))?;
                ns = v as f64 / 10f64.powi((i - st) as i32);
            }
            'a' => pm = Some(names(&mut i, &["am", "pm"], 0)? == 1),
            'z' | 'Z' | 'x' | 'X' | 'V' | 'v' | 'O' => {
                if letter.get(i) == Some(&'Z') {
                    i += 1;
                    off = Some(0);
                    continue;
                }
                let st = i;
                while i < letter.len()
                    && (letter[i].is_ascii_alphabetic() || letter[i] == '/' || letter[i] == '_')
                {
                    i += 1;
                }
                let w: String = letter[st..i].iter().collect();
                if matches!(letter.get(i), Some('+' | '-')) && matches!(&*w, "" | "GMT" | "UTC") {
                    let s = if letter[i] == '-' { -1 } else { 1 };
                    i += 1;
                    let st = i;
                    let mut value = String::new();
                    while i < letter.len()
                        && value.len() < 4
                        && (letter[i].is_ascii_digit() || letter[i] == ':' && i > st)
                    {
                        if letter[i] != ':' {
                            value.push(letter[i]);
                        }
                        i += 1;
                    }
                    let v: i64 = if value.len() <= 2 {
                        value.parse::<i64>().ok()? * 100
                    } else {
                        value.parse().ok()?
                    };
                    off = Some(s * (v / 100 * 3600 + v % 100 * 60));
                } else {
                    off = Some(match &*w {
                        "GMT" | "UTC" => 0,
                        "EST" => -18000,
                        "EDT" => -14400,
                        "CST" => -21600,
                        "CDT" => -18000,
                        "MST" => -25200,
                        "MDT" => -21600,
                        "PST" => -28800,
                        "PDT" => -25200,
                        "CET" => 3600,
                        "CEST" => 7200,
                        "BST" => 3600,
                        _ => return None,
                    });
                }
            }
            _ => {}
        }
    }
    if let Some(p) = pm {
        h = h % 12 + if p { 12 } else { 0 };
    }
    if !lenient
        && (!(1..=12).contains(&mo)
            || d < 1
            || d > month_days(y, mo)
            || h > 23
            || mi > 59
            || sec > 60)
    {
        return None;
    }
    if let Some(n) = yd {
        mo = 1;
        d = n;
    }
    let s = h * 3600 + mi * 60 + sec;
    let time = match off {
        Some(o) => (days(y, mo, 1) + d - 1) as f64 * 86400.0 + (s - o) as f64 - EPOCH_2001,
        None => unclock(y, mo, d, s, zone),
    };
    Some((time + ns, i))
}

const ERA: usize = 2;
const YEAR: usize = 4;
const MONTH: usize = 8;
const DAY: usize = 16;
const HOUR: usize = 32;
const MINUTE: usize = 64;
const SECOND: usize = 128;
const WEEKDAY: usize = 512;
const ORDINAL: usize = 1024;
const QUARTER: usize = 2048;
const WEEK_MONTH: usize = 4096;
const WEEK: usize = 8192;
const WEEK_YEAR: usize = 16384;
const NANO: usize = 32768;
const NO_PART: i64 = i64::MAX;
const UNITS: [usize; 14] = [
    ERA, YEAR, MONTH, DAY, HOUR, MINUTE, SECOND, WEEKDAY, ORDINAL, QUARTER, WEEK_MONTH, WEEK,
    WEEK_YEAR, NANO,
];

pub struct Parts {
    values: [Cell<i64>; 14],
    cal: Cell<Id>,
    zone: Cell<Id>,
}

impl Default for Parts {
    fn default() -> Self {
        Parts {
            values: [const { Cell::new(NO_PART) }; 14],
            cal: Cell::new(0),
            zone: Cell::new(0),
        }
    }
}

impl Drop for Parts {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.cal.get());
            objc_release(self.zone.get());
        }
    }
}

fn slot(u: usize) -> usize {
    UNITS.iter().position(|x| *x == u).unwrap_or(0)
}

impl Parts {
    fn get(&self, u: usize) -> Option<i64> {
        let v = self.values[slot(u)].get();
        (v != NO_PART).then_some(v)
    }

    fn set(&self, u: usize, v: i64) {
        self.values[slot(u)].set(v)
    }
}

#[derive(Default)]
pub struct CalVars {
    zone: UnsafeCell<Option<Arc<Zone>>>,
    first: Cell<i64>,
}

unsafe fn cal_zone(c: Id) -> Arc<Zone> {
    try_ivars::<CalVars>(c)
        .and_then(|c| (*c.zone.get()).clone())
        .unwrap_or_else(Zone::local)
}

fn part(clock: &Clock, u: usize, first: i64) -> i64 {
    match u {
        ERA => 1,
        YEAR => clock.year,
        MONTH => clock.month,
        DAY => clock.day,
        HOUR => clock.hour,
        MINUTE => clock.minute,
        SECOND => clock.second,
        WEEKDAY => clock.weekday + 1,
        ORDINAL => (clock.day - 1) / 7 + 1,
        QUARTER => (clock.month + 2) / 3,
        WEEK_MONTH => {
            (clock.day - 1 + (clock.weekday - (clock.day - 1) - (first - 1)).rem_euclid(7)) / 7 + 1
        }
        WEEK => {
            (clock.year_day - 1
                + (clock.weekday - (clock.year_day - 1) - (first - 1)).rem_euclid(7))
                / 7
                + 1
        }
        WEEK_YEAR => clock.year,
        NANO => clock.nanos,
        _ => 0,
    }
}

unsafe fn from_parts(parts: &Parts, zone: &Zone) -> f64 {
    let g = |u, d| parts.get(u).unwrap_or(d);
    let sec = g(HOUR, 0) * 3600 + g(MINUTE, 0) * 60 + g(SECOND, 0);
    let (y, m) = (g(YEAR, 1), g(MONTH, 1));
    let mut d = g(DAY, 1);
    if parts.get(DAY).is_none() {
        if let (Some(w), Some(n)) = (parts.get(WEEKDAY), parts.get(ORDINAL)) {
            let f = (days(y, m, 1) + 4).rem_euclid(7);
            d = 1 + (w - 1 - f).rem_euclid(7) + (n - 1) * 7;
        }
    }
    unclock(y, m, d, sec, zone) + g(NANO, 0) as f64 / 1e9
}

unsafe fn add_parts(time: f64, parts: &Parts, zone: &Zone) -> f64 {
    let c = clock(time, zone);
    let g = |u| parts.get(u).unwrap_or(0);
    let months = g(YEAR) * 12 + g(MONTH) + g(QUARTER) * 3 + g(WEEK_YEAR) * 12;
    let number = c.year * 12 + c.month - 1 + months;
    let (y, m) = (number.div_euclid(12), number.rem_euclid(12) + 1);
    let d = if months != 0 {
        c.day.min(month_days(y, m))
    } else {
        c.day
    };
    let dd = g(DAY) + g(WEEKDAY) + (g(WEEK) + g(WEEK_MONTH) + g(ORDINAL)) * 7;
    let base = if months != 0 || dd != 0 {
        unclock(y, m, d + dd, c.hour * 3600 + c.minute * 60 + c.second, zone) + c.nanos as f64 / 1e9
    } else {
        time
    };
    base + (g(HOUR) * 3600 + g(MINUTE) * 60 + g(SECOND)) as f64 + g(NANO) as f64 / 1e9
}

unsafe fn difference(a: f64, b: f64, units: usize, zone: &Zone) -> Id {
    let o = create(cls!("NSDateComponents"));
    let parts = ivars::<Parts>(o);
    let mut at = a;
    let sign = if b < a { -1 } else { 1 };
    for u in [YEAR, QUARTER, MONTH, WEEK, WEEK_MONTH, DAY] {
        if units & u == 0 {
            continue;
        }
        let len = match u {
            YEAR => 365.2425,
            QUARTER => 91.3,
            MONTH => 30.44,
            DAY => 1.0,
            _ => 7.0,
        };
        let p = Parts::default();
        let mut number = ((b - at) / 86400.0 / len) as i64 + sign;
        loop {
            p.set(u, number);
            let time = add_parts(at, &p, zone);
            if number == 0 || if sign > 0 { time <= b } else { time >= b } {
                at = time;
                break;
            }
            number -= sign;
        }
        parts.set(u, number);
    }
    let mut left = b - at;
    for (u, l) in [(HOUR, 3600.0), (MINUTE, 60.0), (SECOND, 1.0), (NANO, 1e-9)] {
        if units & u != 0 {
            let n = if u == NANO {
                (left / l).round()
            } else {
                (left / l + 1e-7 * sign as f64).trunc()
            };
            left -= n * l;
            parts.set(u, n as i64);
        }
    }
    auto(o)
}

macro_rules! parts {
    ($($g:literal $s:literal $u:ident;)*) => {
        crate::extend! {
            part_methods,
            NSDateComponents {
                $(
                    - $g "q@:" fn(me: Id, s: Sel) -> i64 {
                        ivars::<Parts>(me).values[slot($u)].get()
                    } - $s "v@:q" fn(me: Id, s: Sel, v: i64) {
                        ivars::<Parts>(me).set($u, v)
                    }
                )*
            }
        }
    };
}
parts! {
    "era" "setEra:" ERA;
    "year" "setYear:" YEAR;
    "month" "setMonth:" MONTH;
    "day" "setDay:" DAY;
    "hour" "setHour:" HOUR;
    "minute" "setMinute:" MINUTE;
    "second" "setSecond:" SECOND;
    "nanosecond" "setNanosecond:" NANO;
    "weekday" "setWeekday:" WEEKDAY;
    "weekdayOrdinal" "setWeekdayOrdinal:" ORDINAL;
    "quarter" "setQuarter:" QUARTER;
    "weekOfMonth" "setWeekOfMonth:" WEEK_MONTH;
    "weekOfYear" "setWeekOfYear:" WEEK;
    "yearForWeekOfYear" "setYearForWeekOfYear:" WEEK_YEAR;
    "week" "setWeek:" WEEK;
}

unsafe fn calendar(zone: Option<Arc<Zone>>) -> Id {
    let o = create(cls!("NSCalendar"));
    *ivars::<CalVars>(o).zone.get() = zone;
    ivars::<CalVars>(o).first.set(1);
    auto(o)
}

unsafe fn same_until(a: f64, b: f64, u: usize, zone: &Zone) -> bool {
    let (x, y) = (clock(a, zone), clock(b, zone));
    if u == WEEK || u == WEEK_YEAR {
        return days(x.year, x.month, x.day) - x.weekday
            == days(y.year, y.month, y.day) - y.weekday;
    }
    for k in [YEAR, MONTH, DAY, HOUR, MINUTE, SECOND] {
        if part(&x, k, 1) != part(&y, k, 1) {
            return false;
        }
        if k == u {
            return true;
        }
    }
    true
}

unsafe fn span(time: f64, u: usize, zone: &Zone, first: i64) -> (f64, f64) {
    let c = clock(time, zone);
    let mk = |y, m, d, s| unclock(y, m, d, s, zone);
    match u {
        YEAR => (mk(c.year, 1, 1, 0), mk(c.year + 1, 1, 1, 0)),
        QUARTER => {
            let q = (c.month - 1) / 3 * 3 + 1;
            (mk(c.year, q, 1, 0), mk(c.year, q + 3, 1, 0))
        }
        MONTH => (mk(c.year, c.month, 1, 0), mk(c.year, c.month + 1, 1, 0)),
        WEEK | WEEK_MONTH | WEEK_YEAR => {
            let d = c.day - (c.weekday - (first - 1)).rem_euclid(7);
            (mk(c.year, c.month, d, 0), mk(c.year, c.month, d + 7, 0))
        }
        HOUR => {
            let a = time - (c.minute * 60 + c.second) as f64 - c.nanos as f64 / 1e9;
            (a, a + 3600.0)
        }
        MINUTE => {
            let a = time - c.second as f64 - c.nanos as f64 / 1e9;
            (a, a + 60.0)
        }
        SECOND => (time.floor(), time.floor() + 1.0),
        _ => (
            mk(c.year, c.month, c.day, 0),
            mk(c.year, c.month, c.day + 1, 0),
        ),
    }
}

mod cal {
    use super::*;

    crate::classes! {
        class NSDateComponents: NSObject [Parts] {
            - "date" "@@:"
            fn(me: Id, s: Sel) -> Id {
                let parts = ivars::<Parts>(me);
                let z = if parts.zone.get() != 0 {
                    zone(parts.zone.get())
                } else {
                    cal_zone(parts.cal.get())
                };
                date(from_parts(parts, &z))
            }

            - "calendar" "@@:"
            fn(me: Id, s: Sel) -> Id {
                ivars::<Parts>(me).cal.get()
            }

            - "setCalendar:" "v@:@"
            fn(me: Id, s: Sel, c: Id) {
                objc_release(ivars::<Parts>(me).cal.replace(objc_retain(c)))
            }

            - "timeZone" "@@:"
            fn(me: Id, s: Sel) -> Id {
                ivars::<Parts>(me).zone.get()
            }

            - "setTimeZone:" "v@:@"
            fn(me: Id, s: Sel, c: Id) {
                objc_release(ivars::<Parts>(me).zone.replace(objc_retain(c)))
            }

            - "valueForComponent:" "q@:Q"
            fn(me: Id, s: Sel, u: usize) -> i64 {
                ivars::<Parts>(me).values[slot(u)].get()
            }

            - "setValue:forComponent:" "v@:qQ"
            fn(me: Id, s: Sel, v: i64, u: usize) {
                ivars::<Parts>(me).set(u, v)
            }

            - "copyWithZone:" "@@:^v"
            fn(me: Id, s: Sel, z: usize) -> Id {
                let o = create(isa(me));
                let (parts, b) = (ivars::<Parts>(me), ivars::<Parts>(o));
                for i in 0..14 {
                    b.values[i].set(parts.values[i].get());
                }
                b.cal.set(objc_retain(parts.cal.get()));
                b.zone.set(objc_retain(parts.zone.get()));
                o
            }
        }

        class NSCalendar: NSObject [CalVars] {
            + "currentCalendar" "@@:"
            fn(me: Id, s: Sel) -> Id {
                calendar(None)
            }

            + "autoupdatingCurrentCalendar" "@@:"
            fn(me: Id, s: Sel) -> Id {
                calendar(None)
            }

            + "calendarWithIdentifier:" "@@:@"
            fn(me: Id, s: Sel, i: Id) -> Id {
                calendar(None)
            }

            - "initWithCalendarIdentifier:" "@@:@"
            fn(me: Id, s: Sel, i: Id) -> Id {
                if text(i) != "gregorian" {
                    partly!("the calendar {} counts like the Gregorian one", text(i));
                }
                ivars::<CalVars>(me).first.set(1);
                me
            }

            - "calendarIdentifier" "@@:"
            fn(me: Id, s: Sel) -> Id {
                cfstr("gregorian")
            }

            - "timeZone" "@@:"
            fn(me: Id, s: Sel) -> Id {
                zone_object(cal_zone(me))
            }

            - "setTimeZone:" "v@:@"
            fn(me: Id, s: Sel, z: Id) {
                *ivars::<CalVars>(me).zone.get() = Some(zone(z))
            }

            - "locale" "@@:"
            fn(me: Id, s: Sel) -> Id {
                locale(None)
            }

            - "setLocale:" "v@:@"
            fn(me: Id, s: Sel, l: Id) {}

            - "firstWeekday" "Q@:"
            fn(me: Id, s: Sel) -> i64 {
                ivars::<CalVars>(me).first.get()
            }

            - "setFirstWeekday:" "v@:Q"
            fn(me: Id, s: Sel, n: i64) {
                ivars::<CalVars>(me).first.set(n)
            }

            - "copyWithZone:" "@@:^v"
            fn(me: Id, s: Sel, z: usize) -> Id {
                let o = calendar((*ivars::<CalVars>(me).zone.get()).clone());
                ivars::<CalVars>(o).first.set(ivars::<CalVars>(me).first.get());
                objc_retain(o)
            }

            - "components:fromDate:" "@@:Q@"
            fn(me: Id, s: Sel, u: usize, d: Id) -> Id {
                let c = clock(time_of(d), &cal_zone(me));
                let first = ivars::<CalVars>(me).first.get();
                let o = create(cls!("NSDateComponents"));
                for unit in UNITS {
                    if u & unit != 0 {
                        ivars::<Parts>(o).set(unit, part(&c, unit, first));
                    }
                }
                auto(o)
            }

            - "component:fromDate:" "q@:Q@"
            fn(me: Id, s: Sel, u: usize, d: Id) -> i64 {
                part(
                    &clock(time_of(d), &cal_zone(me)),
                    u,
                    ivars::<CalVars>(me).first.get(),
                )
            }

            - "components:fromDate:toDate:options:" "@@:Q@@Q"
            fn(me: Id, s: Sel, u: usize, a: Id, b: Id, o: usize) -> Id {
                difference(time_of(a), time_of(b), u, &cal_zone(me))
            }

            - "dateFromComponents:" "@@:@"
            fn(me: Id, s: Sel, p: Id) -> Id {
                let parts = ivars::<Parts>(p);
                let z = if parts.zone.get() != 0 {
                    zone(parts.zone.get())
                } else {
                    cal_zone(me)
                };
                date(from_parts(parts, &z))
            }

            - "dateByAddingComponents:toDate:options:" "@@:@@Q"
            fn(me: Id, s: Sel, p: Id, d: Id, o: usize) -> Id {
                date(add_parts(time_of(d), ivars::<Parts>(p), &cal_zone(me)))
            }

            - "dateByAddingUnit:value:toDate:options:" "@@:Qq@Q"
            fn(me: Id, s: Sel, u: usize, n: i64, d: Id, o: usize) -> Id {
                let p = Parts::default();
                p.set(u, n);
                date(add_parts(time_of(d), &p, &cal_zone(me)))
            }

            - "dateBySettingHour:minute:second:ofDate:options:" "@@:qqq@Q"
            fn(me: Id, s: Sel, h: i64, m: i64, x: i64, d: Id, o: usize) -> Id {
                let z = cal_zone(me);
                let c = clock(time_of(d), &z);
                date(unclock(c.year, c.month, c.day, h * 3600 + m * 60 + x, &z))
            }

            - "startOfDayForDate:" "@@:@"
            fn(me: Id, s: Sel, d: Id) -> Id {
                date(span(time_of(d), DAY, &cal_zone(me), 1).0)
            }

            - "rangeOfUnit:startDate:interval:forDate:" "c@:Q^@^d@"
            fn(me: Id, s: Sel, u: usize, a: *mut Id, n: *mut f64, d: Id) -> bool {
                let (x, y) = span(time_of(d), u, &cal_zone(me), ivars::<CalVars>(me).first.get());
                if !a.is_null() {
                    *a = date(x);
                }
                if !n.is_null() {
                    *n = y - x;
                }
                true
            }

            - "rangeOfUnit:inUnit:forDate:" "{_NSRange=QQ}@:QQ@"
            fn(me: Id, s: Sel, u: usize, i: usize, d: Id) -> Range {
                let c = clock(time_of(d), &cal_zone(me));
                match (u, i) {
                    (DAY, MONTH) => Range {
                        at: 1,
                        length: month_days(c.year, c.month) as usize,
                    },
                    (DAY, YEAR) => Range {
                        at: 1,
                        length: (days(c.year + 1, 1, 1) - days(c.year, 1, 1)) as usize,
                    },
                    (MONTH, YEAR) => Range { at: 1, length: 12 },
                    (HOUR, DAY) => Range { at: 0, length: 24 },
                    (MINUTE, HOUR) | (SECOND, MINUTE) => Range { at: 0, length: 60 },
                    (WEEKDAY, _) => Range { at: 1, length: 7 },
                    _ => NONE,
                }
            }

            - "isDateInToday:" "c@:@"
            fn(me: Id, s: Sel, d: Id) -> bool {
                same_until(time_of(d), absolute_now(), DAY, &cal_zone(me))
            }

            - "isDateInYesterday:" "c@:@"
            fn(me: Id, s: Sel, d: Id) -> bool {
                let parts = Parts::default();
                parts.set(DAY, -1);
                let z = cal_zone(me);
                same_until(time_of(d), add_parts(absolute_now(), &parts, &z), DAY, &z)
            }

            - "isDate:inSameDayAsDate:" "c@:@@"
            fn(me: Id, s: Sel, a: Id, b: Id) -> bool {
                same_until(time_of(a), time_of(b), DAY, &cal_zone(me))
            }

            - "isDate:equalToDate:toUnitGranularity:" "c@:@@Q"
            fn(me: Id, s: Sel, a: Id, b: Id, u: usize) -> bool {
                same_until(time_of(a), time_of(b), u, &cal_zone(me))
            }

            - "compareDate:toDate:toUnitGranularity:" "q@:@@Q"
            fn(me: Id, s: Sel, a: Id, b: Id, u: usize) -> isize {
                let (a, b) = (time_of(a), time_of(b));
                if same_until(a, b, u, &cal_zone(me)) {
                    0
                } else if a < b {
                    -1
                } else {
                    1
                }
            }
        }

        class NSFormatter: NSObject [()] {
            - "stringForObjectValue:" "@@:@"
            fn(me: Id, s: Sel, o: Id) -> Id {
                0
            }
        }

        class NSDateFormatter: NSFormatter [Fmt] {
            + "localizedStringFromDate:dateStyle:timeStyle:" "@@:@QQ"
            fn(me: Id, s: Sel, d: Id, a: usize, b: usize) -> Id {
                string(&show(time_of(d), &style(a, b), &Zone::local()))
            }

            + "dateFormatFromTemplate:options:locale:" "@@:@Q@"
            fn(me: Id, s: Sel, t: Id, o: usize, l: Id) -> Id {
                let t = text(t);
                let has = |c: &str| t.contains(c);
                let mut d = String::new();
                if has("E") {
                    d += "EEE, ";
                }
                if has("MMM") {
                    d += if has("MMMM") { "MMMM" } else { "MMM" };
                    if has("d") {
                        d += " d";
                    }
                    if has("y") {
                        d += ", y";
                    }
                } else {
                    let list: Vec<&str> = [("M", "M"), ("d", "d"), ("y", "y")]
                        .iter()
                        .filter(|x| has(x.0))
                        .map(|x| x.1)
                        .collect();
                    d += &list.join("/");
                }
                if has("j") || has("h") || has("H") {
                    if !d.is_empty() {
                        d += ", ";
                    }
                    d += if has("H") { "HH:mm" } else { "h:mm" };
                    if has("s") {
                        d += ":ss";
                    }
                    if !has("H") {
                        d += " a";
                    }
                }
                string(&d)
            }

            - "dateFormat" "@@:"
            fn(me: Id, s: Sel) -> Id {
                string(&ivars::<Fmt>(me).pattern())
            }

            - "setDateFormat:" "v@:@"
            fn(me: Id, s: Sel, f: Id) {
                ivars::<Fmt>(me).state.lock().unwrap().pattern = Some(text(f))
            }

            - "setLocalizedDateFormatFromTemplate:" "v@:@"
            fn(me: Id, s: Sel, f: Id) {
                let path = text(msg!(
                    cls!("NSDateFormatter"),
                    "dateFormatFromTemplate:options:locale:",
                    (Id, usize, Id) -> Id,
                    f,
                    0,
                    0
                ));
                ivars::<Fmt>(me).state.lock().unwrap().pattern = Some(path)
            }

            - "dateStyle" "Q@:"
            fn(me: Id, s: Sel) -> usize {
                ivars::<Fmt>(me).state.lock().unwrap().date
            }

            - "setDateStyle:" "v@:Q"
            fn(me: Id, s: Sel, v: usize) {
                let mut f = ivars::<Fmt>(me).state.lock().unwrap();
                f.date = v;
                f.pattern = None;
            }

            - "timeStyle" "Q@:"
            fn(me: Id, s: Sel) -> usize {
                ivars::<Fmt>(me).state.lock().unwrap().time
            }

            - "setTimeStyle:" "v@:Q"
            fn(me: Id, s: Sel, v: usize) {
                let mut f = ivars::<Fmt>(me).state.lock().unwrap();
                f.time = v;
                f.pattern = None;
            }

            - "timeZone" "@@:"
            fn(me: Id, s: Sel) -> Id {
                zone_object(ivars::<Fmt>(me).zone())
            }

            - "setTimeZone:" "v@:@"
            fn(me: Id, s: Sel, z: Id) {
                let z = zone(z);
                ivars::<Fmt>(me).state.lock().unwrap().zone = Some(z)
            }

            - "locale" "@@:"
            fn(me: Id, s: Sel) -> Id {
                locale(None)
            }

            - "setLocale:" "v@:@"
            fn(me: Id, s: Sel, l: Id) {
                if !matches!(
                    text(msg!(l, "localeIdentifier", () -> Id)).get(..2),
                    None | Some("en")
                ) {
                    partly!("dates are written in English");
                }
            }

            - "setCalendar:" "v@:@"
            fn(me: Id, s: Sel, l: Id) {}

            - "calendar" "@@:"
            fn(me: Id, s: Sel) -> Id {
                calendar(None)
            }

            - "setFormatterBehavior:" "v@:Q"
            fn(me: Id, s: Sel, l: usize) {}

            - "isLenient" "c@:"
            fn(me: Id, s: Sel) -> bool {
                ivars::<Fmt>(me).state.lock().unwrap().lenient
            }

            - "setLenient:" "v@:c"
            fn(me: Id, s: Sel, v: i8) {
                ivars::<Fmt>(me).state.lock().unwrap().lenient = v != 0
            }

            - "setDoesRelativeDateFormatting:" "v@:c"
            fn(me: Id, s: Sel, v: i8) {}

            - "stringFromDate:" "@@:@"
            fn(me: Id, s: Sel, d: Id) -> Id {
                if d == 0 {
                    return 0;
                }
                let f = ivars::<Fmt>(me);
                string(&show(time_of(d), &f.pattern(), &f.zone()))
            }

            - "stringForObjectValue:" "@@:@"
            fn(me: Id, s: Sel, d: Id) -> Id {
                if is!(d, "NSDate") {
                    msg!(me, "stringFromDate:", (Id) -> Id, d)
                } else {
                    0
                }
            }

            - "dateFromString:" "@@:@"
            fn(me: Id, s: Sel, t: Id) -> Id {
                if t == 0 {
                    return 0;
                }
                let format = ivars::<Fmt>(me);
                let t = text(t);
                let lenient = format.state.lock().unwrap().lenient;
                match parse(&t, &format.pattern(), &format.zone(), lenient) {
                    Some((d, n)) if t.chars().skip(n).all(|c| c.is_whitespace()) => date(d),
                    _ => 0,
                }
            }

            - "monthSymbols" "@@:"
            fn(me: Id, s: Sel) -> Id {
                array(&MONTHS.map(cfstr))
            }

            - "shortMonthSymbols" "@@:"
            fn(me: Id, s: Sel) -> Id {
                array(&MONTHS.map(|m| cfstr(&m[..3])))
            }

            - "weekdaySymbols" "@@:"
            fn(me: Id, s: Sel) -> Id {
                array(&DAYS.map(cfstr))
            }

            - "shortWeekdaySymbols" "@@:"
            fn(me: Id, s: Sel) -> Id {
                array(&DAYS.map(|m| cfstr(&m[..3])))
            }

            - "AMSymbol" "@@:"
            fn(me: Id, s: Sel) -> Id {
                cfstr("AM")
            }

            - "PMSymbol" "@@:"
            fn(me: Id, s: Sel) -> Id {
                cfstr("PM")
            }
        }
        class NSISO8601DateFormatter: NSFormatter [IsoVars] {
            + "stringFromDate:timeZone:formatOptions:" "@@:@@Q"
            fn(me: Id, s: Sel, d: Id, z: Id, o: usize) -> Id {
                string(&show(time_of(d), &iso_pattern(o), &zone(z)))
            }

            - "formatOptions" "Q@:"
            fn(me: Id, s: Sel) -> usize {
                ivars::<IsoVars>(me).0.get()
            }

            - "setFormatOptions:" "v@:Q"
            fn(me: Id, s: Sel, o: usize) {
                ivars::<IsoVars>(me).0.set(o)
            }

            - "timeZone" "@@:"
            fn(me: Id, s: Sel) -> Id {
                zone_object(ivars::<IsoVars>(me).zone())
            }

            - "setTimeZone:" "v@:@"
            fn(me: Id, s: Sel, z: Id) {
                *ivars::<IsoVars>(me).1.get() = Some(zone(z))
            }

            - "stringFromDate:" "@@:@"
            fn(me: Id, s: Sel, d: Id) -> Id {
                if d == 0 {
                    return 0;
                }
                let v = ivars::<IsoVars>(me);
                string(&show(time_of(d), &iso_pattern(v.0.get()), &v.zone()))
            }

            - "dateFromString:" "@@:@"
            fn(me: Id, s: Sel, t: Id) -> Id {
                if t == 0 {
                    return 0;
                }
                let vars = ivars::<IsoVars>(me);
                let t = text(t);
                match parse(&t, &iso_pattern(vars.0.get()), &vars.zone(), false) {
                    Some((d, n)) if n == t.chars().count() => date(d),
                    _ => 0,
                }
            }
        }

        class NSNumberFormatter: NSFormatter [NumFmt] {
            + "localizedStringFromNumber:numberStyle:" "@@:@Q"
            fn(me: Id, s: Sel, n: Id, k: usize) -> Id {
                let f = NumFmt::default();
                f.style(k);
                string(&f.show(n))
            }

            - "numberStyle" "Q@:"
            fn(me: Id, s: Sel) -> usize {
                ivars::<NumFmt>(me).kind.get()
            }

            - "setNumberStyle:" "v@:Q"
            fn(me: Id, s: Sel, k: usize) {
                ivars::<NumFmt>(me).style(k)
            }

            - "setMinimumFractionDigits:" "v@:Q"
            fn(me: Id, s: Sel, n: usize) {
                let f = ivars::<NumFmt>(me);
                f.min.set(n);
                f.max.set(f.max.get().max(n))
            }

            - "setMaximumFractionDigits:" "v@:Q"
            fn(me: Id, s: Sel, n: usize) {
                let f = ivars::<NumFmt>(me);
                f.max.set(n);
                f.min.set(f.min.get().min(n))
            }

            - "minimumFractionDigits" "Q@:"
            fn(me: Id, s: Sel) -> usize {
                ivars::<NumFmt>(me).min.get()
            }

            - "maximumFractionDigits" "Q@:"
            fn(me: Id, s: Sel) -> usize {
                ivars::<NumFmt>(me).max.get()
            }

            - "setMinimumIntegerDigits:" "v@:Q"
            fn(me: Id, s: Sel, n: usize) {
                ivars::<NumFmt>(me).int.set(n)
            }

            - "setUsesGroupingSeparator:" "v@:c"
            fn(me: Id, s: Sel, v: i8) {
                ivars::<NumFmt>(me).group.set(v != 0)
            }

            - "usesGroupingSeparator" "c@:"
            fn(me: Id, s: Sel) -> bool {
                ivars::<NumFmt>(me).group.get()
            }

            - "setGroupingSeparator:" "v@:@"
            fn(me: Id, s: Sel, t: Id) {
                *ivars::<NumFmt>(me).comma.lock().unwrap() = text(t)
            }

            - "setDecimalSeparator:" "v@:@"
            fn(me: Id, s: Sel, t: Id) {
                *ivars::<NumFmt>(me).point.lock().unwrap() = text(t)
            }

            - "decimalSeparator" "@@:"
            fn(me: Id, s: Sel) -> Id {
                let t = ivars::<NumFmt>(me).point.lock().unwrap().clone();
                string(&t)
            }

            - "groupingSeparator" "@@:"
            fn(me: Id, s: Sel) -> Id {
                let t = ivars::<NumFmt>(me).comma.lock().unwrap().clone();
                string(&t)
            }

            - "setRoundingMode:" "v@:Q"
            fn(me: Id, s: Sel, m: usize) {
                ivars::<NumFmt>(me).round.set(m)
            }

            - "setLocale:" "v@:@"
            fn(me: Id, s: Sel, l: Id) {}

            - "setFormatterBehavior:" "v@:Q"
            fn(me: Id, s: Sel, l: usize) {}

            - "stringFromNumber:" "@@:@"
            fn(me: Id, s: Sel, n: Id) -> Id {
                if n == 0 {
                    0
                } else {
                    string(&ivars::<NumFmt>(me).show(n))
                }
            }

            - "stringForObjectValue:" "@@:@"
            fn(me: Id, s: Sel, n: Id) -> Id {
                if is!(n, "NSNumber") {
                    string(&ivars::<NumFmt>(me).show(n))
                } else {
                    0
                }
            }

            - "numberFromString:" "@@:@"
            fn(me: Id, s: Sel, t: Id) -> Id {
                let comma = ivars::<NumFmt>(me).comma.lock().unwrap().clone();
                let t = text(t).trim().replace(&comma, "");
                if let Ok(v) = t.parse::<i64>() {
                    integer(v)
                } else if t.starts_with(|c: char| c.is_ascii_digit() || "+-.".contains(c)) {
                    t.parse::<f64>().map_or(0, number)
                } else {
                    0
                }
            }
        }

        class NSLocale: NSObject [LocaleVars] {
            + "currentLocale" "@@:"
            fn(me: Id, s: Sel) -> Id {
                locale(None)
            }

            + "autoupdatingCurrentLocale" "@@:"
            fn(me: Id, s: Sel) -> Id {
                locale(None)
            }

            + "systemLocale" "@@:"
            fn(me: Id, s: Sel) -> Id {
                locale(Some(""))
            }

            + "localeWithLocaleIdentifier:" "@@:@"
            fn(me: Id, s: Sel, n: Id) -> Id {
                locale(Some(&text(n)))
            }

            + "preferredLanguages" "@@:"
            fn(me: Id, s: Sel) -> Id {
                array(&languages().iter().map(|l| string(l)).collect::<Vec<_>>())
            }

            + "canonicalLocaleIdentifierFromString:" "@@:@"
            fn(me: Id, s: Sel, n: Id) -> Id {
                string(&text(n).replace('-', "_"))
            }

            + "canonicalLanguageIdentifierFromString:" "@@:@"
            fn(me: Id, s: Sel, n: Id) -> Id {
                string(&text(n).replace('_', "-"))
            }

            + "componentsFromLocaleIdentifier:" "@@:@"
            fn(me: Id, s: Sel, n: Id) -> Id {
                let place = Loc::new(&text(n));
                let mut list = vec![(cfstr("kCFLocaleLanguageCodeKey"), string(&place.language))];
                if !place.country.is_empty() {
                    list.push((cfstr("kCFLocaleCountryCodeKey"), string(&place.country)));
                }
                if !place.script.is_empty() {
                    list.push((cfstr("kCFLocaleScriptCodeKey"), string(&place.script)));
                }
                dict(&list)
            }

            - "initWithLocaleIdentifier:" "@@:@"
            fn(me: Id, s: Sel, n: Id) -> Id {
                *ivars::<LocaleVars>(me).0.get() = Some(Loc::new(&text(n)));
                me
            }

            - "localeIdentifier" "@@:"
            fn(me: Id, s: Sel) -> Id {
                string(&loc(me).id)
            }

            - "languageCode" "@@:"
            fn(me: Id, s: Sel) -> Id {
                string(&loc(me).language)
            }

            - "countryCode" "@@:"
            fn(me: Id, s: Sel) -> Id {
                loc(me).key("kCFLocaleCountryCodeKey")
            }

            - "regionCode" "@@:"
            fn(me: Id, s: Sel) -> Id {
                loc(me).key("kCFLocaleCountryCodeKey")
            }

            - "scriptCode" "@@:"
            fn(me: Id, s: Sel) -> Id {
                loc(me).key("kCFLocaleScriptCodeKey")
            }

            - "decimalSeparator" "@@:"
            fn(me: Id, s: Sel) -> Id {
                loc(me).key("kCFLocaleDecimalSeparatorKey")
            }

            - "groupingSeparator" "@@:"
            fn(me: Id, s: Sel) -> Id {
                loc(me).key("kCFLocaleGroupingSeparatorKey")
            }

            - "currencyCode" "@@:"
            fn(me: Id, s: Sel) -> Id {
                loc(me).key("kCFLocaleCurrencyCodeKey")
            }

            - "usesMetricSystem" "c@:"
            fn(me: Id, s: Sel) -> bool {
                !matches!(&*loc(me).country, "US" | "LR" | "MM")
            }

            - "objectForKey:" "@@:@"
            fn(me: Id, s: Sel, k: Id) -> Id {
                loc(me).key(&text(k))
            }

            - "displayNameForKey:value:" "@@:@@"
            fn(me: Id, s: Sel, k: Id, v: Id) -> Id {
                partly!("names of languages and countries are only their codes");
                v
            }

            - "isEqual:" "c@:@"
            fn(me: Id, s: Sel, o: Id) -> bool {
                is!(o, "NSLocale") && loc(o).id == loc(me).id
            }

            - "hash" "Q@:"
            fn(me: Id, s: Sel) -> usize {
                hash(string(&loc(me).id))
            }

            - "copyWithZone:" "@@:^v"
            fn(me: Id, s: Sel, z: usize) -> Id {
                objc_retain(me)
            }

            - "description" "@@:"
            fn(me: Id, s: Sel) -> Id {
                string(&format!("<NSLocale: {}>", loc(me).id))
            }
        }
    }
}

struct FmtState {
    pattern: Option<String>,
    date: usize,
    time: usize,
    zone: Option<Arc<Zone>>,
    lenient: bool,
}

#[derive(Default)]
pub struct Fmt {
    state: Mutex<FmtState>,
}

impl Default for FmtState {
    fn default() -> Self {
        FmtState {
            pattern: None,
            date: 0,
            time: 0,
            zone: None,
            lenient: false,
        }
    }
}

impl Fmt {
    fn pattern(&self) -> String {
        let s = self.state.lock().unwrap();
        s.pattern.clone().unwrap_or_else(|| style(s.date, s.time))
    }

    fn zone(&self) -> Arc<Zone> {
        self.state
            .lock()
            .unwrap()
            .zone
            .clone()
            .unwrap_or_else(Zone::local)
    }
}

fn style(d: usize, t: usize) -> String {
    let a = ["", "M/d/yy", "MMM d, y", "MMMM d, y", "EEEE, MMMM d, y"][d.min(4)];
    let b = ["", "h:mm a", "h:mm:ss a", "h:mm:ss a z", "h:mm:ss a zzzz"][t.min(4)];
    if a.is_empty() || b.is_empty() {
        format!("{a}{b}")
    } else if d >= 3 {
        format!("{a} 'at' {b}")
    } else {
        format!("{a}, {b}")
    }
}

pub struct IsoVars(Cell<usize>, UnsafeCell<Option<Arc<Zone>>>);

impl Default for IsoVars {
    fn default() -> Self {
        IsoVars(Cell::new(1907), UnsafeCell::new(None))
    }
}

impl IsoVars {
    unsafe fn zone(&self) -> Arc<Zone> {
        (*self.1.get())
            .clone()
            .unwrap_or_else(|| Zone::named("GMT").unwrap())
    }
}

fn iso_pattern(o: usize) -> String {
    let has = |b: usize| o & b != 0;
    let mut list: Vec<&str> = vec![];
    if has(1) {
        list.push(if has(4) { "YYYY" } else { "yyyy" });
    }
    if has(2) {
        list.push("MM");
    }
    if has(4) {
        list.push("'W'ww");
    }
    if has(16) {
        list.push(if has(4) {
            "ee"
        } else if has(2) {
            "dd"
        } else {
            "DDD"
        });
    }
    let mut path = list.join(if has(256) { "-" } else { "" });
    if has(32) {
        if !path.is_empty() {
            path += if has(128) { " " } else { "'T'" };
        }
        path += if has(512) { "HH:mm:ss" } else { "HHmmss" };
        if has(2048) {
            path += ".SSS";
        }
    }
    if has(64) {
        path += if has(1024) || has(512) { "XXX" } else { "XX" };
    }
    path
}

pub struct NumFmt {
    kind: Cell<usize>,
    min: Cell<usize>,
    max: Cell<usize>,
    int: Cell<usize>,
    group: Cell<bool>,
    round: Cell<usize>,
    comma: Mutex<String>,
    point: Mutex<String>,
}

impl Default for NumFmt {
    fn default() -> Self {
        NumFmt {
            kind: Cell::new(0),
            min: Cell::new(0),
            max: Cell::new(0),
            int: Cell::new(1),
            group: Cell::new(false),
            round: Cell::new(4),
            comma: Mutex::new(",".into()),
            point: Mutex::new(".".into()),
        }
    }
}

impl NumFmt {
    fn style(&self, k: usize) {
        self.kind.set(k);
        self.group.set(matches!(k, 1..=3));
        let (a, b) = match k {
            1 => (0, 3),
            2 => (2, 2),
            4 => (0, 16),
            _ => (0, 0),
        };
        self.min.set(a);
        self.max.set(b);
    }

    unsafe fn show(&self, n: Id) -> String {
        let Some((number, _)) = num(n) else {
            return String::new();
        };
        let kind = self.kind.get();
        let mut value = number.as_f64();
        if value.is_nan() {
            return "NaN".into();
        }
        if value.is_infinite() {
            return if value < 0.0 { "-∞" } else { "∞" }.into();
        }
        if kind == 4 {
            return format!("{value:E}");
        }
        if kind == 3 {
            value *= 100.0;
        }
        let max = self.max.get().min(300);
        let mut text = if let (Num::I(_) | Num::U(_), true) = (number, kind != 3) {
            let mut s = match number {
                Num::I(v) => v.unsigned_abs().to_string(),
                n => n.as_u64().to_string(),
            };
            if max > 0 {
                s = format!("{s}.{}", "0".repeat(max));
            }
            s
        } else {
            let p = 10f64.powi(max.min(15) as i32);
            let r = match self.round.get() {
                0 => (value * p).ceil() / p,
                1 => (value * p).floor() / p,
                2 => (value * p).trunc() / p,
                3 => (value * p).abs().ceil().copysign(value) / p,
                6 => (value * p).round() / p,
                _ => value,
            };
            format!("{:.*}", max, r.abs())
        };
        if text.contains('.') {
            let keep = text.len() - (max - self.min.get());
            while text.len() > keep && text.ends_with('0') {
                text.pop();
            }
            if text.ends_with('.') {
                text.pop();
            }
        }
        let (int, frac) = text
            .split_once('.')
            .map_or((text.clone(), String::new()), |(a, b)| (a.into(), b.into()));
        let int = format!("{int:0>w$}", w = self.int.get());
        let int = if self.int.get() == 0 && int == "0" {
            String::new()
        } else {
            int
        };
        let comma = self.comma.lock().unwrap().clone();
        let mut out = String::new();
        if value < 0.0 && text.chars().any(|c| ('1'..='9').contains(&c)) {
            out.push('-');
        }
        if kind == 2 {
            out.push('$');
        }
        for (i, letter) in int.chars().enumerate() {
            if i > 0 && self.group.get() && (int.len() - i) % 3 == 0 {
                out += &comma;
            }
            out.push(letter);
        }
        if !frac.is_empty() {
            out += &self.point.lock().unwrap();
            out += &frac;
        }
        if kind == 3 {
            out.push('%');
        }
        out
    }
}

#[derive(Default, Clone)]
pub struct Loc {
    id: String,
    language: String,
    script: String,
    country: String,
}

#[derive(Default)]
pub struct LocaleVars(UnsafeCell<Option<Loc>>);

impl Loc {
    fn new(id: &str) -> Loc {
        let id = id.replace('-', "_");
        let mut place = Loc {
            id: id.clone(),
            ..Default::default()
        };
        for (i, path) in id.split(['@', '.']).next().unwrap().split('_').enumerate() {
            if i == 0 {
                place.language = path.into();
            } else if path.len() == 4 {
                place.script = path.into();
            } else if path.len() == 2 || path.len() == 3 {
                place.country = path.into();
            }
        }
        place
    }

    fn user() -> Loc {
        let value = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|n| std::env::var(n).ok())
            .find(|v| !v.is_empty())
            .unwrap_or_default();
        let v = value.split(['.', '@']).next().unwrap();
        Loc::new(if v.is_empty() || v == "C" || v == "POSIX" {
            "en_US"
        } else {
            v
        })
    }

    fn comma(&self) -> bool {
        matches!(
            &*self.language,
            "de" | "fr"
                | "es"
                | "it"
                | "nl"
                | "pt"
                | "ru"
                | "pl"
                | "tr"
                | "sv"
                | "da"
                | "nb"
                | "no"
                | "fi"
                | "cs"
                | "uk"
                | "id"
                | "vi"
                | "el"
                | "hu"
                | "ro"
                | "bg"
                | "hr"
                | "sk"
                | "sl"
        )
    }

    fn key(&self, key: &str) -> Id {
        unsafe {
            let or = |s: &str| if s.is_empty() { 0 } else { string(s) };
            match key {
                "kCFLocaleIdentifierKey" => string(&self.id),
                "kCFLocaleLanguageCodeKey" => or(&self.language),
                "kCFLocaleCountryCodeKey" => or(&self.country),
                "kCFLocaleScriptCodeKey" => or(&self.script),
                "kCFLocaleDecimalSeparatorKey" => string(if self.comma() { "," } else { "." }),
                "kCFLocaleGroupingSeparatorKey" => string(match &*self.language {
                    "fr" | "ru" | "pl" | "sv" | "nb" | "no" | "fi" | "cs" | "uk" => "\u{a0}",
                    _ if self.comma() => ".",
                    _ => ",",
                }),
                "kCFLocaleUsesMetricSystemKey" | "kCFLocaleUsesMetricSystem" => {
                    boolean(!matches!(&*self.country, "US" | "LR" | "MM"))
                }
                "kCFLocaleMeasurementSystemKey" => string(if self.country == "US" {
                    "U.S."
                } else {
                    "Metric"
                }),
                "kCFLocaleCalendarIdentifierKey" => cfstr("gregorian"),
                "kCFLocaleCollatorIdentifierKey" => or(&self.language),
                "kCFLocaleCurrencyCodeKey" => or(match &*self.country {
                    "US" => "USD",
                    "GB" => "GBP",
                    "JP" => "JPY",
                    "CA" => "CAD",
                    "AU" => "AUD",
                    "CH" => "CHF",
                    "BR" => "BRL",
                    "DE" | "FR" | "ES" | "IT" | "NL" | "AT" | "BE" | "IE" | "FI" | "PT" | "GR" => {
                        "EUR"
                    }
                    _ => "",
                }),
                "kCFLocaleCurrencySymbolKey" => or(match &*self.country {
                    "US" | "CA" | "AU" => "$",
                    "GB" => "£",
                    "JP" => "¥",
                    "DE" | "FR" | "ES" | "IT" | "NL" | "AT" | "BE" | "IE" | "FI" | "PT" | "GR" => {
                        "€"
                    }
                    _ => "",
                }),
                _ => 0,
            }
        }
    }
}

unsafe fn loc(o: Id) -> &'static Loc {
    let p = ivars::<LocaleVars>(o).0.get();
    (*p).get_or_insert_with(Loc::user)
}

fn locale(name: Option<&str>) -> Id {
    unsafe {
        let o = create(cls!("NSLocale"));
        *ivars::<LocaleVars>(o).0.get() = Some(name.map_or_else(Loc::user, Loc::new));
        auto(o)
    }
}

pub fn languages() -> Vec<String> {
    let user = Loc::user();
    let mut list = vec![];
    if let Ok(line) = std::env::var("LANGUAGE") {
        list.extend(
            line.split(':')
                .filter(|l| !l.is_empty() && *l != "C")
                .map(|l| l.split('.').next().unwrap().replace('_', "-")),
        );
    }
    let main = if user.country.is_empty() {
        user.language.clone()
    } else {
        format!("{}-{}", user.language, user.country)
    };
    if !list.contains(&main) {
        list.push(main);
    }
    list
}

crate::apis_c! {
    fn CFDateCreate(a: Id, t: f64) -> Id {
        put(create(cls!("NSDate")), t)
    }

    fn CFDateGetAbsoluteTime(d: Id) -> f64 {
        time_of(d)
    }

    fn CFDateGetTimeIntervalSinceDate(a: Id, b: Id) -> f64 {
        time_of(a) - time_of(b)
    }

    fn CFDateCompare(a: Id, b: Id, c: usize) -> isize {
        time_of(a)
            .partial_cmp(&time_of(b))
            .map_or(0, |o| o as isize)
    }

    fn CFTimeZoneCopyDefault() -> Id {
        objc_retain(zone_object(Zone::local()))
    }

    fn CFTimeZoneCopySystem() -> Id {
        objc_retain(zone_object(Zone::local()))
    }

    fn CFTimeZoneCreateWithName(a: Id, n: Id, abbr: u8) -> Id {
        Zone::named(&text(n)).map_or(0, |z| objc_retain(zone_object(z)))
    }

    fn CFTimeZoneCreateWithTimeIntervalFromGMT(a: Id, o: f64) -> Id {
        objc_retain(msg!(
            cls!("NSTimeZone"),
            "timeZoneForSecondsFromGMT:",
            (i64) -> Id,
            o as i64
        ))
    }

    fn CFTimeZoneGetName(z: Id) -> Id {
        string(&zone(z).name)
    }

    fn CFTimeZoneGetSecondsFromGMT(z: Id, t: f64) -> f64 {
        zone(z).offset_at((t + EPOCH_2001).floor() as i64).0 as f64
    }

    fn CFTimeZoneCopyAbbreviation(z: Id, t: f64) -> Id {
        objc_retain(string(&abbreviation(&zone(z), t)))
    }

    fn CFTimeZoneIsDaylightSavingTime(z: Id, t: f64) -> bool {
        zone(z).offset_at((t + EPOCH_2001).floor() as i64).1
    }

    fn CFLocaleGetSystem() -> Id {
        static S: OnceLock<Id> = OnceLock::new();
        *S.get_or_init(|| objc_retain(locale(Some(""))))
    }

    fn CFLocaleCopyCurrent() -> Id {
        objc_retain(locale(None))
    }

    fn CFLocaleCreate(a: Id, n: Id) -> Id {
        objc_retain(locale(Some(&text(n))))
    }

    fn CFLocaleGetIdentifier(l: Id) -> Id {
        string(&loc(l).id)
    }

    fn CFLocaleGetValue(l: Id, k: Id) -> Id {
        loc(l).key(&text(k))
    }

    fn CFLocaleCopyPreferredLanguages() -> Id {
        objc_retain(msg!(cls!("NSLocale"), "preferredLanguages", () -> Id))
    }

    fn CFLocaleCreateCanonicalLocaleIdentifierFromString(a: Id, n: Id) -> Id {
        objc_retain(string(&text(n).replace('-', "_")))
    }

    fn CFLocaleCreateCanonicalLanguageIdentifierFromString(a: Id, n: Id) -> Id {
        objc_retain(string(&text(n).replace('_', "-")))
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "NSCalendarIdentifierGregorian=gregorian NSGregorianCalendar=gregorian \
         NSCalendarIdentifierISO8601=iso8601 kCFGregorianCalendar=gregorian \
         NSSystemTimeZoneDidChangeNotification NSSystemClockDidChangeNotification \
         NSCurrentLocaleDidChangeNotification=kCFLocaleCurrentLocaleDidChangeNotification \
         kCFLocaleCurrentLocaleDidChangeNotification NSLocaleIdentifier=kCFLocaleIdentifierKey \
         NSLocaleLanguageCode=kCFLocaleLanguageCodeKey \
         NSLocaleCountryCode=kCFLocaleCountryCodeKey NSLocaleScriptCode=kCFLocaleScriptCodeKey \
         NSLocaleDecimalSeparator=kCFLocaleDecimalSeparatorKey \
         NSLocaleGroupingSeparator=kCFLocaleGroupingSeparatorKey \
         NSLocaleCurrencyCode=kCFLocaleCurrencyCodeKey \
         NSLocaleCurrencySymbol=kCFLocaleCurrencySymbolKey \
         NSLocaleUsesMetricSystem=kCFLocaleUsesMetricSystemKey \
         NSLocaleMeasurementSystem=kCFLocaleMeasurementSystemKey \
         NSLocaleCalendar=kCFLocaleCalendarKey kCFLocaleIdentifier=kCFLocaleIdentifierKey \
         kCFLocaleLanguageCode=kCFLocaleLanguageCodeKey \
         kCFLocaleCountryCode=kCFLocaleCountryCodeKey kCFLocaleScriptCode=kCFLocaleScriptCodeKey \
         kCFLocaleDecimalSeparator=kCFLocaleDecimalSeparatorKey \
         kCFLocaleGroupingSeparator=kCFLocaleGroupingSeparatorKey \
         kCFLocaleUsesMetricSystem=kCFLocaleUsesMetricSystemKey",
    );
    for (name, time) in [
        ("kCFAbsoluteTimeIntervalSince1970", EPOCH_2001),
        ("kCFAbsoluteTimeIntervalSince1904", 3_061_152_000.0),
    ] {
        map.insert(name, cell(time.to_bits() as usize));
    }
}

pub fn register_more() {
    cal::register();
    part_methods();
}
