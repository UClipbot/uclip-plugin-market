mod unique;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{DateTime, SecondsFormat};
use serde_json::Value;
use std::fmt::Write;
use uclip_plugin_sdk::PluginError::{self, InvalidInput};
uclip_plugin_sdk::text_plugin!(65536, inspect);

fn object(part: &str) -> Result<Value, PluginError> {
    let raw = URL_SAFE_NO_PAD.decode(part).map_err(|_| InvalidInput)?;
    serde_json::from_slice::<unique::UniqueKeys>(&raw).map_err(|_| InvalidInput)?;
    let obj: Value = serde_json::from_slice(&raw).map_err(|_| InvalidInput)?;
    if !obj.is_object() {
        return Err(InvalidInput);
    }
    Ok(obj)
}

// NumericDate is decimal seconds. Move the decimal point in the original
// number, since flooring a binary float can turn 1.001 s into 1000 ms.
fn numeric_date(value: &Value) -> Option<DateTime<chrono::Utc>> {
    let number = value.as_number()?.as_str();
    let unsigned = number.trim_start_matches('-');
    let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i32>().ok()?),
        None => (unsigned, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = [whole, fraction].concat();
    let point = (whole.len() as i32 + 3).checked_add(exponent)?.max(0) as usize;
    let (integer, tail) = digits.split_at(point.min(digits.len()));
    let mut ms = if integer.is_empty() {
        0
    } else {
        integer.parse::<i64>().ok()?
    };
    if ms != 0 && point > digits.len() {
        ms = ms.checked_mul(10_i64.checked_pow((point - digits.len()) as u32)?)?;
    }
    if number.starts_with('-') {
        // Round toward the previous millisecond also for pre-epoch times.
        ms = -ms - i64::from(tail.bytes().any(|b| b != b'0'));
    }
    DateTime::from_timestamp_millis(ms)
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
            let utc = numeric_date(value)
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
