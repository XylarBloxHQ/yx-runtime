#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod freetype;

#[cfg(target_os = "macos")]
pub use crate::apple::font::{advances, draw, width};
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub use freetype::{advances, can_draw, draw, metrics, width};

const NEVER_FIRST: &str =
    "、。，．！？：；）」』】〉》”’…％ー々ぁぃぅぇぉっゃゅょァィゥェォッャュョ";
const NEVER_LAST: &str = "（「『【〈《“‘";

fn is_written_without_spaces(letter: char) -> bool {
    matches!(letter, '\u{2e80}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}'
        | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
        | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{3ffff}')
}

fn may_break_between(before: char, after: char) -> bool {
    if before == ' ' || after == ' ' {
        return after != ' ';
    }
    (is_written_without_spaces(before) || is_written_without_spaces(after))
        && !NEVER_LAST.contains(before)
        && !NEVER_FIRST.contains(after)
}

fn pieces(text: &str) -> Vec<&str> {
    let mut pieces = vec![];
    let mut start = 0;
    let mut before = None;
    for (at, letter) in text.char_indices() {
        if before.is_some_and(|before| may_break_between(before, letter)) {
            pieces.push(&text[start..at]);
            start = at;
        }
        before = Some(letter);
    }
    pieces.push(&text[start..]);
    pieces
}

pub fn wrap(name: &str, bold: bool, size: f64, text: &str, most: f64) -> Vec<String> {
    let mut out = vec![];
    for path in text.split('\n') {
        let mut line = String::new();
        for w in pieces(path) {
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
    fn places_where_a_line_may_end() {
        let pieces = |text| super::pieces(text).join("|");
        assert_eq!(pieces("two words"), "two |words");
        assert_eq!(pieces("a  b "), "a  |b ");
        assert_eq!(pieces(""), "");
        assert_eq!(pieces("你好，世界。"), "你|好，|世|界。");
        assert_eq!(pieces("点“开始”会 yx"), "点|“开|始”|会 |yx");
        assert_eq!(pieces("サーバー"), "サー|バー");
        assert_eq!(pieces("그래픽 카드"), "그래픽 |카드");
    }

    #[test]
    fn text() {
        use crate::graphics::codec;
        use crate::graphics::draw::*;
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
