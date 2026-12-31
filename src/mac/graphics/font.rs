use std::collections::HashMap;
use std::ffi::CString;
use std::sync::{Mutex, OnceLock};

use super::draw::{Canvas, Rgba, State};
use crate::gl::{c, library, symbol};
use crate::util::*;

struct FreeType {
    lib: usize,
    ctx: usize,
}

fn freetype() -> Option<&'static FreeType> {
    static F: OnceLock<Option<FreeType>> = OnceLock::new();
    F.get_or_init(|| {
        let lib = library("libfreetype.so.6");
        let mut ctx = 0usize;
        if lib == 0
            || unsafe {
                c!(
                    symbol(lib, "FT_Init_FreeType"),
                    (*mut usize) -> i32,
                    &mut ctx
                )
            } != 0
        {
            eprintln!("yx: libfreetype.so.6 was not found, so text in dialogs stays empty");
            return None;
        }
        Some(FreeType { lib, ctx })
    })
    .as_ref()
}

fn find(name: &str, bold: bool) -> Option<(CString, i32)> {
    let l = library("libfontconfig.so.1");
    if l == 0 {
        return None;
    }
    let f = |n| symbol(l, n);
    unsafe {
        let n = CString::new(name).ok()?;
        let p = c!(f("FcPatternCreate"), () -> usize,);
        c!(
            f("FcPatternAddString"),
            (usize, *const i8, *const i8) -> i32,
            p,
            c"family".as_ptr(),
            n.as_ptr()
        );
        if bold {
            c!(
                f("FcPatternAddInteger"),
                (usize, *const i8, i32) -> i32,
                p,
                c"weight".as_ptr(),
                200
            );
        }
        c!(f("FcConfigSubstitute"), (usize, usize, i32) -> i32, 0, p, 0);
        c!(f("FcDefaultSubstitute"), (usize) -> (), p);
        let mut result = 0i32;
        let m = c!(
            f("FcFontMatch"),
            (usize, usize, *mut i32) -> usize,
            0,
            p,
            &mut result
        );
        c!(f("FcPatternDestroy"), (usize) -> (), p);
        if m == 0 {
            return None;
        }
        let (mut s, mut i) = (std::ptr::null::<u8>(), 0i32);
        let ok = c!(
            f("FcPatternGetString"),
            (usize, *const i8, i32, *mut *const u8) -> i32,
            m,
            c"file".as_ptr(),
            0,
            &mut s
        ) == 0;
        c!(
            f("FcPatternGetInteger"),
            (usize, *const i8, i32, *mut i32) -> i32,
            m,
            c"index".as_ptr(),
            0,
            &mut i
        );
        let o = ok.then(|| (CString::new(astr(s)).unwrap(), i));
        c!(f("FcPatternDestroy"), (usize) -> (), m);
        o
    }
}

static FACES: Mutex<Option<HashMap<(String, bool), usize>>> = Mutex::new(None);

fn with<T>(name: &str, bold: bool, size: f64, f: impl FnOnce(&FreeType, usize) -> T) -> Option<T> {
    let free_type = freetype()?;
    let mut faces = FACES.lock().unwrap();
    let face = *faces
        .get_or_insert_default()
        .entry((name.into(), bold))
        .or_insert_with(|| {
            let Some((file, i)) = find(name, bold) else {
                return 0;
            };
            let mut face = 0usize;
            if unsafe {
                c!(
                    symbol(free_type.lib, "FT_New_Face"),
                    (usize, *const i8, i64, *mut usize) -> i32,
                    free_type.ctx,
                    file.as_ptr(),
                    i as i64,
                    &mut face
                )
            } != 0
            {
                0
            } else {
                face
            }
        });
    if face == 0 {
        return None;
    }
    unsafe {
        c!(
            symbol(free_type.lib, "FT_Set_Char_Size"),
            (usize, i64, i64, u32, u32) -> i32,
            face,
            0,
            (size * 64.0) as i64,
            72,
            72
        );
    }
    Some(f(free_type, face))
}

unsafe fn load(free_type: &FreeType, face: usize, letter: char, show: bool) -> usize {
    c!(
        symbol(free_type.lib, "FT_Load_Char"),
        (usize, u64, i32) -> i32,
        face,
        letter as u64,
        if show { 0x10004 } else { 0x10000 }
    );
    read_at(face + 152)
}

pub fn metrics(name: &str, bold: bool, size: f64) -> (f64, f64, f64) {
    with(name, bold, size, |_, f| unsafe {
        let s: usize = read_at(f + 160);
        (
            read_at::<i64>(s + 48) as f64 / 64.0,
            -read_at::<i64>(s + 56) as f64 / 64.0,
            read_at::<i64>(s + 64) as f64 / 64.0,
        )
    })
    .unwrap_or((size * 0.8, size * 0.2, size * 1.2))
}

pub fn advances(name: &str, bold: bool, size: f64, text: &str) -> Vec<f64> {
    with(name, bold, size, |free_type, f| unsafe {
        let mut x = 0.0;
        text.chars()
            .map(|c| {
                x += read_at::<i64>(load(free_type, f, c, false) + 128) as f64 / 64.0;
                x
            })
            .collect()
    })
    .unwrap_or_else(|| {
        text.chars()
            .enumerate()
            .map(|(i, _)| (i + 1) as f64 * size * 0.5)
            .collect()
    })
}

pub fn width(name: &str, bold: bool, size: f64, text: &str) -> f64 {
    advances(name, bold, size, text)
        .last()
        .copied()
        .unwrap_or(0.0)
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    state: &State,
    to: &Canvas,
    name: &str,
    bold: bool,
    size: f64,
    text: &str,
    x: f64,
    y: f64,
    color: Rgba,
) {
    with(name, bold, size, |free_type, f| unsafe {
        let mut x = x;
        for letter in text.chars() {
            let g = load(free_type, f, letter, true);
            let (rows, w, pitch, pointer): (u32, u32, i32, usize) = (
                read_at(g + 152),
                read_at(g + 156),
                read_at(g + 160),
                read_at(g + 168),
            );
            if rows > 0 && read_at::<u8>(g + 178) == 2 && pitch > 0 {
                state.mask(
                    to,
                    std::slice::from_raw_parts(
                        pointer as *const u8,
                        rows as usize * pitch as usize,
                    ),
                    w as i32,
                    rows as i32,
                    pitch as usize,
                    (
                        x.round() as i32 + read_at::<i32>(g + 192),
                        y.round() as i32 - read_at::<i32>(g + 196),
                    ),
                    color,
                );
            }
            x += read_at::<i64>(g + 128) as f64 / 64.0;
        }
    });
}

pub fn wrap(name: &str, bold: bool, size: f64, text: &str, most: f64) -> Vec<String> {
    let mut out = vec![];
    for path in text.split('\n') {
        let mut line = String::new();
        for w in path.split_inclusive(' ') {
            let t = format!("{line}{w}");
            if !line.is_empty() && width(name, bold, size, t.trim_end()) > most {
                out.push(line.trim_end().into());
                line = w.into();
            } else {
                line = t;
            }
            while width(name, bold, size, line.trim_end()) > most && line.chars().count() > 1 {
                let a = advances(name, bold, size, &line);
                let n = a.iter().position(|v| *v > most).unwrap_or(1).max(1);
                let cut = line.char_indices().nth(n).map_or(line.len(), |c| c.0);
                let rest = line.split_off(cut);
                out.push(std::mem::replace(&mut line, rest));
            }
        }
        out.push(line.trim_end().into());
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn text() {
        use super::super::codec;
        use super::super::draw::*;
        let mut p = codec::Pic::new(420, 120);
        p.pixels.fill(0xfff4f4f4);
        let t = Canvas::on_pixels(&mut p.pixels, 420, 120);
        let s = State::default();
        let mut y = 24.0;
        for l in super::wrap(
            "sans-serif",
            false,
            15.0,
            "Grüße aus yx: a long line that has to be broken because it does not fit.\nSecond \
             paragraph",
            380.0,
        ) {
            super::draw(
                &s,
                &t,
                "sans-serif",
                false,
                15.0,
                &l,
                16.0,
                y,
                [0.1, 0.1, 0.1, 1.0],
            );
            y += 20.0;
        }
        super::draw(
            &s,
            &t,
            "sans-serif",
            true,
            20.0,
            "Bold title",
            16.0,
            y + 8.0,
            [0.1, 0.3, 0.9, 1.0],
        );
        assert!(p.pixels.iter().filter(|v| **v != 0xfff4f4f4).count() > 500);
        if let Ok(o) = std::env::var("OUT") {
            p.opaque = true;
            std::fs::write(format!("{o}/text.png"), codec::to_png(&p)).unwrap();
        }
    }
}
