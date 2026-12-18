use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, NaiveDateTime, TimeZone, Timelike};
use std::fmt::Write;
use uclip_plugin_sdk::PluginError::{self, InvalidInput};
uclip_plugin_sdk::text_plugin!(65536, convert);

fn parse(input: &str, bj: FixedOffset, millis: bool) -> Option<DateTime<FixedOffset>> {
    let digits = input.trim_start_matches(['+', '-']);
    if digits.bytes().all(|c| c.is_ascii_digit()) {
        let number = input.parse::<i64>().ok()?;
        let date = if millis || digits.len() > 10 {
            DateTime::from_timestamp_millis(number)?
        } else {
            DateTime::from_timestamp(number, 0)?
        };
        return Some(date.fixed_offset());
    }
    if millis {
        return None;
    }
    if let Ok(date) = DateTime::parse_from_rfc3339(input) {
        return Some(date);
    }
    if let Ok(date) = DateTime::parse_from_str(input, "%Y-%m-%d %H:%M:%S%.f %:z") {
        return Some(date);
    }
    let date = NaiveDateTime::parse_from_str(input, "%Y-%m-%d %H:%M:%S%.f")
        .ok()
        .or_else(|| NaiveDateTime::parse_from_str(input, "%Y-%m-%dT%H:%M:%S%.f").ok())
        .or_else(|| {
            NaiveDate::parse_from_str(input, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)
        })?;
    bj.from_local_datetime(&date).single()
}

fn convert(action: i32, input: &str) -> Result<String, PluginError> {
    let bj = FixedOffset::east_opt(8 * 3600).unwrap();
    let mut output = String::new();
    for line in input.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let date = parse(line, bj, action == 4).ok_or(InvalidInput)?;
        if !output.is_empty() {
            output.push('\n');
        }
        match action {
            0 | 1 | 4 => {
                let utc = action == 1;
                let date = if utc {
                    date.to_utc().fixed_offset()
                } else {
                    date.with_timezone(&bj)
                };
                let (sep, suffix) = if utc { ('T', "Z") } else { (' ', " +08:00") };
                write!(
                    output,
                    "{:04}-{:02}-{:02}{}{:02}:{:02}:{:02}.{:03}{}",
                    date.year(),
                    date.month(),
                    date.day(),
                    sep,
                    date.hour(),
                    date.minute(),
                    date.second(),
                    date.timestamp_subsec_millis(),
                    suffix
                )
                .unwrap();
            }
            2 => write!(output, "{}", date.timestamp()).unwrap(),
            3 => write!(output, "{}", date.timestamp_millis()).unwrap(),
            _ => return Err(InvalidInput),
        }
    }
    Ok(output)
}
