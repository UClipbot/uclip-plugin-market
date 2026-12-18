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
pub const MOBILE: &str = r"\b(?:86[ -]?)?1[3-9][0-9][ -]?[0-9]{4}[ -]?[0-9]{4}\b";

// Start from '@' so long blocks of unrelated text need only a single scan.
pub fn emails(text: &str) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let mut last = 0;
    text.match_indices('@').filter_map(move |(at, _)| {
        let is_local = |c: char| c.is_ascii_alphanumeric() || "_+%.-".contains(c);
        let start = text[..at]
            .rfind(|c| !is_local(c))
            .map_or(0, |n| n + text[n..].chars().next().unwrap().len_utf8())
            .max(last);
        let local = text[start..at].trim_start_matches('.');
        if local.is_empty() {
            return None;
        }
        let tail = &text[at + 1..];
        let domain = tail
            .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-')))
            .next()?
            .trim_end_matches('.');
        let (_, tld) = domain.rsplit_once('.')?;
        if !(2..=63).contains(&tld.len())
            || !tld.bytes().all(|c| c.is_ascii_alphabetic())
            || domain.split('.').any(|label| label.is_empty())
        {
            return None;
        }
        last = at + 1 + domain.len();
        Some(at - local.len()..last)
    })
}
