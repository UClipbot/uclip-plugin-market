use heck::{ToKebabCase, ToLowerCamelCase, ToShoutySnakeCase, ToSnakeCase, ToUpperCamelCase};
use uclip_plugin_sdk::PluginError::{self, InvalidInput};
uclip_plugin_sdk::text_plugin!(256 * 1024, convert);

fn convert(action: i32, input: &str) -> Result<String, PluginError> {
    let mut result = String::new();
    for line in input.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        if !body.trim().is_empty() {
            let name = match action {
                0 => body.to_lower_camel_case(),
                1 => body.to_upper_camel_case(),
                2 => body.to_snake_case(),
                3 => body.to_kebab_case(),
                4 => body.to_shouty_snake_case(),
                _ => return Err(InvalidInput),
            };
            if name.is_empty() {
                return Err(InvalidInput);
            }
            result.push_str(&name);
        }
        result.push_str(&line[body.len()..]);
    }
    if result.trim().is_empty() {
        return Err(InvalidInput);
    }
    Ok(result)
}
