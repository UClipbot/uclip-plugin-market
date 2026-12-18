use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use uclip_plugin_sdk::PluginError::{self, InvalidInput};
uclip_plugin_sdk::text_plugin!(1024 * 1024, hash);

fn hash(action: i32, input: &str) -> Result<String, PluginError> {
    let bytes = input.as_bytes();
    Ok(match action {
        0 => format!("{:x}", Sha256::digest(bytes)),
        1 => format!("{:x}", Sha512::digest(bytes)),
        2 => format!("{:x}", Sha1::digest(bytes)),
        3 => format!("{:x}", Md5::digest(bytes)),
        4 => format!("{:08x}", crc32fast::hash(bytes)),
        _ => return Err(InvalidInput),
    })
}
