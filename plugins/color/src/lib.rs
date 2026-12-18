use uclip_plugin_sdk::PluginError::{self, InvalidInput};
uclip_plugin_sdk::text_plugin!(65536, convert);

// All channels normalized to [0,1]. Keep precision until the output step.
type Color = [f64; 4];
fn number(s: &str) -> Option<f64> {
    s.parse::<f64>().ok().filter(|n| n.is_finite())
}
fn channel(s: &str, max: f64) -> Option<f64> {
    let n = if let Some(percent) = s.strip_suffix('%') {
        number(percent)? / 100.0
    } else {
        number(s)? / max
    };
    (0.0..=1.0).contains(&n).then_some(n)
}
fn parse(s: &str) -> Option<Color> {
    let Some((name, args)) = s.split_once('(') else {
        let raw = s.strip_prefix('#').unwrap_or(s);
        if !matches!(raw.len(), 3 | 4 | 6 | 8) || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let mut color = [1.; 4];
        for (i, c) in raw
            .as_bytes()
            .chunks(if raw.len() < 5 { 1 } else { 2 })
            .enumerate()
        {
            let n = u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()?;
            color[i] = n as f64 / if c.len() == 1 { 15.0 } else { 255.0 };
        }
        return Some(color);
    };
    let args = args.strip_suffix(')')?;
    let mut parts;
    if args.contains(',') {
        parts = args.split(',').map(str::trim).collect::<Vec<_>>();
    } else {
        let (values, alpha) = args
            .split_once('/')
            .map_or((args, None), |(v, a)| (v, Some(a.trim())));
        parts = values.split_whitespace().collect();
        if parts.len() != 3 {
            return None;
        }
        if let Some(a) = alpha {
            parts.push(a);
        }
    }
    if !matches!(parts.len(), 3 | 4) {
        return None;
    }
    let a = if parts.len() == 4 {
        channel(parts[3], 1.)?
    } else {
        1.
    };
    match name {
        "rgb" | "rgba" => Some([
            channel(parts[0], 255.)?,
            channel(parts[1], 255.)?,
            channel(parts[2], 255.)?,
            a,
        ]),
        "hsl" | "hsla" => {
            let hue = parts[0];
            let degrees = if let Some(t) = hue.strip_suffix("turn") {
                number(t)? * 360.
            } else if let Some(r) = hue.strip_suffix("rad") {
                number(r)?.to_degrees()
            } else {
                number(hue.strip_suffix("deg").unwrap_or(hue))?
            };
            if !degrees.is_finite() {
                return None;
            }
            let h = degrees.rem_euclid(360.);
            if !parts[1].ends_with('%') || !parts[2].ends_with('%') {
                return None;
            }
            let sat = channel(parts[1], 1.)?;
            let l = channel(parts[2], 1.)?;
            let f = |n: f64| {
                let k = (n + h / 30.) % 12.;
                l - sat * l.min(1. - l) * (k - 3.).min(9. - k).clamp(-1., 1.)
            };
            Some([f(0.), f(8.), f(4.), a])
        }
        _ => None,
    }
}

fn short(v: f64) -> String {
    let s = format!("{:.3}", if v.abs() < 0.0005 { 0. } else { v });
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn convert(action: i32, input: &str) -> Result<String, PluginError> {
    uclip_plugin_sdk::map_lines(input, |line| {
        let [r, g, b, a] = parse(&line.trim().to_ascii_lowercase()).ok_or(InvalidInput)?;
        let [red, green, blue, alpha] = [r, g, b, a].map(|v| (v * 255.).round() as u8);
        let css = |name: &str, values: String| {
            if a == 1. {
                format!("{name}({values})")
            } else {
                format!("{name}a({values}, {})", short(a))
            }
        };
        Ok(match action {
            0 => {
                let mut s = format!("#{red:02X}{green:02X}{blue:02X}");
                if a != 1. {
                    s.push_str(&format!("{alpha:02X}"));
                }
                s
            }
            1 => css("rgb", format!("{red}, {green}, {blue}")),
            2 => {
                let hi = r.max(g).max(b);
                let lo = r.min(g).min(b);
                let d = hi - lo;
                let l = (hi + lo) / 2.;
                let (h, s) = if d == 0. {
                    (0., 0.)
                } else {
                    let sector = if hi == r {
                        (g - b) / d
                    } else if hi == g {
                        2. + (b - r) / d
                    } else {
                        4. + (r - g) / d
                    };
                    // Avoid cancellation for decimal channels near black or white.
                    let scale = if l <= 0.5 {
                        hi + lo
                    } else {
                        (1. - hi) + (1. - lo)
                    };
                    ((sector * 60.).rem_euclid(360.), d / scale)
                };
                css(
                    "hsl",
                    format!("{}, {}%, {}%", short(h), short(s * 100.), short(l * 100.)),
                )
            }
            _ => return Err(InvalidInput),
        })
    })
}
