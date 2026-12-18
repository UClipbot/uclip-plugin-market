use std::alloc::{alloc as std_alloc, Layout};
use std::ptr::NonNull;
use std::slice;
use std::str;

pub const ERR_INVALID_INPUT: i64 = -1;
pub const ERR_LIMIT_EXCEEDED: i64 = -2;
pub const ERR_QR_NOT_FOUND: i64 = -3;
pub const ERR_MULTIPLE_QR_CODES: i64 = -4;
pub const ERR_EXECUTION_FAILED: i64 = -5;

/// Standard protocol error codes returned as negative `i64` values from `uclip_run`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginError {
    InvalidInput,
    LimitExceeded,
    QrNotFound,
    MultipleQrCodes,
    ExecutionFailed,
}

impl PluginError {
    #[inline]
    pub const fn code(self) -> i64 {
        match self {
            Self::InvalidInput => ERR_INVALID_INPUT,
            Self::LimitExceeded => ERR_LIMIT_EXCEEDED,
            Self::QrNotFound => ERR_QR_NOT_FOUND,
            Self::MultipleQrCodes => ERR_MULTIPLE_QR_CODES,
            Self::ExecutionFailed => ERR_EXECUTION_FAILED,
        }
    }
}

/// Borrowed row-major 8-bit grayscale image buffer from host memory.
#[derive(Debug, Clone, Copy)]
pub struct GrayImage<'a> {
    pub width: u32,
    pub height: u32,
    pub pixels: &'a [u8],
}

/// Allocate `len` bytes in linear memory for the host to write input data into.
///
/// Memory lives until the Wasm instance is discarded after a single run.
/// Returns `0` on invalid length or allocation failure.
pub fn alloc(len: i32) -> i32 {
    if len < 0 {
        return 0;
    }
    if len == 0 {
        return NonNull::<u8>::dangling().as_ptr() as usize as i32;
    }
    let size = len as usize;
    let Ok(layout) = Layout::from_size_align(size, 1) else {
        return 0;
    };
    // SAFETY: `size > 0` and alignment is 1 (a valid power of two).
    let ptr = unsafe { std_alloc(layout) };
    if ptr.is_null() {
        return 0;
    }
    let addr = ptr as usize;
    if addr > i32::MAX as usize {
        return 0;
    }
    addr as i32
}

/// Read raw bytes from host-populated input memory.
///
/// # Safety
/// The caller must guarantee `(ptr, len)` refers to a readable slice in Wasm linear memory
/// that remains valid for the duration of `'a`.
pub unsafe fn read_input_bytes<'a>(ptr: i32, len: i32) -> Result<&'a [u8], PluginError> {
    if len < 0 {
        return Err(PluginError::InvalidInput);
    }
    if len == 0 {
        return Ok(&[]);
    }
    if ptr <= 0 {
        return Err(PluginError::InvalidInput);
    }
    let slice = slice::from_raw_parts(ptr as usize as *const u8, len as usize);
    Ok(slice)
}

/// Read and validate UTF-8 text input according to UClip plugin protocol v1.
///
/// # Safety
/// The caller must guarantee `(ptr, len)` refers to readable Wasm linear memory when `len > 0`.
pub unsafe fn read_text_input<'a>(
    ptr: i32,
    len: i32,
    width: i32,
    height: i32,
) -> Result<&'a str, PluginError> {
    if width != 0 || height != 0 {
        return Err(PluginError::InvalidInput);
    }
    let bytes = read_input_bytes(ptr, len)?;
    str::from_utf8(bytes).map_err(|_| PluginError::InvalidInput)
}

/// Read and validate row-major 8-bit grayscale image input according to UClip plugin protocol v1.
///
/// # Safety
/// The caller must guarantee `(ptr, len)` refers to readable Wasm linear memory when `len > 0`.
pub unsafe fn read_image_input<'a>(
    ptr: i32,
    len: i32,
    width: i32,
    height: i32,
) -> Result<GrayImage<'a>, PluginError> {
    if width <= 0 || height <= 0 || len <= 0 {
        return Err(PluginError::InvalidInput);
    }
    let w = width as usize;
    let h = height as usize;
    let expected = w.checked_mul(h).ok_or(PluginError::LimitExceeded)?;
    if expected != len as usize {
        return Err(PluginError::InvalidInput);
    }
    let pixels = read_input_bytes(ptr, len)?;
    Ok(GrayImage {
        width: width as u32,
        height: height as u32,
        pixels,
    })
}

/// Allocate an output buffer pre-populated with the 8-byte little-endian `(width, height)` header
/// and filled with `fill_pixel` for all `width * height` grayscale pixels.
pub fn alloc_gray_image_output(
    width: u32,
    height: u32,
    fill_pixel: u8,
) -> Result<Vec<u8>, PluginError> {
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or(PluginError::LimitExceeded)?;
    let total_len = 8usize
        .checked_add(pixel_count)
        .ok_or(PluginError::LimitExceeded)?;
    if total_len > u32::MAX as usize {
        return Err(PluginError::LimitExceeded);
    }
    let mut buf = Vec::new();
    buf.try_reserve_exact(total_len)
        .map_err(|_| PluginError::LimitExceeded)?;
    buf.extend_from_slice(&width.to_le_bytes());
    buf.extend_from_slice(&height.to_le_bytes());
    buf.resize(total_len, fill_pixel);
    Ok(buf)
}

/// Leak output bytes for the host to read and pack `(ptr << 32) | len` into a non-negative `i64`.
pub fn pack_output(bytes: Vec<u8>) -> i64 {
    let len = bytes.len();
    if len > u32::MAX as usize {
        return PluginError::LimitExceeded.code();
    }
    let leaked: &'static mut [u8] = bytes.leak();
    let ptr = leaked.as_ptr() as usize;
    if ptr > i32::MAX as usize {
        return PluginError::LimitExceeded.code();
    }
    (((ptr as u64) << 32) | (len as u64)) as i64
}

/// Convert a plugin result into the UClip ABI `i64` return value.
pub fn finish(result: Result<Vec<u8>, PluginError>) -> i64 {
    match result {
        Ok(bytes) => pack_output(bytes),
        Err(err) => err.code(),
    }
}

/// The v2 host serializes full-color images as PNG instead of v1 grayscale rows.
pub enum Item<'a> {
    Text(&'a str),
    Png(&'a [u8]),
}

pub const MAX_ITEM_BYTES: usize = 22 * 1024 * 1024;

/// Read a v2 item. The host creates the PNG, so only check the signature and
/// dimensions against the ABI arguments here, without decompressing it.
///
/// # Safety
/// The caller must guarantee that `ptr` and `len` refer to readable Wasm memory.
pub unsafe fn read_item_input<'a>(
    ptr: i32,
    len: i32,
    width: i32,
    height: i32,
) -> Result<Item<'a>, PluginError> {
    if len <= 0 {
        return Err(PluginError::InvalidInput);
    }
    if len > MAX_ITEM_BYTES as i32 {
        return Err(PluginError::LimitExceeded);
    }
    if width == 0 && height == 0 {
        return read_text_input(ptr, len, width, height).map(Item::Text);
    }
    let bytes = read_input_bytes(ptr, len)?;
    if width <= 0
        || height <= 0
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        || bytes.get(16..20) != Some(&width.to_be_bytes())
        || bytes.get(20..24) != Some(&height.to_be_bytes())
    {
        return Err(PluginError::InvalidInput);
    }
    Ok(Item::Png(bytes))
}

/// Export the v2 ABI for text-only actions with a plugin-specific input budget.
/// Reject invalid or empty output before the host can copy it.
#[macro_export]
macro_rules! text_plugin {
    ($limit:expr, $transform:path) => {
        #[no_mangle]
        pub extern "C" fn uclip_alloc(len: i32) -> i32 {
            $crate::alloc(len)
        }

        #[no_mangle]
        pub extern "C" fn uclip_run(
            action: i32,
            ptr: i32,
            len: i32,
            width: i32,
            height: i32,
        ) -> i64 {
            if width != 0 || height != 0 || len <= 0 {
                return $crate::PluginError::InvalidInput.code();
            }
            if len as usize > ($limit as usize).min($crate::MAX_ITEM_BYTES) {
                return $crate::PluginError::LimitExceeded.code();
            }
            // SAFETY: The host populated the input returned by uclip_alloc.
            let input = unsafe { $crate::read_text_input(ptr, len, width, height) };
            $crate::finish(input.and_then(|text| {
                if text.contains('\0') {
                    return Err($crate::PluginError::InvalidInput);
                }
                let output: String = $transform(action, text)?;
                if output.len() > $crate::MAX_ITEM_BYTES {
                    return Err($crate::PluginError::LimitExceeded);
                }
                if output.is_empty() || output.contains('\0') {
                    return Err($crate::PluginError::InvalidInput);
                }
                Ok(output.into_bytes())
            }))
        }
    };
}

/// Transform nonblank lines independently. Preserve blank lines and line endings.
/// An invalid line rejects the entire operation before anything is copied.
pub fn map_lines(
    input: &str,
    mut run: impl FnMut(&str) -> Result<String, PluginError>,
) -> Result<String, PluginError> {
    let mut output = String::new();
    let mut changed = false;
    for line in input.split_inclusive('\n') {
        let body = line
            .strip_suffix("\r\n")
            .or_else(|| line.strip_suffix('\n'))
            .unwrap_or(line);
        if body.trim().is_empty() {
            output.push_str(body);
        } else {
            output.push_str(&run(body)?);
            changed = true;
        }
        output.push_str(&line[body.len()..]);
        if output.len() > MAX_ITEM_BYTES {
            return Err(PluginError::LimitExceeded);
        }
    }
    if !changed {
        return Err(PluginError::InvalidInput);
    }
    Ok(output)
}
