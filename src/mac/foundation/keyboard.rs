use super::*;

const MARK: &[u8; 8] = b"FBKEYS1\0";

#[derive(Default)]
struct Source(AtomicUsize, AtomicUsize);

impl Drop for Source {
    fn drop(&mut self) {
        unsafe {
            objc_release(*self.0.get_mut());
            objc_release(*self.1.get_mut());
        }
    }
}

crate::classes! {
    class __NSCFInputSource: NSObject [Source] {}
}

fn table() -> Vec<u8> {
    let mut mark = MARK.to_vec();
    crate::mac::appkit::ui::with(|ui| {
        for k in 0..128u16 {
            for mask in 0..4 {
                let key_text = ui.key_text(k, mask & 1 != 0, mask & 2 != 0);
                let letter = key_text
                    .encode_utf16()
                    .next()
                    .filter(|_| key_text.encode_utf16().count() == 1)
                    .unwrap_or(0);
                mark.extend(letter.to_le_bytes());
            }
        }
    });
    mark
}

unsafe fn source() -> Id {
    create(cls!("__NSCFInputSource"))
}

unsafe fn once(atomic: &AtomicUsize, f: impl FnOnce() -> Id) -> Id {
    let o = atomic.load(Acquire);
    if o != 0 {
        return o;
    }
    let n = objc_retain(f());
    match atomic.compare_exchange(0, n, AcqRel, Acquire) {
        Ok(_) => n,
        Err(o) => {
            objc_release(n);
            o
        }
    }
}

crate::apis_c! {
    fn TISCopyCurrentKeyboardInputSource() -> Id {
        source()
    }

    fn TISCopyCurrentKeyboardLayoutInputSource() -> Id {
        source()
    }

    fn TISGetInputSourceProperty(o: Id, k: Id) -> Id {
        let Some(source) = try_ivars::<Source>(o) else {
            return 0;
        };
        if k == 0 {
            return 0;
        }
        match text(k).as_str() {
            "TISPropertyUnicodeKeyLayoutData" => once(&source.0, || data(&table())),
            "TISPropertyInputSourceLanguages" => once(&source.1, || {
                let v: Vec<Id> = languages().iter().map(|l| string(l)).collect();
                array(&v)
            }),
            _ => 0,
        }
    }

    fn LMGetKbdType() -> u32 {
        40
    }

    fn LMGetKbdLast() -> u32 {
        40
    }

    fn KBGetLayoutType(t: i16) -> u32 {
        u32::from_be_bytes(*b"ANSI")
    }

    fn UCKeyTranslate(
        l: *const u8,
        key: u16,
        action: u16,
        mods: u32,
        kind: u32,
        opt: u32,
        dead: *mut u32,
        max: usize,
        n: *mut usize,
        out: *mut u16,
    ) -> i32 {
        if l.is_null() || n.is_null() || out.is_null() || std::slice::from_raw_parts(l, 8) != MARK {
            return -50;
        }
        *n = 0;
        if !dead.is_null() {
            *dead = 0;
        }
        if key > 127 || max == 0 {
            return 0;
        }
        let (shift, caps, alt, ctrl) =
            (mods & 2 != 0, mods & 4 != 0, mods & 8 != 0, mods & 16 != 0);
        let letter: u16 =
            read_at(l as usize + 8 + (key as usize * 4 + shift as usize + 2 * alt as usize) * 2);
        if letter == 0 {
            return 0;
        }
        let c = match char::from_u32(letter as u32) {
            Some(c) if ctrl && c.is_ascii() && (c as u8 & 0x7f) >= 0x40 => c as u16 & 0x1f,
            Some(c) if caps && c.is_lowercase() => {
                let mut u = c.to_uppercase();
                match (u.next(), u.next()) {
                    (Some(u), None) if (u as u32) < 0x10000 => u as u16,
                    _ => c as u16,
                }
            }
            _ => letter,
        };
        *out = c;
        *n = 1;
        0
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "kTISNotifySelectedKeyboardInputSourceChanged=com.apple.Carbon.TISNotifySelectedKeyboardInputSourceChanged \
         kTISPropertyInputSourceLanguages=TISPropertyInputSourceLanguages \
         kTISPropertyUnicodeKeyLayoutData=TISPropertyUnicodeKeyLayoutData",
    );
}
