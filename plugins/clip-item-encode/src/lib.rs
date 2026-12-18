use qrcode::types::QrError;
use qrcode::{Color, EcLevel, QrCode};
use uclip_plugin_sdk::{alloc, alloc_gray_image_output, finish, read_text_input, PluginError};

const ACTION_QR: i32 = 0;
const QUIET_ZONE_MODULES: usize = 4;
const MODULE_PX: usize = 5;
const DARK_PIXEL: u8 = 0;
const LIGHT_PIXEL: u8 = 255;

#[no_mangle]
pub extern "C" fn uclip_alloc(len: i32) -> i32 {
    alloc(len)
}

#[no_mangle]
pub extern "C" fn uclip_run(action: i32, ptr: i32, len: i32, width: i32, height: i32) -> i64 {
    let result = (|| {
        if action != ACTION_QR {
            return Err(PluginError::InvalidInput);
        }
        // SAFETY: Host allocates input via `uclip_alloc` and writes `len` bytes before invoking.
        let text = unsafe { read_text_input(ptr, len, width, height)? };
        encode_qr(text)
    })();

    finish(result)
}

fn encode_qr(text: &str) -> Result<Vec<u8>, PluginError> {
    if text.is_empty() {
        return Err(PluginError::InvalidInput);
    }

    let bytes = text.as_bytes();
    let code = match QrCode::with_error_correction_level(bytes, EcLevel::M) {
        Ok(code) => code,
        Err(QrError::DataTooLong) => QrCode::with_error_correction_level(bytes, EcLevel::L)
            .map_err(|err| match err {
                QrError::DataTooLong => PluginError::LimitExceeded,
                _ => PluginError::ExecutionFailed,
            })?,
        Err(_) => return Err(PluginError::ExecutionFailed),
    };

    let qr_modules = code.width();
    let total_modules = qr_modules
        .checked_add(QUIET_ZONE_MODULES * 2)
        .ok_or(PluginError::LimitExceeded)?;
    let img_size = total_modules
        .checked_mul(MODULE_PX)
        .ok_or(PluginError::LimitExceeded)?;
    let img_size_u32 = u32::try_from(img_size).map_err(|_| PluginError::LimitExceeded)?;

    let mut out = alloc_gray_image_output(img_size_u32, img_size_u32, LIGHT_PIXEL)?;
    let colors = code.into_colors();

    for my in 0..qr_modules {
        let py_base = (my + QUIET_ZONE_MODULES) * MODULE_PX;
        for mx in 0..qr_modules {
            if colors[my * qr_modules + mx] == Color::Dark {
                let px_base = (mx + QUIET_ZONE_MODULES) * MODULE_PX;
                for dy in 0..MODULE_PX {
                    let row_start = 8 + (py_base + dy) * img_size + px_base;
                    out[row_start..row_start + MODULE_PX].fill(DARK_PIXEL);
                }
            }
        }
    }

    Ok(out)
}
