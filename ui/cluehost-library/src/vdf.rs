//! Valve's KeyValues text format (`libraryfolders.vdf`, `appmanifest_*.acf`): quoted keys,
//! quoted values or `{ … }` blocks, `//` comments. Malformed tails are ignored.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Vdf {
    Value(String),
    Block(Vec<(String, Vdf)>),
}

impl Vdf {
    /// The child with this key, case-insensitively (Valve's files mix cases).
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Block(items) => items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Vdf::Value(_) => None,
        }
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Vdf::Value(v) => Some(v),
            Vdf::Block(_) => None,
        }
    }

    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Block(items) => items,
            Vdf::Value(_) => &[],
        }
    }

    /// Follows a path of keys.
    pub fn path(&self, keys: &[&str]) -> Option<&Vdf> {
        keys.iter().try_fold(self, |node, k| node.get(k))
    }

    /// A block as a map of its string values (handy in tests).
    pub fn values(&self) -> BTreeMap<String, String> {
        self.entries()
            .iter()
            .filter_map(|(k, v)| match v {
                Vdf::Value(s) => Some((k.clone(), s.clone())),
                Vdf::Block(_) => None,
            })
            .collect()
    }
}

enum Tok {
    Str(String),
    Open,
    Close,
}

fn tokens(text: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(other) => s.push(other),
                            None => break,
                        },
                        other => s.push(other),
                    }
                }
                out.push(Tok::Str(s));
            }
            '{' => out.push(Tok::Open),
            '}' => out.push(Tok::Close),
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            c if c.is_whitespace() => {}
            // Unquoted tokens (rare): read to whitespace or a brace.
            c => {
                let mut s = String::from(c);
                while let Some(&n) = chars.peek() {
                    if n.is_whitespace() || n == '{' || n == '}' || n == '"' {
                        break;
                    }
                    s.push(n);
                    chars.next();
                }
                out.push(Tok::Str(s));
            }
        }
    }
    out
}

fn block(toks: &[Tok], at: &mut usize) -> Vec<(String, Vdf)> {
    let mut items = Vec::new();
    while *at < toks.len() {
        match &toks[*at] {
            Tok::Close => {
                *at += 1;
                break;
            }
            Tok::Open => {
                // A block without a key: skip it.
                *at += 1;
                block(toks, at);
            }
            Tok::Str(key) => {
                *at += 1;
                match toks.get(*at) {
                    Some(Tok::Str(v)) => {
                        items.push((key.clone(), Vdf::Value(v.clone())));
                        *at += 1;
                    }
                    Some(Tok::Open) => {
                        *at += 1;
                        let inner = block(toks, at);
                        items.push((key.clone(), Vdf::Block(inner)));
                    }
                    Some(Tok::Close) | None => break,
                }
            }
        }
    }
    items
}

/// Parses a whole file into a root block.
pub fn parse(text: &str) -> Vdf {
    let toks = tokens(text);
    let mut at = 0;
    let mut items = Vec::new();
    while at < toks.len() {
        let before = at;
        items.extend(block(&toks, &mut at));
        if at == before {
            at += 1;
        }
    }
    Vdf::Block(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_library_folders() {
        let text = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"apps"
		{
			"228980"		"1234"
		}
	}
	"1"   // second library
	{
		"path"		"D:\\SteamLibrary"
	}
}
"#;
        let v = parse(text);
        let lf = v.get("LibraryFolders").unwrap();
        assert_eq!(lf.entries().len(), 2);
        assert_eq!(lf.path(&["0", "path"]).and_then(|n| match n {
            Vdf::Value(s) => Some(s.as_str()),
            _ => None,
        }), Some("C:\\Program Files (x86)\\Steam"));
        assert_eq!(lf.get("1").unwrap().str("path"), Some("D:\\SteamLibrary"));
        assert_eq!(lf.path(&["0", "apps"]).unwrap().values().get("228980").map(String::as_str), Some("1234"));
    }

    #[test]
    fn parses_escapes_and_survives_garbage() {
        let v = parse("\"a\" { \"q\" \"say \\\"hi\\\"\" \"n\" \"x\\ty\" } } } \"dangling\"");
        let a = v.get("a").unwrap();
        assert_eq!(a.str("q"), Some("say \"hi\""));
        assert_eq!(a.str("n"), Some("x\ty"));
        assert!(parse("").entries().is_empty());
        assert!(parse("{{{").entries().is_empty());
    }
}
