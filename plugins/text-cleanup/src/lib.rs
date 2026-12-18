use std::collections::HashSet;
use uclip_plugin_sdk::PluginError;

uclip_plugin_sdk::text_plugin!(4 * 1024 * 1024, clean);

fn clean(action: i32, text: &str) -> Result<String, PluginError> {
    let mut output = String::with_capacity(text.len());
    match action {
        0 => join_lines(text, &mut output),
        1..=3 => {
            let mut seen = HashSet::new();
            for line in text.split_inclusive('\n') {
                let body = line.strip_suffix('\n').unwrap_or(line);
                let body = body.strip_suffix('\r').unwrap_or(body);
                match action {
                    1 => {
                        output.push_str(body.trim());
                        output.push_str(&line[body.len()..]);
                    }
                    2 if body.trim().is_empty() => continue,
                    3 if !seen.insert(body) => continue,
                    3 if seen.len() > 100_000 => return Err(PluginError::LimitExceeded),
                    _ => output.push_str(line),
                }
            }
        }
        4 => {
            let mut space = false;
            for ch in text.chars() {
                if matches!(ch, ' ' | '\u{00a0}' | '\u{3000}') {
                    if !space {
                        output.push(' ');
                    }
                    space = true;
                } else {
                    output.push(ch);
                    space = false;
                }
            }
        }
        // Preserve joiners, variation selectors and bidi markers used in real text.
        5 => output.extend(
            text.chars()
                .filter(|ch| !matches!(ch, '\u{200b}' | '\u{feff}' | '\u{00ad}')),
        ),
        _ => return Err(PluginError::InvalidInput),
    }
    Ok(output)
}

fn east_asian(ch: char) -> bool {
    matches!(ch as u32, 0x3000..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7af |
        0xf900..=0xfaff | 0xff01..=0xff60 | 0x20000..=0x323af)
}

fn join_lines(text: &str, output: &mut String) {
    let mut paragraph = false;
    for line in text.lines().map(str::trim) {
        let Some(first) = line.chars().next() else {
            paragraph = true;
            continue;
        };
        if let Some(last) = output.chars().next_back() {
            if paragraph {
                output.push_str("\n\n");
            } else if ["- ", "* ", "• ", "# "]
                .iter()
                .any(|prefix| line.starts_with(prefix))
            {
                output.push('\n');
            } else if !east_asian(last)
                && !east_asian(first)
                && !"-/([{".contains(last)
                && !".,;:!?)]}".contains(first)
            {
                output.push(' ');
            }
        }
        output.push_str(line);
        paragraph = false;
    }
}
