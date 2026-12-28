//! What was copied, and what of it is remembered.

mod history;
mod pins;
mod saver;

pub use history::{Entry, History};
pub use saver::Saver;

use std::net::{Ipv4Addr, Ipv6Addr};
use winfinite_platform::clipboard::Copied;

/// In letters. Longer ones are more likely to be data than something to open.
const LONGEST_LINK: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Text,
    /// A text that is a web address and nothing else.
    Link,
    Picture,
    Files,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Text, Kind::Link, Kind::Picture, Kind::Files];

    pub fn of(content: &Copied) -> Kind {
        match content {
            Copied::Text(text) if host(text).is_some() => Kind::Link,
            Copied::Text(_) => Kind::Text,
            Copied::Picture(_) => Kind::Picture,
            Copied::Files(_) => Kind::Files,
        }
    }
}

/// The host of a web address, such as `github.com`. Nothing for any other text, and for addresses
/// that are written to look like another one.
pub fn host(text: &str) -> Option<String> {
    let after = |scheme: &str| {
        let start = text.get(..scheme.len())?;
        let is_same = start.eq_ignore_ascii_case(scheme);
        is_same.then(|| &text[scheme.len()..])
    };
    let rest = after("https://").or_else(|| after("http://"))?;
    if text.chars().nth(LONGEST_LINK).is_some() || !text.chars().all(is_plain) {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, port) = split_port(&rest[..end])?;
    let is_port = |port: &str| {
        port.bytes().all(|digit| digit.is_ascii_digit()) && port.parse::<u16>().is_ok()
    };
    let is_host = match host.strip_prefix('[') {
        Some(address) => address.strip_suffix(']')?.parse::<Ipv6Addr>().is_ok(),
        None => is_name(host),
    };
    (is_host && port.is_none_or(is_port)).then(|| host.to_lowercase())
}

/// Browsers read a backslash as a slash, so what follows it isn't what it seems to be.
fn is_plain(letter: char) -> bool {
    let is_hidden = matches!(letter,
        '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}'
        | '\u{feff}');
    !(letter.is_whitespace() || letter.is_control() || is_hidden || letter == '\\')
}

fn split_port(authority: &str) -> Option<(&str, Option<&str>)> {
    let from = if authority.starts_with('[') {
        authority.find(']')?
    } else {
        0
    };
    Some(match authority[from..].find(':') {
        Some(at) => (&authority[..from + at], Some(&authority[from + at + 1..])),
        None => (authority, None),
    })
}

/// This leaves out names and passwords in front of the host, which hide where a link leads.
fn is_name(host: &str) -> bool {
    let is_letter = |letter: char| letter.is_alphanumeric() || matches!(letter, '-' | '_');
    let is_part = |part: &str| (1..=63).contains(&part.len()) && part.chars().all(is_letter);
    let last = host.rsplit('.').next().unwrap_or(host);
    let is_number = last.bytes().all(|digit| digit.is_ascii_digit());
    host.len() <= 253
        && host.split('.').all(is_part)
        && (!is_number || host.parse::<Ipv4Addr>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_links() {
        let cases = [
            ("https://github.com", "github.com"),
            ("http://GitHub.com/a/b?c=d&e=%20#f", "github.com"),
            ("HTTPS://www.example.co.uk:8443/", "www.example.co.uk"),
            ("https://example.com?q=1@2", "example.com"),
            ("http://localhost:3000", "localhost"),
            ("http://127.0.0.1/x", "127.0.0.1"),
            ("http://[::1]:80/x", "[::1]"),
            ("https://münchen.de/straße", "münchen.de"),
            ("https://例え.jp/パス", "例え.jp"),
        ];
        for (text, expected) in cases {
            assert_eq!(host(text).as_deref(), Some(expected), "{text}");
            assert_eq!(Kind::of(&Copied::Text(text.to_owned())), Kind::Link);
        }
    }

    #[test]
    fn everything_else_is_text() {
        let cases = [
            "",
            "github.com",
            "https://",
            "https:///path",
            "https:github.com",
            "ftp://example.com",
            "file:///C:/Windows",
            "javascript:alert(1)",
            "see https://github.com",
            "https://github.com and more",
            "https://github.com\n",
            " https://github.com",
            "https://github.com\nhttps://example.com",
            "https://github.com@evil.example/",
            "https://name:word@example.com",
            "https://github.com\\@evil.example",
            "https://exam\u{202e}ple.com",
            "https://example.com/\u{200b}",
            "https://example..com",
            "https://.com",
            "https://exa%6dple.com",
            "https://example.com:",
            "https://example.com:+80",
            "https://example.com:99999",
            "https://1.2.3",
            "https://1.2.3.400",
            "http://[::1",
            "http://[nothing]",
            "http://[::1]x",
            "https://\u{0}",
            "é://",
        ];
        for text in cases {
            assert_eq!(host(text), None, "{text:?}");
            assert_eq!(Kind::of(&Copied::Text(text.to_owned())), Kind::Text);
        }
    }

    #[test]
    fn only_short_addresses_are_links() {
        let address = |length: usize| format!("https://a.b/{}", "ü".repeat(length - 12));
        assert!(host(&address(LONGEST_LINK)).is_some());
        assert_eq!(host(&address(LONGEST_LINK + 1)), None);
        assert_eq!(host(&format!("https://{}.com", "a".repeat(64))), None);
        assert_eq!(host(&format!("https://{}com", "a.".repeat(130))), None);
    }
}
