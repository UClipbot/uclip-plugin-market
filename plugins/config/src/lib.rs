mod yaml;
use serde_yaml_ng::{Mapping, Value};
use uclip_plugin_sdk::PluginError::{self, InvalidInput, LimitExceeded};
uclip_plugin_sdk::text_plugin!(65536, convert);

fn from_toml(v: toml::Value) -> Value {
    match v {
        toml::Value::Integer(n) => Value::from(n),
        toml::Value::Float(n) => Value::from(n),
        toml::Value::Boolean(b) => Value::Bool(b),
        toml::Value::String(s) => Value::String(s),
        toml::Value::Datetime(d) => Value::String(d.to_string()),
        toml::Value::Array(a) => Value::Sequence(a.into_iter().map(from_toml).collect()),
        toml::Value::Table(t) => Value::Mapping(
            t.into_iter()
                .map(|(k, v)| (Value::String(k), from_toml(v)))
                .collect::<Mapping>(),
        ),
    }
}

// Run this only after checking JSON syntax. A nonzero decimal can silently
// become 0.0 in the float parser. Never examine digits inside quoted text.
fn check_json_range(s: &str) -> Result<(), PluginError> {
    let mut chars = s.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        match c {
            '"' => {
                while let Some((_, c)) = chars.next() {
                    match c {
                        '\\' => {
                            chars.next();
                        }
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '-' | '0'..='9' => {
                while chars
                    .next_if(|(_, ch)| matches!(ch, '0'..='9' | '.' | 'e' | 'E' | '+' | '-'))
                    .is_some()
                {}
                let end = chars.peek().map_or(s.len(), |&(i, _)| i);
                let number = &s[start..end];
                if number.contains(['e', 'E', '.'])
                    && number.parse::<f64>() == Ok(0.0)
                    && number
                        .split(['e', 'E'])
                        .next()
                        .unwrap_or("")
                        .bytes()
                        .any(|d| matches!(d, b'1'..=b'9'))
                {
                    return Err(InvalidInput);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn parse(s: &str) -> Result<Value, PluginError> {
    let start = s.trim_start();
    if start.is_empty() {
        return Err(InvalidInput);
    }
    // A JSON array may look like a TOML table header. Once the syntax is
    // known to be JSON, never reinterpret overflow or duplicate keys as YAML.
    if start.starts_with(['{', '[']) && serde_json::from_str::<serde::de::IgnoredAny>(s).is_ok() {
        let value = serde_json::from_str::<Value>(s).map_err(|_| InvalidInput)?;
        check_json_range(s)?;
        return Ok(value);
    }
    if let Ok(t) = toml::from_str::<toml::Table>(s) {
        // A comment-only document is an empty TOML table. Do not replace
        // unrelated prose (for example, a Markdown heading) with {}.
        if t.is_empty() {
            return Err(InvalidInput);
        }
        return Ok(from_toml(toml::Value::Table(t)));
    }
    // Keep indentation and trailing whitespace for YAML block scalars.
    let v = yaml::parse(s)?;
    if !matches!(v, Value::Mapping(_) | Value::Sequence(_)) {
        return Err(InvalidInput);
    }
    Ok(v)
}

fn check(v: &Value, toml: bool, depth: u32) -> Result<(), PluginError> {
    if depth > 48 {
        return Err(LimitExceeded);
    }
    match v {
        Value::Mapping(map) => {
            for (key, value) in map {
                let k = key.as_str().ok_or(InvalidInput)?;
                if k.starts_with("$serde_json::private::")
                    || k == "$__toml_private_datetime"
                    || k == "<<"
                {
                    return Err(InvalidInput);
                }
                check(value, toml, depth + 1)?;
            }
        }
        Value::Sequence(items) => {
            for value in items {
                check(value, toml, depth + 1)?;
            }
        }
        Value::Number(n) => {
            // serde_json can fall back to f64 when an integer exceeds u64.
            // Refuse rounded identifiers and values outside TOML's signed range.
            let number = n.as_f64().ok_or(InvalidInput)?;
            if !number.is_finite()
                || (n.is_f64() && number.abs() >= 9007199254740992.0)
                || (toml && n.is_u64() && !n.is_i64())
            {
                return Err(InvalidInput);
            }
        }
        Value::Null if toml => return Err(InvalidInput),
        Value::Tagged(_) => return Err(InvalidInput),
        _ => {}
    }
    Ok(())
}

fn convert(action: i32, input: &str) -> Result<String, PluginError> {
    let v = parse(input.trim_start_matches('\u{feff}'))?;
    check(&v, action == 2, 0)?;
    match action {
        0 => serde_json::to_string_pretty(&v).map_err(|_| InvalidInput),
        1 => serde_yaml_ng::to_string(&v).map_err(|_| InvalidInput),
        2 if v.is_mapping() => toml::to_string_pretty(&v).map_err(|_| InvalidInput),
        _ => Err(InvalidInput),
    }
}
