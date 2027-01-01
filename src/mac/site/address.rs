const SITES: [&str; 3] = [
    "https://www.roblox.com/",
    "https://web.roblox.com/",
    "https://roblox.com/",
];
pub const ME: u64 = 0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Circle {
    Friends,
    Followers,
    Following,
    Requests,
}

impl Circle {
    fn word(self) -> &'static str {
        match self {
            Circle::Friends => "friends",
            Circle::Followers => "followers",
            Circle::Following => "following",
            Circle::Requests => "friend-requests",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Things {
    All,
    Asset(u32),
    Bundle(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Where {
    Profile(u64),
    People(u64, Circle),
    Search(String),
    Inventory(u64, Things),
    Favorites(u64),
    Game(u64),
    Store(u64),
    Servers(u64),
    Group(u64),
    Groups(u64),
}

fn is_language(step: &str) -> bool {
    let mut parts = step.split('-');
    let all_letters = |part: &str| part.len() == 2 && part.chars().all(|c| c.is_ascii_alphabetic());
    parts.next().is_some_and(all_letters)
        && parts.next().is_none_or(all_letters)
        && parts.next().is_none()
}

pub fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let code = bytes
            .get(at + 1..at + 3)
            .filter(|_| bytes[at] == b'%')
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        match code {
            Some(code) => {
                result.push(code);
                at += 3;
            }
            None => {
                result.push(if bytes[at] == b'+' { b' ' } else { bytes[at] });
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&result).into_owned()
}

pub fn encoded(text: &str) -> String {
    let mut result = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            result.push(byte as char);
        } else {
            result += &format!("%{byte:02X}");
        }
    }
    result
}

impl Where {
    pub fn has_extras(&self) -> bool {
        matches!(self, Where::Profile(_) | Where::Game(_) | Where::Group(_))
    }

    pub fn read(page: &str) -> Option<Where> {
        let rest = SITES.iter().find_map(|site| page.strip_prefix(site))?;
        let (rest, mark) = rest.split_once('#').unwrap_or((rest, ""));
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let mark = mark.trim_start_matches(['!', '/']);
        let mark = mark.split(['?', '/']).next().unwrap_or("");
        let steps: Vec<&str> = path.split('/').filter(|step| !step.is_empty()).collect();
        Where::find(&steps, query, mark).or_else(|| {
            let (first, rest) = steps.split_first()?;
            is_language(first).then(|| Where::find(rest, query, mark))?
        })
    }

    fn find(steps: &[&str], query: &str, mark: &str) -> Option<Where> {
        let circle = match mark {
            "followers" => Circle::Followers,
            "following" => Circle::Following,
            "friend-requests" => Circle::Requests,
            _ => Circle::Friends,
        };
        let id = |step: &str| step.parse::<u64>().ok().filter(|id| *id != 0);
        Some(match steps {
            ["users", "profile"] => Where::Profile(ME),
            ["users", "friends"] => Where::People(ME, circle),
            ["users", "inventory"] => Where::Inventory(ME, Things::All),
            ["users", "favorites"] => Where::Favorites(ME),
            ["users", user, "profile"] => Where::Profile(id(user)?),
            ["users", user, "friends"] => Where::People(id(user)?, circle),
            ["users", user, "inventory", ..] => Where::Inventory(id(user)?, Things::All),
            ["users", user, "favorites", ..] => Where::Favorites(id(user)?),
            ["search", "users"] => {
                let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
                let word = pairs.find(|(name, _)| name.eq_ignore_ascii_case("keyword"));
                Where::Search(decoded(word.map_or("", |(_, word)| word)))
            }
            ["games", "servers-section" | "servers-section-preopen-create-vip", game] => {
                Where::Servers(id(game)?)
            }
            ["games", "store-section", game] => Where::Store(id(game)?),
            ["games", place] | ["games", place, _] => Where::Game(id(place)?),
            ["communities" | "groups", group, ..] if !["store", "forums"].contains(&mark) => {
                Where::Group(id(group)?)
            }
            ["my", "communities" | "groups"] => Where::Groups(ME),
            _ => return None,
        })
    }

    pub fn address(&self) -> String {
        let user = |id: &u64, page: &str| match *id {
            ME => format!("users/{page}"),
            id => format!("users/{id}/{page}"),
        };
        let path = match self {
            Where::Profile(id) => user(id, "profile"),
            Where::People(id, circle) => format!("{}#!/{}", user(id, "friends"), circle.word()),
            Where::Search(word) => format!("search/users?keyword={}", encoded(word)),
            Where::Inventory(id, _) => user(id, "inventory"),
            Where::Favorites(id) => user(id, "favorites"),
            Where::Game(place) => format!("games/{place}"),
            Where::Store(game) => format!("games/store-section/{game}"),
            Where::Servers(game) => format!("games/servers-section/{game}"),
            Where::Group(id) => format!("communities/{id}"),
            Where::Groups(ME) => "my/communities".into(),
            Where::Groups(id) => user(id, "profile"),
        };
        format!("{}{path}", SITES[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_that_yx_draws_itself() {
        for (page, wanted) in [
            ("users/15/profile", Some(Where::Profile(15))),
            ("de/users/15/profile?x=1", Some(Where::Profile(15))),
            ("pt-br/users/15/profile/", Some(Where::Profile(15))),
            ("users/profile", Some(Where::Profile(ME))),
            ("users/15/friends", Some(Where::People(15, Circle::Friends))),
            (
                "users/15/friends#!/followers",
                Some(Where::People(15, Circle::Followers)),
            ),
            (
                "users/friends#!/friend-requests",
                Some(Where::People(ME, Circle::Requests)),
            ),
            (
                "users/15/inventory/#!/hats",
                Some(Where::Inventory(15, Things::All)),
            ),
            ("users/15/favorites#!/places", Some(Where::Favorites(15))),
            (
                "search/users?keyword=two+words%21",
                Some(Where::Search("two words!".into())),
            ),
            ("games/servers-section/123", Some(Where::Servers(123))),
            (
                "games/servers-section-preopen-create-vip/9/",
                Some(Where::Servers(9)),
            ),
            ("games/servers-section/x", None),
            ("games/store-section/123", Some(Where::Store(123))),
            ("games/123/a-name", Some(Where::Game(123))),
            ("communities/7/Roblox", Some(Where::Group(7))),
            ("groups/7", Some(Where::Group(7))),
            ("communities/7#!/forums/1", None),
            ("my/communities", Some(Where::Groups(ME))),
            ("users/0/profile", None),
            ("catalog/1", None),
            ("login", None),
        ] {
            assert_eq!(
                Where::read(&format!("{}{page}", SITES[0])),
                wanted,
                "{page}"
            );
        }
        assert_eq!(Where::read("https://example.org/users/1/profile"), None);
    }

    #[test]
    fn addresses_can_be_read_again() {
        for page in [
            Where::Profile(5),
            Where::People(5, Circle::Following),
            Where::People(ME, Circle::Requests),
            Where::Search("a b&c=ö".into()),
            Where::Inventory(5, Things::All),
            Where::Favorites(ME),
            Where::Game(5),
            Where::Store(5),
            Where::Servers(5),
            Where::Group(5),
            Where::Groups(ME),
        ] {
            assert_eq!(Where::read(&page.address()), Some(page));
        }
    }
}
