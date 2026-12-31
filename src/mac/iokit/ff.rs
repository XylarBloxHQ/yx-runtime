use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering::*;
use std::sync::{Arc, Mutex};

use super::pads::Pad;
use super::{entry, sys, Entry};
use crate::mac::objc::Id;
use crate::util::*;

const UNSUPPORTED: i32 = 0x80004001u32 as i32;
const BAD: i32 = 0x80070057u32 as i32;
const NOT_THERE: i32 = 0x80040154u32 as i32;
const FULL: i32 = 0x80040201u32 as i32;

pub struct Effect {
    pad: Arc<Pad>,
    id: i32,
    kind: u32,
}

pub struct Device {
    pad: Arc<Pad>,
    gain: AtomicU32,
    effects: Mutex<Vec<*mut Effect>>,
}

unsafe fn pad(service: u32) -> Option<Arc<Pad>> {
    match entry(service) {
        Some(Entry::Pad(p, 0)) if p.rumbles => Some(p),
        _ => None,
    }
}

unsafe fn load(x: &mut Effect, e: usize) -> i32 {
    let u = |o: usize| read_at::<u32>(e + o);
    let p: usize = read_at(e + 64);
    if p == 0 {
        return BAD;
    }
    let scale =
        |v: i64| (v * u(16).min(10000) as i64 / 10000 * 32767 / 10000).clamp(-32767, 32767) as i16;
    let ms = |us: u32| {
        if us == u32::MAX {
            0
        } else {
            (us / 1000).clamp(1, 32767) as u16
        }
    };
    let mut k = [0u8; 48];
    let mut w = |o: usize, v: u16| k[o..o + 2].copy_from_slice(&v.to_ne_bytes());
    w(2, x.id as i16 as u16);
    w(10, ms(u(8)));
    w(12, if u(72) == 0 { 0 } else { ms(u(72)) });

    let (number, dir) = (u(28), read_at::<usize>(e + 40));
    let deg = if dir == 0 || number == 0 {
        0.0
    } else if u(4) & 0x20 != 0 {
        read_at::<i32>(dir) as f64 / 100.0
    } else if number == 1 {
        if read_at::<i32>(dir) < 0 {
            270.0
        } else {
            90.0
        }
    } else {
        let (a, b) = (read_at::<i32>(dir) as f64, read_at::<i32>(dir + 4) as f64);
        a.atan2(-b).to_degrees().rem_euclid(360.0)
    };
    w(4, (deg / 360.0 * 65536.0) as u32 as u16);
    let env = if x.kind == 0 {
        w(0, 0x52);
        w(16, scale(read_at::<i32>(p) as i64) as u16);
        18
    } else {
        w(0, 0x51);
        w(
            16,
            match x.kind {
                2 => 0x58,
                4 => 0x59,
                5 => 0x5b,
                6 => 0x5c,
                _ => 0x5a,
            },
        );
        w(18, ms(read_at(p + 12)));
        w(20, scale(read_at::<u32>(p) as i64) as u16);
        w(22, scale(read_at::<i32>(p + 4) as i64) as u16);
        w(24, (read_at::<u32>(p + 8) as u64 * 65536 / 36000) as u16);
        26
    };
    let v: usize = read_at(e + 48);
    if v != 0 {
        for (i, o) in [(0, 8), (1, 4), (2, 16), (3, 12)] {
            let a = read_at::<u32>(v + o);
            w(
                env + i * 2,
                if i & 1 == 0 {
                    ms(a)
                } else {
                    scale(a as i64) as u16
                },
            );
        }
    }
    let effect = x.pad.effect(&mut k);
    if effect < 0 {
        return FULL;
    }
    x.id = effect;
    0
}

crate::apis_c! {
    fn FFIsForceFeedback(s: u32) -> i32 {
        if pad(s).is_some() {
            0
        } else {
            UNSUPPORTED
        }
    }

    fn FFCreateDevice(s: u32, out: *mut *mut Device) -> i32 {
        match pad(s) {
            Some(pad) => {
                *out = Box::into_raw(Box::new(Device {
                    pad: pad,
                    gain: AtomicU32::new(10000),
                    effects: Mutex::default(),
                }));
                0
            }
            None => {
                *out = std::ptr::null_mut();
                NOT_THERE
            }
        }
    }

    fn FFReleaseDevice(d: *mut Device) -> i32 {
        if d.is_null() {
            return BAD;
        }
        let device = Box::from_raw(d);
        for e in device.effects.lock().unwrap().drain(..) {
            device.pad.forget((*e).id);
            drop(Box::from_raw(e));
        }
        0
    }

    fn FFDeviceGetForceFeedbackCapabilities(d: *mut Device, c: usize) -> i32 {
        if d.is_null() {
            return BAD;
        }
        std::ptr::write_bytes(c as *mut u8, 0, 72);
        write_at(c, 1u8);
        write_at(c + 4, 0x7du32);
        write_at(c + 16, 2u32);
        write_at(c + 20, [0u8, 4]);
        write_at(c + 52, 16u32);
        write_at(c + 56, 16u32);
        0
    }

    fn FFDeviceCreateEffect(d: *mut Device, uuid: Id, e: usize, out: *mut *mut Effect) -> i32 {
        if d.is_null() || out.is_null() {
            return BAD;
        }
        let b = sys!("CFUUIDGetUUIDBytes", (Id) -> u128, uuid).to_ne_bytes();
        let k = b[3] & 15;
        if b[..3] != [0xe5, 0x59, 0xc4] || b[3] >> 4 != 6 || !matches!(k, 0 | 2..=6) {
            return UNSUPPORTED;
        }
        let mut x = Effect {
            pad: (*d).pad.clone(),
            id: -1,
            kind: k as u32,
        };
        if e != 0 {
            let result = load(&mut x, e);
            if result != 0 {
                return result;
            }
        }
        let x = Box::into_raw(Box::new(x));
        (*d).effects.lock().unwrap().push(x);
        *out = x;
        0
    }

    fn FFDeviceReleaseEffect(d: *mut Device, x: *mut Effect) -> i32 {
        if d.is_null() {
            return BAD;
        }
        let mut effects = (*d).effects.lock().unwrap();
        let Some(i) = effects.iter().position(|e| *e == x) else {
            return BAD;
        };
        effects.remove(i);
        (*d).pad.forget((*x).id);
        drop(Box::from_raw(x));
        0
    }

    fn FFEffectSetParameters(x: *mut Effect, e: usize, flags: u32) -> i32 {
        if x.is_null() || e == 0 {
            return BAD;
        }
        let result = load(&mut *x, e);
        if result == 0 && flags & 0x2000_0000 != 0 {
            (*x).pad.send((*x).id as u16, 1);
        }
        result
    }

    fn FFEffectStart(x: *mut Effect, times: u32, flags: u32) -> i32 {
        if x.is_null() {
            return BAD;
        }
        if (*x).id >= 0
            && (*x)
                .pad
                .send((*x).id as u16, times.clamp(1, 0x7fff_ffff) as i32)
        {
            0
        } else {
            NOT_THERE
        }
    }

    fn FFEffectStop(x: *mut Effect) -> i32 {
        if x.is_null() {
            return BAD;
        }
        if (*x).pad.send((*x).id as u16, 0) {
            0
        } else {
            NOT_THERE
        }
    }

    fn FFEffectGetEffectStatus(x: *mut Effect, out: *mut u32) -> i32 {
        *out = 0;
        UNSUPPORTED
    }

    fn FFDeviceSendForceFeedbackCommand(d: *mut Device, c: u32) -> i32 {
        if d.is_null() {
            return BAD;
        }
        if c & 3 != 0 {
            for effect in (*d).effects.lock().unwrap().iter() {
                if (**effect).id >= 0 {
                    (*d).pad.send((**effect).id as u16, 0);
                }
            }
        }
        if c & 12 != 0 {
            UNSUPPORTED
        } else {
            0
        }
    }

    fn FFDeviceSetForceFeedbackProperty(d: *mut Device, p: u32, v: *const u32) -> i32 {
        if d.is_null() || v.is_null() {
            return BAD;
        }
        let (code, number) = match p {
            1 => {
                (*d).gain.store(*v, Relaxed);
                (0x60, *v)
            }
            3 => (0x61, *v * 10000),
            _ => return UNSUPPORTED,
        };
        if (*d)
            .pad
            .send(code, (number.min(10000) as u64 * 65535 / 10000) as i32)
        {
            0
        } else {
            UNSUPPORTED
        }
    }

    fn FFDeviceGetForceFeedbackProperty(d: *mut Device, p: u32, v: *mut u32, n: u32) -> i32 {
        if d.is_null() || v.is_null() {
            return BAD;
        }
        if p == 1 {
            *v = (*d).gain.load(Relaxed);
            0
        } else {
            UNSUPPORTED
        }
    }
}
