use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{DateTime, SecondsFormat};
use serde_json::Value;
use std::fmt::Write;
use uclip_plugin_sdk::PluginError::{self, InvalidInput};
uclip_plugin_sdk::text_plugin!(65536, inspect);

fn object(part: &str) -> Result<Value, PluginError> {
    let raw = URL_SAFE_NO_PAD.decode(part).map_err(|_| InvalidInput)?;
    let obj: Value = serde_json::from_slice(&raw).map_err(|_| InvalidInput)?;
    if !obj.is_object() {
        return Err(InvalidInput);
    }
    Ok(obj)
}

fn inspect(action: i32, input: &str) -> Result<String, PluginError> {
    if action != 0 {
        return Err(InvalidInput);
    }
    let mut words = input.split_whitespace();
    let first = words.next().ok_or(InvalidInput)?;
    let token = if first.eq_ignore_ascii_case("Bearer") {
        words.next().ok_or(InvalidInput)?
    } else {
        first
    };
    if words.next().is_some() {
        return Err(InvalidInput);
    }
    let mut parts = token.split('.');
    let header = object(parts.next().ok_or(InvalidInput)?)?;
    let payload = object(parts.next().ok_or(InvalidInput)?)?;
    let signature = parts.next().ok_or(InvalidInput)?;
    let alg = header["alg"].as_str().ok_or(InvalidInput)?;
    if parts.next().is_some()
        || alg.is_empty()
        || (alg == "none") != signature.is_empty()
        || URL_SAFE_NO_PAD.decode(signature).is_err()
    {
        return Err(InvalidInput);
    }
    let mut result = String::from("签名未验证 / Signature NOT verified\n");
    for name in ["exp", "iat", "nbf"] {
        if let Some(value) = payload.get(name) {
            let utc = value
                .as_f64()
                .and_then(|s| DateTime::from_timestamp_millis((s * 1000.0).floor() as i64))
                .map(|d| d.to_rfc3339_opts(SecondsFormat::AutoSi, true))
                .unwrap_or_else(|| "时间无效 / Invalid NumericDate".into());
            writeln!(result, "{name}: {utc}").unwrap();
        } else if name == "exp" {
            result.push_str("exp: 未提供 / Not provided\n");
        }
    }
    write!(result, "\nHeader\n{header:#}\n\nPayload\n{payload:#}").unwrap();
    Ok(result)
}
