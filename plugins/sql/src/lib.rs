use sqlformat::{FormatOptions, QueryParams};
use uclip_plugin_sdk::PluginError::{self, InvalidInput, LimitExceeded};
uclip_plugin_sdk::text_plugin!(256 * 1024, convert);

// The generic formatter treats PostgreSQL dollar-quoted bodies as SQL.
// Reject them before it can insert whitespace into the literal. Ignore
// ordinary strings, quoted identifiers, comments and numbered parameters.
fn has_dollar_quote(sql: &str) -> bool {
    let mut chars = sql.char_indices().peekable();
    while let Some((offset, c)) = chars.next() {
        match c {
            '\'' | '"' | '`' => {
                while let Some((_, ch)) = chars.next() {
                    if ch == c && chars.next_if(|&(_, q)| q == c).is_none() {
                        break;
                    }
                }
            }
            '-' if chars.next_if(|&(_, ch)| ch == '-').is_some() => {
                chars.find(|&(_, ch)| ch == '\n');
            }
            '/' if chars.next_if(|&(_, ch)| ch == '*').is_some() => {
                while let Some((_, ch)) = chars.next() {
                    if ch == '*' && chars.next_if(|&(_, ch)| ch == '/').is_some() {
                        break;
                    }
                }
            }
            '$' => {
                let Some((tag, _)) = sql[offset + 1..].split_once('$') else {
                    break;
                };
                if !tag.starts_with(|ch: char| ch.is_ascii_digit())
                    && tag
                        .chars()
                        .all(|ch| ch == '_' || ch.is_alphanumeric() || !ch.is_ascii())
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn convert(action: i32, input: &str) -> Result<String, PluginError> {
    match action {
        0 => {
            // Indentation can expand a deeply nested statement quadratically.
            if input.len() > 16 * 1024 {
                return Err(LimitExceeded);
            }
            let cases = input
                .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
                .filter(|word| word.eq_ignore_ascii_case("case"))
                .count();
            if input.matches('(').count() + cases > 256 {
                return Err(LimitExceeded);
            }
            if input.trim().is_empty() || has_dollar_quote(input) {
                return Err(InvalidInput);
            }
            let formatted = sqlformat::format(input, &QueryParams::None, &FormatOptions::default());
            if formatted.len() > 1024 * 1024 {
                return Err(LimitExceeded);
            }
            Ok(formatted)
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
