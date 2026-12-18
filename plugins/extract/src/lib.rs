use std::net::{IpAddr, SocketAddr};
use uclip_patterns::{emails, links, MOBILE};
use uclip_plugin_sdk::PluginError::{self, InvalidInput};

uclip_plugin_sdk::text_plugin!(128 * 1024, extract);

fn join<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for part in parts {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(part);
    }
    out
}

fn ip(token: &str) -> Option<&str> {
    let text = token.trim_matches('.');
    if text.parse::<IpAddr>().is_ok() {
        return Some(text);
    }
    if text.parse::<SocketAddr>().is_ok() {
        return Some(text.rsplit_once(':')?.0.trim_matches(['[', ']']));
    }
    let text = text.trim_matches(['[', ']']);
    let value = text
        .strip_prefix(':')
        .filter(|_| !text.starts_with("::"))
        .unwrap_or(text);
    value.parse::<IpAddr>().ok().map(|_| value)
}

fn numbers(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        let first = text.find(|c: char| c.is_ascii_digit())?;
        let mut start = first;
        if first > 0 && matches!(text.as_bytes()[first - 1], b'+' | b'-') {
            start -= 1;
        }
        let bytes = text.as_bytes();
        let digits = |mut at: usize| {
            while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            at
        };
        let mut end = digits(first);
        if bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
            end = digits(end + 1);
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let exp = end + 1 + usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
            if bytes.get(exp).is_some_and(u8::is_ascii_digit) {
                end = digits(exp);
            }
        }
        let found = &text[start..end];
        text = &text[end..];
        Some(found)
    })
}

fn extract(action: i32, text: &str) -> Result<String, PluginError> {
    Ok(match action {
        0 => join(emails(text).map(|range| &text[range])),
        1 => join(
            regex_lite::Regex::new(MOBILE)
                .map_err(|_| InvalidInput)?
                .find_iter(text)
                .map(|m| m.as_str()),
        ),
        2 => join(
            text.split(|c: char| !(c.is_ascii_hexdigit() || ".:[]".contains(c)))
                .filter_map(ip),
        ),
        3 => join(links(text)),
        4 => join(numbers(text)),
        _ => return Err(InvalidInput),
    })
}
