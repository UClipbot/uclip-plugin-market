//! Scan plain clipboard text without resolving links or normalizing their bytes.
pub fn links(mut source: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        while let Some(index) = source.find(['h', 'H']) {
            let candidate = &source[index..];
            let valid_start =
                !source[..index].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
            source = &candidate[1..];
            if !valid_start {
                continue;
            }
            let Some(prefix) = ["https://", "http://"].into_iter().find(|s| {
                candidate
                    .get(..s.len())
                    .is_some_and(|p| p.eq_ignore_ascii_case(s))
            }) else {
                continue;
            };
            let mut parens = 0;
            let tail = &candidate[prefix.len()..];
            let mut end = tail.len();
            for (offset, c) in tail.char_indices() {
                match c {
                    '(' => parens += 1,
                    ')' if parens > 0 => parens -= 1,
                    c if c.is_whitespace()
                        || c.is_control()
                        || "<>\"‘’“”，。；！？、【】《》）)".contains(c) =>
                    {
                        end = offset;
                        break;
                    }
                    _ => {}
                }
            }
            let url = tail[..end].trim_end_matches(['.', ',', ';', '!', ':', '\'']);
            source = &tail[end..];
            if !url.is_empty() && !url.starts_with(['/', '?', '#']) {
                return Some(&candidate[..prefix.len() + url.len()]);
            }
        }
        None
    })
}

// Use ASCII boundaries so Chinese punctuation and labels need no special handling.
pub const EMAIL: &str = r"[A-Za-z0-9_+%.-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[a-zA-Z]{2,63}";
pub const MOBILE: &str = r"\b(?:86[ -]?)?1[3-9][0-9][ -]?[0-9]{4}[ -]?[0-9]{4}\b";

pub fn matches<'a>(pattern: &str, text: &'a str) -> impl Iterator<Item = &'a str> {
    let regex = regex_lite::Regex::new(pattern).expect("fixed clipboard expression");
    let mut start = 0;
    std::iter::from_fn(move || {
        let m = regex.find_at(text, start)?;
        start = m.end();
        Some(m.as_str())
    })
}
