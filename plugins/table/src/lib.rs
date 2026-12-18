use serde_json::Value;
use std::collections::HashSet;
use uclip_plugin_sdk::PluginError::{self, InvalidInput, LimitExceeded};

uclip_plugin_sdk::text_plugin!(1024 * 1024, convert);

type Rows = Vec<Vec<String>>;
const MAX_CELLS: usize = 50_000;
const MAX_JSON_OUTPUT: usize = 8 * 1024 * 1024;

fn convert(action: i32, input: &str) -> Result<String, PluginError> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let head = input.lines().next().ok_or(InvalidInput)?;
    let rows =
        if input.trim_start().strip_prefix('[').is_some_and(|body| {
            body.trim_start().starts_with('{') || body.trim_end().ends_with(']')
        }) {
            from_json(input)?
        } else if head.contains('|') && input.lines().nth(1).is_some_and(is_divider) {
            markdown(input)?
        } else {
            delimited(input, separator(input).ok_or(InvalidInput)?)?
        };
    let header = rows.first().ok_or(InvalidInput)?;
    if header.is_empty() || rows.iter().any(|row| row.len() != header.len()) {
        return Err(InvalidInput);
    }
    match action {
        0 => Ok(write_delimited(&rows, '\t')),
        1 => Ok(write_markdown(&rows)),
        2 => Ok(write_delimited(&rows, ',')),
        3 => write_json(&rows),
        _ => Err(InvalidInput),
    }
}

// Ignore delimiters and line breaks inside quoted header cells. Prefer TSV
// for spreadsheet selections whose cells may contain unquoted commas.
fn separator(input: &str) -> Option<char> {
    let mut quoted = false;
    let mut start = true;
    let mut comma = None;
    for ch in input.chars() {
        match ch {
            '"' if quoted || start => quoted = !quoted,
            _ if quoted => continue,
            '\t' => return Some('\t'),
            ',' => comma = Some(','),
            '\r' | '\n' => break,
            _ => {}
        }
        start = ch == ',' || ch == '"';
    }
    comma
}

// Parse Excel clipboard TSV and CSV with doubled quotes and multiline cells.
fn delimited(input: &str, sep: char) -> Result<Rows, PluginError> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut chars = input.chars().peekable();
    loop {
        if rows.len() * rows.first().map_or(0, Vec::len) + row.len() >= MAX_CELLS {
            return Err(LimitExceeded);
        }
        let mut cell = String::new();
        if chars.next_if_eq(&'"').is_some() {
            loop {
                match chars.next().ok_or(InvalidInput)? {
                    '"' if chars.next_if_eq(&'"').is_none() => break,
                    ch => cell.push(ch),
                }
            }
        } else {
            while let Some(ch) = chars.next_if(|c| *c != sep && !matches!(c, '\r' | '\n')) {
                cell.push(ch);
            }
        }
        row.push(cell);
        match chars.next() {
            Some(ch) if ch == sep => continue,
            Some('\r') => {
                chars.next_if_eq(&'\n');
            }
            Some('\n') | None => {}
            _ => return Err(InvalidInput),
        }
        if rows.first().is_some_and(|h| h.len() != row.len()) {
            return Err(InvalidInput);
        }
        rows.push(std::mem::take(&mut row));
        if chars.peek().is_none() {
            return Ok(rows);
        }
    }
}

fn write_delimited(rows: &Rows, sep: char) -> String {
    let mut out = String::new();
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out.push_str("\r\n");
        }
        for (j, cell) in row.iter().enumerate() {
            if j > 0 {
                out.push(sep);
            }
            if cell.contains([sep, '"', '\r', '\n', '\t']) {
                out.push('"');
                out.push_str(&cell.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(cell);
            }
        }
    }
    out
}

fn is_divider(line: &str) -> bool {
    let line = line.trim();
    line.contains('|')
        && line.trim_matches('|').split('|').all(|part| {
            let part = part.trim().trim_matches(':');
            !part.is_empty() && part.chars().all(|ch| ch == '-')
        })
}

fn markdown(input: &str) -> Result<Rows, PluginError> {
    let mut rows = Vec::new();
    let mut total = 0;
    for (i, line) in input.lines().enumerate() {
        let line = line.trim();
        let mut chars = line.strip_prefix('|').unwrap_or(line).chars().peekable();
        let mut row = Vec::new();
        while chars.peek().is_some() {
            let mut cell = String::new();
            while let Some(ch) = chars.next() {
                match ch {
                    '|' => break,
                    '\\' if matches!(chars.peek(), Some('|' | '\\')) => {
                        cell.push(chars.next().unwrap())
                    }
                    ch => cell.push(ch),
                }
            }
            if i != 1 {
                total += 1;
            }
            if total > MAX_CELLS {
                return Err(LimitExceeded);
            }
            row.push(
                cell.trim()
                    .replace("<br>", "\n")
                    .replace("&lt;", "<")
                    .replace("&amp;", "&"),
            );
        }
        if i == 1 {
            if rows.first().map(Vec::len) != Some(row.len()) {
                return Err(InvalidInput);
            }
        } else {
            rows.push(row);
        }
    }
    Ok(rows)
}

fn write_markdown(rows: &Rows) -> String {
    let mut out = String::new();
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push('|');
        for cell in row {
            out.push(' ');
            out.push_str(
                &cell
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('\\', "\\\\")
                    .replace('|', "\\|")
                    .replace("\r\n", "\n")
                    .replace(['\n', '\r'], "<br>"),
            );
            out.push_str(" |");
        }
        if i == 0 {
            out.push_str("\n|");
            out.push_str(&" --- |".repeat(row.len()));
        }
    }
    out
}

fn from_json(input: &str) -> Result<Rows, PluginError> {
    // Bound the object tree before allocating it inside the 64 MiB sandbox.
    let mut quoted = false;
    let mut escaped = false;
    let mut fields = 0;
    let mut commas = 0;
    let mut objects = 0;
    for byte in input.bytes() {
        if escaped {
            escaped = false;
        } else if byte == b'"' {
            quoted = !quoted;
        } else if quoted {
            escaped = byte == b'\\';
        } else {
            match byte {
                b':' => fields += 1,
                b'{' => objects += 1,
                b',' => commas += 1,
                _ => {}
            }
            if fields > MAX_CELLS || commas > MAX_CELLS || objects > MAX_CELLS {
                return Err(LimitExceeded);
            }
        }
    }
    let objects: Vec<serde_json::Map<String, Value>> =
        serde_json::from_str(input).map_err(|_| InvalidInput)?;
    // A JSON map silently keeps just the last value of a duplicate key.
    // Every colon outside a string must account for one top-level cell.
    if objects.iter().map(|row| row.len()).sum::<usize>() != fields {
        return Err(InvalidInput);
    }
    let keys: Vec<_> = objects
        .first()
        .ok_or(InvalidInput)?
        .keys()
        .cloned()
        .collect();
    if keys.len() * (objects.len() + 1) > MAX_CELLS {
        return Err(LimitExceeded);
    }
    let mut rows = vec![keys];
    for object in objects {
        if object.len() != rows[0].len() {
            return Err(InvalidInput);
        }
        let mut row = Vec::new();
        for key in &rows[0] {
            row.push(match object.get(key).ok_or(InvalidInput)? {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                value @ (Value::Bool(_) | Value::Number(_)) => value.to_string(),
                _ => return Err(InvalidInput),
            });
        }
        rows.push(row);
    }
    Ok(rows)
}

fn write_json(rows: &Rows) -> Result<String, PluginError> {
    let mut names = HashSet::new();
    if rows.len() < 2
        || rows[0]
            .iter()
            .any(|key| key.trim().is_empty() || !names.insert(key))
    {
        return Err(InvalidInput);
    }
    let keys: Vec<_> = rows[0]
        .iter()
        .map(|k| Value::String(k.clone()).to_string())
        .collect();
    let mut out = String::from("[");
    for (i, row) in rows[1..].iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('{');
        for (j, (key, cell)) in keys.iter().zip(row).enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push_str(key);
            out.push(':');
            out.push_str(&Value::String(cell.clone()).to_string());
            if out.len() > MAX_JSON_OUTPUT - 2 {
                return Err(LimitExceeded);
            }
        }
        out.push('}');
    }
    out.push(']');
    Ok(out)
}
