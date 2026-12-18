use regex_lite::Regex;
use uclip_patterns::{emails, MOBILE};
use uclip_plugin_sdk::PluginError::{self, InvalidInput, LimitExceeded};
uclip_plugin_sdk::text_plugin!(64 * 1024, mask);

fn mask(action: i32, text: &str) -> Result<String, PluginError> {
    if action != 0 {
        return Err(InvalidInput);
    }
    // Mask the whole email first, including a phone number in the local part.
    let mut result = text.to_owned();
    if result.contains('@') {
        let mut masked = String::with_capacity(result.len());
        let mut start = 0;
        for range in emails(&result) {
            masked.push_str(&result[start..range.start]);
            masked.push_str("[EMAIL]");
            start = range.end;
        }
        masked.push_str(&result[start..]);
        result = masked;
    }
    let assignments = text.contains([':', '=']);
    let lower = text.to_ascii_lowercase();
    let header = assignments && (lower.contains("cookie") || lower.contains("authorization"));
    let credential = assignments
        && ["key", "token", "secret", "password", "passwd"]
            .iter()
            .any(|k| lower.contains(k));
    let token = ["bearer", "sk-", "gh", "akia", "eyj"]
        .iter()
        .any(|prefix| lower.contains(prefix));
    let digits = text.bytes().filter(u8::is_ascii_digit).take(15).count();
    for (needed, pattern, replace) in [
        (
            header,
            r#"(?i)(\b(?:authorization|proxy-authorization|cookie|set-cookie)\b["']?\s*[:=]\s*)[^\r\n]+"#,
            "$1[REDACTED]",
        ),
        (
            credential,
            r#"(?i)(\b(?:[a-z0-9]+[_-])*(?:api[-_]?key|x-api-key|access[-_]?token|refresh[-_]?token|token|password|passwd|secret|client[-_]?secret|secret[-_]?key)\b["']?[ \t]*[:=][ \t]*)(?:"(?:\\.|[^"\\\r\n])*"|'(?:\\.|[^'\\\r\n])*'|[^\s,;&]+)"#,
            "$1[REDACTED]",
        ),
        (
            token,
            r"(?i)\b(?:bearer[ \t]+[a-z0-9._~+/=-]+|sk-[a-z0-9_-]{8,}|gh[opusr]_[a-z0-9_]{8,}|github_pat_[a-z0-9_]{8,}|AKIA[A-Z0-9]{16}|eyJ[a-z0-9_-]+\.[a-z0-9_-]+\.[a-z0-9_-]+)",
            "[REDACTED]",
        ),
        (
            digits >= 15,
            r"\b[1-9][0-9]{5}(?:(?:18|19|20)[0-9]{9}[0-9Xx]|[0-9]{9})\b",
            "[ID]",
        ),
        (digits >= 11, MOBILE, "[PHONE]"),
    ] {
        if !needed {
            continue;
        }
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
