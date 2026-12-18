use rqrr::{DeQRError, PreparedImage};
use uclip_plugin_sdk::{alloc, finish, read_image_input, GrayImage, PluginError};

const ACTION_SCAN: i32 = 0;
const MAX_DIMENSION: u32 = 16_384;
const MAX_PIXELS: usize = 33_554_432;

#[no_mangle]
pub extern "C" fn uclip_alloc(len: i32) -> i32 {
    alloc(len)
}

#[no_mangle]
pub extern "C" fn uclip_run(action: i32, ptr: i32, len: i32, width: i32, height: i32) -> i64 {
    let result = (|| {
        if action != ACTION_SCAN {
            return Err(PluginError::InvalidInput);
        }
        // SAFETY: Host allocates input via `uclip_alloc` and writes `len` bytes before invoking.
        let image = unsafe { read_image_input(ptr, len, width, height)? };
        scan_qr(image)
    })();

    finish(result)
}

fn scan_qr(image: GrayImage<'_>) -> Result<Vec<u8>, PluginError> {
    if image.width > MAX_DIMENSION
        || image.height > MAX_DIMENSION
        || image.pixels.len() > MAX_PIXELS
    {
        return Err(PluginError::LimitExceeded);
    }

    let width = image.width as usize;
    let height = image.height as usize;
    let pixels = image.pixels;

    let mut prepared =
        PreparedImage::prepare_from_greyscale(width, height, |x, y| pixels[y * width + x]);
    let grids = prepared.detect_grids();

    let mut decoded_text: Option<String> = None;
    let mut valid_qr_count: usize = 0;
    let mut had_encoding_error = false;

    for grid in grids {
        match grid.decode() {
            Ok((_meta, content)) => {
                valid_qr_count += 1;
                if valid_qr_count > 1 {
                    return Err(PluginError::MultipleQrCodes);
                }
                decoded_text = Some(content);
            }
            Err(DeQRError::EncodingError) => {
                valid_qr_count += 1;
                had_encoding_error = true;
                if valid_qr_count > 1 {
                    return Err(PluginError::MultipleQrCodes);
                }
            }
            Err(_) => {
                // Ignore candidate patterns that fail QR format/version/ECC decoding.
            }
        }
    }

    if let Some(text) = decoded_text {
        Ok(text.into_bytes())
    } else if had_encoding_error {
        Err(PluginError::InvalidInput)
    } else {
        Err(PluginError::QrNotFound)
    }
}
