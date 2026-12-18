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
