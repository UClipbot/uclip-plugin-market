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

fn parse(s: &str) -> Result<Value, PluginError> {
    if s.is_empty() {
        return Err(InvalidInput);
    }
    // Prefer JSON to a numeric TOML table header. Loading into a YAML
    // mapping rejects duplicate keys and decodes JSON surrogate pairs.
    if s.starts_with(['{', '[']) {
        if let Ok(v) = serde_json::from_str::<Value>(s) {
            return Ok(v);
        }
    }
    if let Ok(t) = toml::from_str::<toml::Table>(s) {
        return Ok(from_toml(toml::Value::Table(t)));
    }
    let v: Value = serde_yaml_ng::from_str(s).map_err(|_| InvalidInput)?;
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
    let v = parse(input.trim_start_matches('\u{feff}').trim())?;
    check(&v, action == 2, 0)?;
    match action {
        0 => serde_json::to_string_pretty(&v).map_err(|_| InvalidInput),
        1 => serde_yaml_ng::to_string(&v).map_err(|_| InvalidInput),
        2 if v.is_mapping() => toml::to_string_pretty(&v).map_err(|_| InvalidInput),
        _ => Err(InvalidInput),
    }
}
