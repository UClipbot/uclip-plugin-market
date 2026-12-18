use serde_json::Value;
use uclip_plugin_sdk::PluginError::{self, InvalidInput, LimitExceeded};
uclip_plugin_sdk::text_plugin!(256 * 1024, convert);

// Never trim delimiters or whitespace inside quoted fields.
fn padding(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\r' | '\n')
}

// Only a quote at the beginning of a field opens a quoted value.
// Inside a quoted field two adjacent quotes encode one literal quote.
fn delimited(mut s: &str) -> Result<Vec<String>, PluginError> {
    let mut fields = Vec::new();
    loop {
        if fields.len() >= 50000 {
            return Err(LimitExceeded);
        }
        s = s.trim_start_matches(padding);
        let mut value = String::new();
        if let Some(q @ ('\'' | '"')) = s.chars().next() {
            s = &s[1..];
            loop {
                let (prefix, rest) = s.split_once(q).ok_or(InvalidInput)?;
                value.push_str(prefix);
                if let Some(after) = rest.strip_prefix(q) {
                    value.push(q);
                    s = after;
                } else {
                    s = rest.trim_start_matches(padding);
                    break;
                }
            }
        } else {
            let end = s.find([',', '\n', '\r']).unwrap_or(s.len());
            value.push_str(s[..end].trim_end());
            s = &s[end..];
        }
        fields.push(value);
        if s.is_empty() {
            break;
        }
        s = s
            .strip_prefix("\r\n")
            .or_else(|| s.strip_prefix([',', '\r', '\n']))
            .ok_or(InvalidInput)?;
    }
    Ok(fields)
}

fn convert(action: i32, input: &str) -> Result<String, PluginError> {
    let input = input.trim_start_matches('\u{feff}').trim();
    if input.is_empty() {
        return Err(InvalidInput);
    }
    let values = if input.starts_with('[') {
        let arr: Vec<Value> = serde_json::from_str(input).map_err(|_| InvalidInput)?;
        if arr.len() > 50000 {
            return Err(LimitExceeded);
        }
        arr.into_iter()
            .map(|v| match v {
                Value::String(s) => Ok(s),
                Value::Number(_) | Value::Bool(_) | Value::Null => Ok(v.to_string()),
                _ => Err(InvalidInput),
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        delimited(input)?
    };
    if values.iter().any(|s| s.contains('\0')) {
        return Err(InvalidInput);
    }
    Ok(match action {
        0 => values.join("\n"),
        1 => values
            .iter()
            .map(|v| {
                if v.is_empty()
                    || v.trim() != v
                    || v.starts_with(['\'', '['])
                    || v.contains([',', '"', '\r', '\n'])
                {
                    format!("\"{}\"", v.replace('"', "\"\""))
                } else {
                    v.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        2 => serde_json::to_string(&values).map_err(|_| InvalidInput)?,
        3 => values
            .iter()
            .map(|v| format!("'{}'", v.replace('\'', "''")))
            .collect::<Vec<_>>()
            .join(", "),
        _ => return Err(InvalidInput),
    })
}
