use sqlformat::{FormatOptions, QueryParams};
use uclip_plugin_sdk::PluginError::{self, InvalidInput, LimitExceeded};
uclip_plugin_sdk::text_plugin!(256 * 1024, convert);

fn convert(action: i32, input: &str) -> Result<String, PluginError> {
    match action {
        0 => {
            // Indentation can expand a deeply nested statement quadratically.
            if input.len() > 16384 || input.matches('(').count() > 256 {
                return Err(LimitExceeded);
            }
            if input.trim().is_empty() {
                return Err(InvalidInput);
            }
            Ok(sqlformat::format(
                input,
                &QueryParams::None,
                &FormatOptions::default(),
            ))
        }
        1 => {
            let mut values = Vec::new();
            for line in input.lines().map(str::trim).filter(|v| !v.is_empty()) {
                // A backslash before a quote has different meanings across SQL dialects.
                if line.contains(['\\', '\r']) {
                    return Err(InvalidInput);
                }
                if values.len() >= 50000 {
                    return Err(LimitExceeded);
                }
                values.push(format!("'{}'", line.replace('\'', "''")));
            }
            if values.is_empty() {
                return Err(InvalidInput);
            }
            Ok(format!("IN ({})", values.join(", ")))
        }
        _ => Err(InvalidInput),
    }
}
