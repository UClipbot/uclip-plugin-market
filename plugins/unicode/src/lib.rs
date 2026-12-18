use std::fmt::Write;
use uclip_plugin_sdk::PluginError::{self, InvalidInput};
uclip_plugin_sdk::text_plugin!(256 * 1024, convert);

fn unescape(input: &str) -> Result<String, PluginError> {
    let mut words = input.encode_utf16().peekable();
    let mut output = Vec::new();
    while let Some(c) = words.next() {
        if c == 92 {
            match words.peek() {
                Some(92) => {
                    words.next();
                }
                Some(117) => {
                    words.next();
                    let mut code = 0;
                    for _ in 0..4 {
                        let digit = char::from_u32(words.next().ok_or(InvalidInput)? as u32)
                            .and_then(|c| c.to_digit(16))
                            .ok_or(InvalidInput)?;
                        code = (code << 4) | digit as u16;
                    }
                    output.push(code);
                    continue;
                }
                _ => {}
            }
        }
        output.push(c);
    }
    String::from_utf16(&output).map_err(|_| InvalidInput)
}

fn convert(action: i32, input: &str) -> Result<String, PluginError> {
    let mut out = String::new();
    match action {
        0 => {
            for unit in input.encode_utf16() {
                match unit {
                    92 => out.push_str("\\\\"),
                    0..=127 => out.push(unit as u8 as char),
                    _ => write!(out, "\\u{unit:04X}").unwrap(),
                }
            }
        }
        1 => return unescape(input),
        2 => {
            for c in input.chars() {
                match c {
                    '&' => out.push_str("&amp;"),
                    '<' => out.push_str("&lt;"),
                    '>' => out.push_str("&gt;"),
                    '"' => out.push_str("&quot;"),
                    '\'' => out.push_str("&#39;"),
                    c if c.is_ascii() => out.push(c),
                    _ => write!(out, "&#x{:X};", c as u32).unwrap(),
                }
            }
        }
        3 => return Ok(html_escape::decode_html_entities(input).into_owned()),
        4 => {
            for byte in input.bytes() {
                if !out.is_empty() {
                    out.push(' ');
                }
                write!(out, "{byte:02X}").unwrap();
            }
        }
        5 => {
            let mut bytes = Vec::new();
            for block in input.split_whitespace() {
                if block.len() % 2 != 0 || !block.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(InvalidInput);
                }
                for i in (0..block.len()).step_by(2) {
                    bytes.push(u8::from_str_radix(&block[i..i + 2], 16).map_err(|_| InvalidInput)?);
                }
            }
            return String::from_utf8(bytes).map_err(|_| InvalidInput);
        }
        _ => return Err(InvalidInput),
    }
    Ok(out)
}
