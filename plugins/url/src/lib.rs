use uclip_patterns::links;
use uclip_plugin_sdk::PluginError::{self, InvalidInput, LimitExceeded};
uclip_plugin_sdk::text_plugin!(256 * 1024, convert);

fn decode(input: &str, form: bool) -> Result<String, PluginError> {
    let mut bytes = input.bytes();
    let mut out = Vec::new();
    while let Some(b) = bytes.next() {
        out.push(match b {
            b'%' => {
                let mut digit = || {
                    bytes
                        .next()
                        .and_then(|v| (v as char).to_digit(16))
                        .ok_or(InvalidInput)
                };
                (digit()? * 16 + digit()?) as u8
            }
            b'+' if form => b' ',
            c => c,
        });
    }
    String::from_utf8(out).map_err(|_| InvalidInput)
}

fn clean(url: &str, out: &mut String) {
    let (head, fragment) = url.split_at(url.find('#').unwrap_or(url.len()));
    if let Some((base, query)) = head.split_once('?') {
        out.push_str(base);
        let mut sep = '?';
        for pair in query.split('&') {
            let key = pair.split_once('=').map_or(pair, |p| p.0);
            if let Ok(key) = decode(key, true) {
                let key = key.to_ascii_lowercase();
                if key.starts_with("utm_")
                    || matches!(
                        key.as_str(),
                        "gclid"
                            | "fbclid"
                            | "msclkid"
                            | "dclid"
                            | "mc_cid"
                            | "mc_eid"
                            | "igshid"
                            | "ttclid"
                            | "twclid"
                            | "yclid"
                            | "gbraid"
                            | "wbraid"
                    )
                {
                    continue;
                }
            }
            out.push(sep);
            out.push_str(pair);
            sep = '&';
        }
    } else {
        out.push_str(head);
    }
    out.push_str(fragment);
}

fn convert(action: i32, input: &str) -> Result<String, PluginError> {
    let mut out = String::new();
    match action {
        0 | 1 => {
            let mut remaining = input;
            let mut found = false;
            for url in links(input) {
                if action == 0 {
                    let (before, after) = remaining.split_once(url).ok_or(InvalidInput)?;
                    out.push_str(before);
                    clean(url, &mut out);
                    remaining = after;
                } else {
                    if found {
                        out.push('\n');
                    }
                    out.push_str(url);
                }
                found = true;
            }
            if !found {
                return Err(InvalidInput);
            }
            if action == 0 {
                out.push_str(remaining);
            }
        }
        2 => {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            for b in input.bytes() {
                if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                    out.push(b as char)
                } else {
                    out.push('%');
                    out.push(HEX[(b >> 4) as usize] as char);
                    out.push(HEX[(b & 15) as usize] as char);
                }
            }
        }
        3 => return decode(input, false),
        4 => {
            let text = input.trim().split('#').next().unwrap_or_default();
            let query = if let Some((_, q)) = text.split_once('?') {
                q
            } else if text.contains("://") {
                return Err(InvalidInput);
            } else {
                text
            };
            let mut pairs = Vec::new();
            for pair in query.split('&').filter(|p| !p.is_empty()) {
                if pairs.len() >= 10000 {
                    return Err(LimitExceeded);
                }
                let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
                pairs.push([decode(k, true)?, decode(v, true)?]);
            }
            if pairs.is_empty() {
                return Err(InvalidInput);
            }
            return serde_json::to_string(&pairs).map_err(|_| InvalidInput);
        }
        _ => return Err(InvalidInput),
    }
    Ok(out)
}
