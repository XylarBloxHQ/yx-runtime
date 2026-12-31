use std::collections::HashMap;
use std::ffi::{c_char, CStr, CString};
use std::sync::{Mutex, OnceLock};

use super::draw::{Canvas, Rgba, State};
use super::{Matrix, Rect};
use crate::gl::{c, library, own_libraries, symbol};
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

fn find(name: &str, bold: bool, letter: Option<char>) -> Option<(CString, i32)> {
    find_on_the_system(name, bold, letter).or_else(|| {
        let file = own_libraries().join(if bold { "bold.ttf" } else { "plain.ttf" });
        let path = CString::new(file.to_str().filter(|_| file.exists())?).ok()?;
        Some((path, 0))
    })
}

const COMMON_FAMILIES: [&CStr; 5] = [
    c"Liberation Sans",
    c"Arimo",
    c"DejaVu Sans",
    c"Noto Sans",
    c"FreeSans",
];
const TYPEWRITER_FAMILIES: [&CStr; 3] =
    [c"Liberation Mono", c"DejaVu Sans Mono", c"Noto Sans Mono"];

fn families_to_fall_back_on(name: &str) -> &'static [&'static CStr] {
    let name = name.to_lowercase();
    let typewriter = ["mono", "courier", "menlo", "monaco"];
    if typewriter.iter().any(|word| name.contains(word)) {
        &TYPEWRITER_FAMILIES
    } else {
        &COMMON_FAMILIES
    }
}

#[repr(C)]
struct PatternText {
    kind: i32,
    text: *const c_char,
}

const KIND_TEXT: i32 = 3;

fn find_on_the_system(name: &str, bold: bool, letter: Option<char>) -> Option<(CString, i32)> {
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
            (usize, *const c_char, *const c_char) -> i32,
            p,
            c"family".as_ptr(),
            n.as_ptr()
        );
        if bold {
            c!(
                f("FcPatternAddInteger"),
                (usize, *const c_char, i32) -> i32,
                p,
                c"weight".as_ptr(),
                200
            );
        }
        if let Some(letter) = letter {
            let letters = c!(f("FcCharSetCreate"), () -> usize,);
            c!(f("FcCharSetAddChar"), (usize, u32) -> i32, letters, letter as u32);
            c!(
                f("FcPatternAddCharSet"),
                (usize, *const c_char, usize) -> i32,
                p,
                c"charset".as_ptr(),
                letters
            );
            c!(f("FcCharSetDestroy"), (usize) -> (), letters);
        }
        c!(f("FcConfigSubstitute"), (usize, usize, i32) -> i32, 0, p, 0);
        for family in families_to_fall_back_on(name) {
            let family = PatternText {
                kind: KIND_TEXT,
                text: family.as_ptr(),
            };
            let at_the_end = 1;
            c!(
                f("FcPatternAddWeak"),
                (usize, *const c_char, PatternText, i32) -> i32,
                p,
                c"family".as_ptr(),
                family,
                at_the_end
            );
        }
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
            (usize, *const c_char, i32, *mut *const u8) -> i32,
            m,
            c"file".as_ptr(),
            0,
            &mut s
        ) == 0;
        c!(
            f("FcPatternGetInteger"),
            (usize, *const c_char, i32, *mut i32) -> i32,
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

const SCALABLE: i64 = 1;
const PLAIN: i32 = 0x10000;
const PICTURE: i32 = PLAIN | 4;
const IN_COLOR: i32 = 1 << 20;

#[derive(Default)]
struct Faces {
    files: HashMap<(CString, i32), usize>,
    named: HashMap<(String, bool), usize>,
    stand_ins: HashMap<(char, bool), usize>,
}

static FACES: Mutex<Option<Faces>> = Mutex::new(None);

struct Glyph {
    slot: usize,
    scale: f64,
}

struct Text<'a> {
    free_type: &'static FreeType,
    faces: &'a mut Faces,
    face: usize,
    size: f64,
    bold: bool,
}

unsafe fn open_file(
    free_type: &FreeType,
    faces: &mut Faces,
    file: Option<(CString, i32)>,
) -> usize {
    let Some((path, index)) = file else {
        return 0;
    };
    *faces
        .files
        .entry((path, index))
        .or_insert_with_key(|(path, index)| {
            let mut face = 0usize;
            c!(
                symbol(free_type.lib, "FT_New_Face"),
                (usize, *const c_char, i64, *mut usize) -> i32,
                free_type.ctx,
                path.as_ptr(),
                *index as i64,
                &mut face
            );
            face
        })
}

fn with<T>(name: &str, bold: bool, size: f64, f: impl FnOnce(Text) -> T) -> Option<T> {
    let free_type = freetype()?;
    let mut faces = FACES.lock().unwrap();
    let faces = faces.get_or_insert_default();
    let key = (name.to_string(), bold);
    let face = match faces.named.get(&key) {
        Some(face) => *face,
        None => {
            let face = unsafe { open_file(free_type, faces, find(name, bold, None)) };
            faces.named.insert(key, face);
            face
        }
    };
    if face == 0 {
        return None;
    }
    unsafe { free_type.set_size(face, size) };
    Some(f(Text {
        free_type,
        faces,
        face,
        size,
        bold,
    }))
}

fn has_no_shape(letter: char) -> bool {
    matches!(letter, '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{fe00}'..='\u{fe0f}'
        | '\u{e0000}'..='\u{e0fff}')
}

impl FreeType {
    unsafe fn set_size(&self, face: usize, size: f64) -> f64 {
        if read_at::<i64>(face + 16) & SCALABLE != 0 {
            c!(
                symbol(self.lib, "FT_Set_Char_Size"),
                (usize, i64, i64, u32, u32) -> i32,
                face,
                0,
                (size * 64.0) as i64,
                72,
                72
            );
            return 1.0;
        }
        let sizes: usize = read_at(face + 64);
        let height = |index: i32| read_at::<i64>(sizes + index as usize * 32 + 24);
        let Some(best) = (0..read_at::<i32>(face + 56)).max_by_key(|index| height(*index)) else {
            return 1.0;
        };
        c!(symbol(self.lib, "FT_Select_Size"), (usize, i32) -> i32, face, best);
        size * 64.0 / height(best).max(1) as f64
    }

    unsafe fn has(&self, face: usize, letter: char) -> bool {
        let index = symbol(self.lib, "FT_Get_Char_Index");
        face != 0 && c!(index, (usize, u64) -> u32, face, letter as u64) != 0
    }
}

impl Text<'_> {
    unsafe fn stand_in(&mut self, letter: char) -> usize {
        let key = (letter, self.bold);
        if let Some(face) = self.faces.stand_ins.get(&key) {
            return *face;
        }
        let file = find("sans-serif", self.bold, Some(letter));
        let mut face = open_file(self.free_type, self.faces, file);
        if !self.free_type.has(face, letter) {
            face = 0;
        }
        self.faces.stand_ins.insert(key, face);
        face
    }

    unsafe fn load(&mut self, letter: char, how: i32) -> Option<Glyph> {
        if has_no_shape(letter) {
            return None;
        }
        let (mut face, mut scale) = (self.face, 1.0);
        if !self.free_type.has(face, letter) {
            face = self.stand_in(letter);
            if face == 0 {
                return None;
            }
            scale = self.free_type.set_size(face, self.size);
        }
        let how = if scale == 1.0 {
            how
        } else {
            PICTURE | IN_COLOR
        };
        c!(
            symbol(self.free_type.lib, "FT_Load_Char"),
            (usize, u64, i32) -> i32,
            face,
            letter as u64,
            how
        );
        let slot = read_at(face + 152);
        Some(Glyph { slot, scale })
    }
}

impl Glyph {
    unsafe fn advance(&self) -> f64 {
        read_at::<i64>(self.slot + 128) as f64 / 64.0 * self.scale
    }

    unsafe fn draw(&self, state: &State, to: &Canvas, x: f64, y: f64, color: Rgba) {
        let slot = self.slot;
        let (rows, w, pitch, pointer): (u32, u32, i32, usize) = (
            read_at(slot + 152),
            read_at(slot + 156),
            read_at(slot + 160),
            read_at(slot + 168),
        );
        if rows == 0 || pitch <= 0 {
            return;
        }
        let (left, top): (i32, i32) = (read_at(slot + 192), read_at(slot + 196));
        match read_at::<u8>(slot + 178) {
            2 => state.mask(
                to,
                std::slice::from_raw_parts(pointer as *const u8, rows as usize * pitch as usize),
                w as i32,
                rows as i32,
                pitch as usize,
                (x.round() as i32 + left, y.round() as i32 - top),
                color,
            ),
            7 => {
                let pixels = std::slice::from_raw_parts(
                    pointer as *const u32,
                    rows as usize * pitch as usize / 4,
                );
                let place = Rect {
                    x: x + left as f64 * self.scale,
                    y: y - top as f64 * self.scale,
                    w: w as f64 * self.scale,
                    h: rows as f64 * self.scale,
                };
                let state = State {
                    matrix: Matrix::ONE,
                    ..state.clone()
                };
                state.image(to, pixels, pitch / 4, rows as i32, place, false);
            }
            _ => {}
        }
    }
}

pub fn metrics(name: &str, bold: bool, size: f64) -> (f64, f64, f64) {
    with(name, bold, size, |text| unsafe {
        let s: usize = read_at(text.face + 160);
        (
            read_at::<i64>(s + 48) as f64 / 64.0,
            -read_at::<i64>(s + 56) as f64 / 64.0,
            read_at::<i64>(s + 64) as f64 / 64.0,
        )
    })
    .unwrap_or((size * 0.8, size * 0.2, size * 1.2))
}

pub fn advances(name: &str, bold: bool, size: f64, text: &str) -> Vec<f64> {
    with(name, bold, size, |mut face| unsafe {
        let mut x = 0.0;
        text.chars()
            .map(|letter| {
                x += face
                    .load(letter, PLAIN)
                    .map_or(0.0, |glyph| glyph.advance());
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
    with(name, bold, size, |mut face| unsafe {
        let mut x = x;
        for letter in text.chars() {
            if let Some(glyph) = face.load(letter, PICTURE) {
                glyph.draw(state, to, x, y, color);
                x += glyph.advance();
            }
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
        super::draw(
            &s,
            &t,
            "sans-serif",
            false,
            20.0,
            "a\u{1f384}b\u{2b50}\u{fe0f}c \u{4e2d}",
            160.0,
            y + 8.0,
            [0.1, 0.1, 0.1, 1.0],
        );
        let wide = |text: &str| super::width("sans-serif", false, 20.0, text);
        assert_eq!(wide("\u{fe0f}\u{200d}"), 0.0);
        assert_eq!(wide("a\u{fe0f}b"), wide("ab"));
        assert_eq!(wide("\u{9fffe}"), 0.0);
        if let Ok(o) = std::env::var("OUT") {
            p.opaque = true;
            std::fs::write(format!("{o}/text.png"), codec::to_png(&p)).unwrap();
        }
    }
}
