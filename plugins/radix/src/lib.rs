use uclip_plugin_sdk::PluginError::{self, InvalidInput, LimitExceeded};
uclip_plugin_sdk::text_plugin!(65536, convert);

fn convert(action: i32, input: &str) -> Result<String, PluginError> {
    uclip_plugin_sdk::map_lines(input, |line| {
        let s = line.trim();
        let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
        let base = match action {
            4 => Some(2),
            5 => Some(8),
            6 => Some(16),
            0..=3 => None,
            _ => return Err(InvalidInput),
        };
        let prefix = match digits.as_bytes() {
            [b'0', b'b' | b'B', ..] => Some(2),
            [b'0', b'o' | b'O', ..] => Some(8),
            [b'0', b'x' | b'X', ..] => Some(16),
            _ => None,
        };
        let radix = base.or(prefix).unwrap_or(10);
        let raw = if prefix == Some(radix) {
            &digits[2..]
        } else {
            digits
        };
        if raw.starts_with(['+', '-']) {
            return Err(InvalidInput);
        }
        let n = u128::from_str_radix(raw, radix).map_err(|e| match e.kind() {
            std::num::IntErrorKind::PosOverflow => LimitExceeded,
            _ => InvalidInput,
        })?;
        let sign = if s.starts_with('-') && n != 0 {
            "-"
        } else {
            ""
        };
        Ok(match action {
            0 => format!("{sign}0b{n:b}"),
            1 => format!("{sign}0o{n:o}"),
            3 => format!("{sign}0x{n:X}"),
            _ => format!("{sign}{n}"),
        })
    })
}
