#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Flag(bool),
    Number(f64),
    Text(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
}

const DEEPEST: usize = 64;

impl Json {
    pub fn read(text: &str) -> Option<Json> {
        let mut reader = Reader { rest: text };
        let value = reader.value(0)?;
        reader.skip();
        reader.rest.is_empty().then_some(value)
    }

    pub fn get(&self, key: &str) -> &Json {
        match self {
            Json::Map(pairs) => pairs
                .iter()
                .find(|(name, _)| name == key)
                .map_or(&Json::Null, |(_, value)| value),
            _ => &Json::Null,
        }
    }

    pub fn list(&self) -> &[Json] {
        match self {
            Json::List(list) => list,
            _ => &[],
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Json::Text(text) => text,
            _ => "",
        }
    }

    pub fn number(&self) -> f64 {
        match self {
            Json::Number(number) => *number,
            _ => 0.0,
        }
    }
}

struct Reader<'a> {
    rest: &'a str,
}

impl Reader<'_> {
    fn skip(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\n', '\r', '\t']);
    }

    fn take(&mut self, word: &str) -> bool {
        self.skip();
        let rest = self.rest.strip_prefix(word);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > DEEPEST {
            return None;
        }
        Some(if self.take("null") {
            Json::Null
        } else if self.take("true") {
            Json::Flag(true)
        } else if self.take("false") {
            Json::Flag(false)
        } else if self.take("\"") {
            Json::Text(self.string()?)
        } else if self.take("[") {
            Json::List(self.series("]", |reader| reader.value(depth + 1))?)
        } else if self.take("{") {
            Json::Map(self.series("}", |reader| {
                let name = reader.take("\"").then(|| reader.string())??;
                let value = reader.take(":").then(|| reader.value(depth + 1))??;
                Some((name, value))
            })?)
        } else {
            let end = self
                .rest
                .find(|letter: char| !"+-.eE0123456789".contains(letter))
                .unwrap_or(self.rest.len());
            let (number, rest) = self.rest.split_at(end);
            self.rest = rest;
            Json::Number(number.parse().ok()?)
        })
    }

    fn series<T>(
        &mut self,
        end: &str,
        mut next: impl FnMut(&mut Self) -> Option<T>,
    ) -> Option<Vec<T>> {
        let mut list = vec![];
        if self.take(end) {
            return Some(list);
        }
        loop {
            list.push(next(self)?);
            if self.take(end) {
                return Some(list);
            }
            if !self.take(",") {
                return None;
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        let mut text = String::new();
        loop {
            let end = self.rest.find(['"', '\\'])?;
            text.push_str(&self.rest[..end]);
            let ends = self.rest[end..].starts_with('"');
            self.rest = &self.rest[end + 1..];
            if ends {
                return Some(text);
            }
            let letter = self.rest.chars().next()?;
            self.rest = &self.rest[letter.len_utf8()..];
            text.push(match letter {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'b' => '\u{8}',
                'f' => '\u{c}',
                'u' => self.unicode()?,
                other => other,
            });
        }
    }

    fn unicode(&mut self) -> Option<char> {
        let first = self.hex()?;
        let pair = (0xd800..0xdc00).contains(&first) && self.rest.starts_with("\\u");
        let code = if pair {
            self.rest = &self.rest[2..];
            0x10000 + ((first - 0xd800) << 10) + (self.hex()? & 0x3ff)
        } else {
            first
        };
        Some(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    fn hex(&mut self) -> Option<u32> {
        let digits = self.rest.get(..4)?;
        self.rest = &self.rest[4..];
        u32::from_str_radix(digits, 16).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_servers_send() {
        let json = Json::read(
            r#" {"data":[{"name":"A \"b\" \u00e9 \ud83c\udf84\n","playing":3,"ping":-4.5e1,
                "owner":null,"open":true,"players":[]}, {}],"next":""} "#,
        )
        .unwrap();
        let first = &json.get("data").list()[0];
        assert_eq!(first.get("name").text(), "A \"b\" é 🎄\n");
        assert_eq!(first.get("playing").number(), 3.0);
        assert_eq!(first.get("ping").number(), -45.0);
        assert_eq!(first.get("open"), &Json::Flag(true));
        assert_eq!(first.get("owner").get("name").text(), "");
        assert_eq!(first.get("players").list().len(), 0);
        assert_eq!(json.get("data").list().len(), 2);
    }

    #[test]
    fn refuses_what_is_broken() {
        let deep = "[".repeat(5000);
        for text in [
            "", "{", "[1,]", "{\"a\"}", "nul", "1 2", "\"a", "\"\\u12", &deep,
        ] {
            assert_eq!(Json::read(text), None, "{text:.20}");
        }
    }
}
