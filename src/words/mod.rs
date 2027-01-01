use std::collections::HashMap;
use std::fmt::{self, Display, Write};
use std::sync::atomic::AtomicUsize;
use std::sync::OnceLock;

use crate::order::Relaxed;

pub struct Words {
    code: &'static str,
    name: &'static str,
    lines: &'static str,
}

macro_rules! languages {
    ($($code:literal $name:literal),+ $(,)?) => {
        const LANGUAGES: &[Words] = &[$(Words {
            code: $code,
            name: $name,
            lines: include_str!(concat!($code, ".txt")),
        }),+];
    };
}

languages!(
    "en" "English",
    "de" "Deutsch",
    "es" "Español",
    "fr" "Français",
    "id" "Bahasa Indonesia",
    "it" "Italiano",
    "nl" "Nederlands",
    "pl" "Polski",
    "pt-BR" "Português (Brasil)",
    "ru" "Русский",
    "tr" "Türkçe",
    "uk" "Українська",
    "vi" "Tiếng Việt",
    "ja" "日本語",
    "ko" "한국어",
    "zh-CN" "简体中文",
    "zh-TW" "繁體中文",
);

#[derive(Clone, Copy)]
pub struct Language(&'static Words);

impl PartialEq for Language {
    fn eq(&self, other: &Language) -> bool {
        self.0.code == other.0.code
    }
}

impl fmt::Debug for Language {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(self.0.code)
    }
}

const USUAL: Language = Language(&LANGUAGES[0]);

impl Language {
    pub fn all() -> impl Iterator<Item = Language> {
        LANGUAGES.iter().map(Language)
    }

    pub fn with_code(code: &str) -> Option<Language> {
        Language::all().find(|language| language.0.code.eq_ignore_ascii_case(code))
    }

    pub fn code(self) -> &'static str {
        self.0.code
    }

    pub fn name(self) -> &'static str {
        self.0.name
    }

    fn for_locale(locale: &str) -> Option<Language> {
        let locale = locale.split(['.', '@']).next()?.replace('_', "-");
        let (language, rest) = locale.split_once('-').unwrap_or((&locale, ""));
        let rest = rest.to_uppercase();
        if language.eq_ignore_ascii_case("zh") {
            let old_letters = ["TW", "HK", "MO", "HANT"];
            let old = old_letters.iter().any(|place| rest.contains(place));
            return Language::with_code(if old { "zh-TW" } else { "zh-CN" });
        }
        let same = |known: &Language| {
            let first = known.0.code.split('-').next().unwrap_or("");
            first.eq_ignore_ascii_case(language)
        };
        Language::with_code(&locale).or_else(|| Language::all().find(same))
    }

    pub fn of_the_system() -> Language {
        static FOUND: OnceLock<Language> = OnceLock::new();
        *FOUND.get_or_init(|| {
            let wanted = wanted_by_the_system();
            let mut known = wanted
                .iter()
                .filter_map(|locale| Language::for_locale(locale));
            known.find(|one| one.can_be_written()).unwrap_or(USUAL)
        })
    }

    pub fn can_be_written(self) -> bool {
        let has_letters = |letter: char| {
            crate::graphics::font::width("sans-serif", false, 20.0, &letter.to_string()) > 0.0
        };
        let special = self.0.name.chars().filter(|letter| *letter > '\u{ff}');
        special.take(3).all(has_letters)
    }

    fn table(self) -> &'static HashMap<&'static str, &'static str> {
        type Table = HashMap<&'static str, &'static str>;
        static TABLES: OnceLock<Vec<OnceLock<Table>>> = OnceLock::new();
        let tables = TABLES.get_or_init(|| LANGUAGES.iter().map(|_| OnceLock::new()).collect());
        let place = LANGUAGES.iter().position(|words| words.code == self.0.code);
        tables[place.unwrap_or(0)].get_or_init(|| {
            let english = LANGUAGES[0].lines.lines();
            english.zip(self.0.lines.lines()).collect()
        })
    }
}

#[cfg(target_os = "macos")]
fn wanted_by_the_system() -> Vec<String> {
    use crate::apple::objc::{class, in_a_pool, send, text_of, Id};
    in_a_pool(|| unsafe {
        let languages = send!(class("NSLocale"), "preferredLanguages", () -> Id);
        let count = send!(languages, "count", () -> usize);
        (0..count)
            .map(|place| text_of(send!(languages, "objectAtIndex:", (usize) -> Id, place)))
            .collect()
    })
}

#[cfg(not(target_os = "macos"))]
pub fn wanted_by_the_system() -> Vec<String> {
    wanted_by(|name| std::env::var(name).ok())
}

#[cfg(not(target_os = "macos"))]
fn wanted_by(value_of: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let main = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(&value_of)
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    let without_letters = main.split(['.', '@']).next().unwrap_or("");
    if matches!(without_letters, "" | "C" | "POSIX") {
        return vec![];
    }
    let list = value_of("LANGUAGE").unwrap_or_default();
    let mut wanted: Vec<String> = vec![];
    for locale in list.split(':').chain([&*main]) {
        let locale = locale.split(['.', '@']).next().unwrap_or("");
        let locale = locale.replace('_', "-");
        if !matches!(&*locale, "" | "C" | "POSIX") && !wanted.contains(&locale) {
            wanted.push(locale);
        }
    }
    wanted
}

static CHOSEN: AtomicUsize = AtomicUsize::new(0);

pub fn choose(language: Option<Language>) {
    let language = match language {
        Some(language) if language.can_be_written() => language,
        Some(_) => USUAL,
        None => Language::of_the_system(),
    };
    let place = Language::all().position(|other| other == language);
    CHOSEN.store(place.unwrap_or(0), Relaxed);
}

pub fn chosen() -> Language {
    Language(&LANGUAGES[CHOSEN.load(Relaxed)])
}

pub fn translated(text: &str) -> &str {
    let place = CHOSEN.load(Relaxed);
    if place == 0 {
        return text;
    }
    let table = Language(&LANGUAGES[place]).table();
    match table.get(text) {
        Some(translation) if !translation.is_empty() => translation,
        _ => text,
    }
}

pub fn filled(text: &str, values: &[&dyn Display]) -> String {
    let mut result = String::with_capacity(text.len() + 16);
    let mut values_in_order = values.iter();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        result.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('}') else {
            return result + &rest[start..];
        };
        let place = &rest[start + 1..start + end];
        let value = match place.parse::<usize>() {
            Ok(place) => values.get(place),
            Err(_) => values_in_order.next(),
        };
        if let Some(value) = value {
            write!(result, "{value}").ok();
        }
        rest = &rest[start + end + 1..];
    }
    result + rest
}

macro_rules! say {
    ($text:literal) => {
        $crate::words::translated($text).to_string()
    };
    ($text:literal, $($value:expr),+ $(,)?) => {
        $crate::words::filled($crate::words::translated($text), &[$(&$value),+])
    };
}

pub(crate) use say;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn places(text: &str) -> usize {
        text.matches('{').count()
    }

    #[test]
    fn every_language_has_every_text() {
        let english: Vec<_> = LANGUAGES[0].lines.lines().collect();
        for words in LANGUAGES {
            let lines: Vec<_> = words.lines.lines().collect();
            assert_eq!(lines.len(), english.len(), "{}", words.code);
            for (line, english) in lines.iter().zip(&english) {
                assert!(!line.is_empty(), "{}: {english}", words.code);
                assert_eq!(places(line), places(english), "{}: {line}", words.code);
            }
        }
    }

    fn texts_in(source: &str) -> Vec<String> {
        let mut texts = vec![];
        for start in ["say!(", "translated("] {
            for (at, _) in source.match_indices(start) {
                let rest = source[at + start.len()..].trim_start();
                let Some(rest) = rest.strip_prefix('"') else {
                    continue;
                };
                let mut text = String::new();
                let mut letters = rest.chars();
                while let Some(letter) = letters.next() {
                    match letter {
                        '"' => break,
                        '\\' => match letters.next() {
                            Some('\n') => {
                                let rest = letters.as_str().trim_start();
                                letters = rest.chars();
                            }
                            Some(letter) => text.push(letter),
                            None => break,
                        },
                        letter => text.push(letter),
                    }
                }
                texts.push(text);
            }
        }
        texts
    }

    fn look_into(folder: &Path, missing: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if !path.ends_with("words") {
                    look_into(&path, missing);
                }
            } else if path.extension().is_some_and(|kind| kind == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                let known = |text: &String| LANGUAGES[0].lines.lines().any(|line| line == text);
                missing.extend(texts_in(&source).into_iter().filter(|text| !known(text)));
            }
        }
    }

    #[test]
    fn every_text_of_the_program_is_in_the_list() {
        let mut missing = vec![];
        look_into(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut missing,
        );
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "not in en.txt:\n{}", missing.join("\n"));
    }

    #[test]
    fn locales() {
        let code = |locale| Language::for_locale(locale).map(Language::code);
        assert_eq!(code("en_US.UTF-8"), Some("en"));
        assert_eq!(code("C.UTF-8"), None);
        assert_eq!(code("xx"), None);
        assert_eq!(code(""), None);
        assert_eq!(code("de_AT.UTF-8@euro"), Some("de"));
        assert_eq!(code("pt_PT"), Some("pt-BR"));
        assert_eq!(code("zh-Hant-HK"), Some("zh-TW"));
        assert_eq!(code("zh_CN.UTF-8"), Some("zh-CN"));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn languages_the_system_asks_for() {
        let wanted = |values: &[(&str, &str)]| {
            let value = |name: &str| {
                let found = values.iter().find(|(other, _)| *other == name);
                found.map(|(_, value)| value.to_string())
            };
            super::wanted_by(value).join(" ")
        };
        assert_eq!(wanted(&[]), "");
        assert_eq!(wanted(&[("LANG", "de_DE.UTF-8")]), "de-DE");
        assert_eq!(wanted(&[("LC_ALL", ""), ("LANG", "pt_BR")]), "pt-BR");
        assert_eq!(
            wanted(&[("LC_MESSAGES", "ja_JP"), ("LANG", "de_DE")]),
            "ja-JP"
        );
        let list = ("LANGUAGE", "sv:de_DE:en");
        assert_eq!(wanted(&[list, ("LANG", "de_DE.UTF-8")]), "sv de-DE en");
        assert_eq!(wanted(&[list, ("LANG", "C.UTF-8")]), "");
    }

    #[test]
    fn values_in_texts() {
        assert_eq!(filled("{} of {}", &[&3, &"x"]), "3 of x");
        assert_eq!(filled("{1} von {0}", &[&3, &"x"]), "x von 3");
        assert_eq!(filled("nothing", &[]), "nothing");
        assert_eq!(filled("{} {", &[&1]), "1 {");
    }
}
