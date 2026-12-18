use regex_lite::Regex;
use uclip_patterns::{EMAIL, MOBILE};
use uclip_plugin_sdk::PluginError::{self, InvalidInput, LimitExceeded};
uclip_plugin_sdk::text_plugin!(64 * 1024, mask);

fn mask(action: i32, text: &str) -> Result<String, PluginError> {
    if action != 0 {
        return Err(InvalidInput);
    }
    // Hide complete credential values before looking for shorter matches inside them.
    let mut result = text.to_owned();
    for (pattern, replace) in [
        (
            r#"(?i)(\b(?:authorization|proxy-authorization|cookie|set-cookie)\b["']?\s*[:=]\s*)[^\r\n]+"#,
            "$1[REDACTED]",
        ),
        (
            r#"(?i)(\b(?:api[-_]?key|x-api-key|access[-_]?token|refresh[-_]?token|token|password|passwd|secret|client[-_]?secret|secret[-_]?key)\b["']?[ \t]*[:=][ \t]*)(?:"(?:\\.|[^"\\\r\n])*"|'(?:\\.|[^'\\\r\n])*'|[^\s,;&]+)"#,
            "$1[REDACTED]",
        ),
        (
            r"(?i)\b(?:bearer[ \t]+[a-z0-9._~+/=-]+|sk-[a-z0-9_-]{8,}|gh[opusr]_[a-z0-9_]{8,}|github_pat_[a-z0-9_]{8,}|AKIA[A-Z0-9]{16}|eyJ[a-z0-9_-]+\.[a-z0-9_-]+\.[a-z0-9_-]+)",
            "[REDACTED]",
        ),
        (EMAIL, "[EMAIL]"),
        (
            r"\b[1-9][0-9]{5}(?:(?:18|19|20)[0-9]{9}[0-9Xx]|[0-9]{9})\b",
            "[ID]",
        ),
        (MOBILE, "[PHONE]"),
    ] {
        let regex = Regex::new(pattern).map_err(|_| InvalidInput)?;
        if let std::borrow::Cow::Owned(next) = regex.replace_all(&result, replace) {
            if next.len() > 1024 * 1024 {
                return Err(LimitExceeded);
            }
            result = next;
        }
    }
    Ok(result)
}
