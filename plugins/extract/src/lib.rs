use std::net::{IpAddr, SocketAddr};
use uclip_patterns::{links, matches, EMAIL, MOBILE};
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
    let value = text
        .trim_matches(['[', ']'])
        .strip_prefix(':')
        .filter(|_| !text.starts_with("::"))
        .unwrap_or(text.trim_matches(['[', ']']));
    value.parse::<IpAddr>().ok().map(|_| value)
}

fn extract(action: i32, text: &str) -> Result<String, PluginError> {
    Ok(match action {
        0 => join(matches(EMAIL, text)),
        1 => join(matches(MOBILE, text)),
        2 => join(
            text.split(|c: char| !(c.is_ascii_hexdigit() || ".:[]".contains(c)))
                .filter_map(ip),
        ),
        3 => join(links(text)),
        4 => join(matches(
            r"[+-]?[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?",
            text,
        )),
        _ => return Err(InvalidInput),
    })
}
