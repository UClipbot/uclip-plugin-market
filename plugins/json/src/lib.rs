use uclip_plugin_sdk::PluginError::{self, InvalidInput, LimitExceeded};

uclip_plugin_sdk::text_plugin!(1024 * 1024, convert);

fn convert(action: i32, input: &str) -> Result<String, PluginError> {
    if action == 2 {
        return serde_json::to_string(input).map_err(|_| InvalidInput);
    }
    let json = input.strip_prefix('\u{feff}').unwrap_or(input);
    if action == 3 {
        return serde_json::from_str::<String>(json).map_err(|_| InvalidInput);
    }
    if !matches!(action, 0 | 1 | 4) {
        return Err(InvalidInput);
    }
    // Validate syntax without deserializing into a map. Re-serializing a map
    // would remove duplicate keys and could alter the spelling of numbers.
    let mut quoted = false;
    let mut escape = false;
    let mut depth = 0usize;
    for b in json.bytes() {
        if escape {
            escape = false;
            continue;
        }
        match b {
            b'\\' if quoted => escape = true,
            b'"' => quoted = !quoted,
            b'{' | b'[' if !quoted => {
                depth += 1;
                if depth > 96 {
                    return Err(LimitExceeded);
                }
            }
            b'}' | b']' if !quoted => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    let valid = serde_json::from_str::<serde::de::IgnoredAny>(json);
    if action == 4 {
        return Ok(match valid {
            Ok(_) => "JSON ✓".to_owned(),
            Err(error) => format!("JSON ✗ ({}, {})", error.line(), error.column()),
        });
    }
    valid.map_err(|_| InvalidInput)?;
    let pretty = action == 0;
    let mut result = String::with_capacity(input.len());
    let mut depth = 0;
    let mut previous = None;
    let mut string = false;
    let mut escaped = false;
    for ch in json.chars() {
        if string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                string = false;
            }
        } else {
            if ch.is_ascii_whitespace() {
                continue;
            }
            let close = matches!(ch, '}' | ']');
            if close {
                depth -= 1;
            }
            let open_before = matches!(previous, Some('{' | '['));
            if pretty && ((open_before != close) || previous == Some(',')) {
                result.push('\n');
                for _ in 0..depth {
                    result.push_str("  ");
                }
            }
            if pretty && previous == Some(':') {
                result.push(' ');
            }
            if matches!(ch, '{' | '[') {
                depth += 1;
            }
            if ch == '"' {
                string = true;
            }
        }
        result.push(ch);
        previous = Some(ch);
        if result.len() > 8 * 1024 * 1024 {
            return Err(LimitExceeded);
        }
    }
    Ok(result)
}
