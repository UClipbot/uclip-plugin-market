use uclip_plugin_sdk::PluginError::{self, InvalidInput};
uclip_plugin_sdk::text_plugin!(256 * 1024, convert);

fn convert(action: i32, input: &str) -> Result<String, PluginError> {
    uclip_plugin_sdk::map_lines(input, |line| {
        let path = line.replace('\\', "/");
        if path.starts_with("//?/") || path.starts_with("//./") {
            return Err(InvalidInput);
        }
        let drive = path.as_bytes()[0];
        let absolute = drive.is_ascii_alphabetic() && path[1..].starts_with(":/");
        if !absolute && path.contains("://") {
            return Err(InvalidInput);
        }
        match action {
            0 => {
                if let Some(rest) = path.strip_prefix("/mnt/") {
                    if let Some(&letter) =
                        rest.as_bytes().first().filter(|c| c.is_ascii_alphabetic())
                    {
                        if rest.len() == 1 || rest[1..].starts_with('/') {
                            return Ok(format!(
                                "{}:\\{}",
                                (letter as char).to_ascii_uppercase(),
                                rest.get(2..).unwrap_or("").replace('/', "\\")
                            ));
                        }
                    }
                }
                Ok(path.replace('/', "\\"))
            }
            1 => Ok(path),
            2 if absolute => Ok(format!(
                "/mnt/{}{}",
                (drive as char).to_ascii_lowercase(),
                &path[2..]
            )),
            2 if drive.is_ascii_alphabetic() && path[1..].starts_with(':') => Err(InvalidInput),
            2 => Ok(path),
            _ => Err(InvalidInput),
        }
    })
}
