use base64::{encoded_len, engine::general_purpose, Engine};
use std::borrow::Cow;
use uclip_plugin_sdk::{alloc, finish, read_item_input, Item, PluginError, MAX_ITEM_BYTES};

const MAX_RAW_BYTES: usize = 16 * 1024 * 1024;

// Keep the primary shortcut and the original three action indices stable.
const ENCODE: i32 = 0;
const DECODE: i32 = 1;
const DECODE_FILE: i32 = 2;
const ENCODE_URL: i32 = 3;
const ENCODE_DATA_URL: i32 = 4;
const DECODE_TEXT: i32 = 5;

#[no_mangle]
pub extern "C" fn uclip_alloc(len: i32) -> i32 {
    alloc(len)
}

#[no_mangle]
pub extern "C" fn uclip_run(action: i32, ptr: i32, len: i32, width: i32, height: i32) -> i64 {
    // SAFETY: The host allocated and populated the input using uclip_alloc.
    let input = unsafe { read_item_input(ptr, len, width, height) };
    finish(input.and_then(|item| match (action, item) {
        (ENCODE | ENCODE_URL | ENCODE_DATA_URL, item) => encode(action, item),
        (DECODE | DECODE_FILE | DECODE_TEXT, Item::Text(text)) => decode(action, text),
        _ => Err(PluginError::InvalidInput),
    }))
}

fn encode(action: i32, item: Item<'_>) -> Result<Vec<u8>, PluginError> {
    let (bytes, header) = match item {
        Item::Text(text) => (text.as_bytes(), "data:text/plain;charset=utf-8;base64,"),
        Item::Png(png) => (png, "data:image/png;base64,"),
    };
    let prefix = if action == ENCODE_DATA_URL {
        header
    } else {
        ""
    };
    let (engine, padded) = if action == ENCODE_URL {
        (&general_purpose::URL_SAFE_NO_PAD, false)
    } else {
        (&general_purpose::STANDARD, true)
    };
    let len = encoded_len(bytes.len(), padded).ok_or(PluginError::LimitExceeded)?;
    if bytes.len() > MAX_RAW_BYTES || len > MAX_ITEM_BYTES - prefix.len() {
        return Err(PluginError::LimitExceeded);
    }
    let mut output = String::with_capacity(prefix.len() + len);
    output.push_str(prefix);
    engine.encode_string(bytes, &mut output);
    Ok(output.into_bytes())
}

fn data_url(input: &str) -> Result<(&str, bool), PluginError> {
    let (header, body) = input.split_once(',').ok_or(PluginError::InvalidInput)?;
    let (meta, encoding) = header.rsplit_once(';').ok_or(PluginError::InvalidInput)?;
    if !encoding.trim_ascii().eq_ignore_ascii_case("base64") {
        return Err(PluginError::InvalidInput);
    }
    let mut fields = meta.split(';').map(str::trim_ascii);
    let mime = fields.next().unwrap_or_default();
    if !mime.is_empty()
        && !mime.split_once('/').is_some_and(|(kind, subtype)| {
            !kind.is_empty()
                && !subtype.is_empty()
                && !subtype.contains('/')
                && !mime
                    .bytes()
                    .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        })
    {
        return Err(PluginError::InvalidInput);
    }
    // Parameters never select a file name, a path or a decoder.
    if fields.any(|field| field.split_once('=').is_none_or(|(key, _)| key.is_empty())) {
        return Err(PluginError::InvalidInput);
    }
    Ok((body, mime.eq_ignore_ascii_case("application/octet-stream")))
}

fn compact_body(body: &str, is_data_url: bool) -> Result<Cow<'_, [u8]>, PluginError> {
    // Normal input can be decoded directly from the host buffer. Only folded
    // or percent-escaped input needs another copy in Wasm linear memory.
    if !body.is_empty() && !body.bytes().any(|b| b <= b' ' || b == b'%') {
        return Ok(Cow::Borrowed(body.as_bytes()));
    }
    let mut compact = Vec::with_capacity(body.len());
    let mut bytes = body.bytes();
    while let Some(mut byte) = bytes.next() {
        // Only data URLs interpret percent escapes. A literal '+' stays a '+'.
        if is_data_url && byte == b'%' {
            let mut hex = || {
                bytes
                    .next()
                    .and_then(|c| (c as char).to_digit(16))
                    .ok_or(PluginError::InvalidInput)
            };
            byte = (hex()? * 16 + hex()?) as u8;
        }
        if !byte.is_ascii_whitespace() {
            compact.push(byte);
        }
    }
    if compact.is_empty() {
        return Err(PluginError::InvalidInput);
    }
    Ok(Cow::Owned(compact))
}

fn decode(action: i32, text: &str) -> Result<Vec<u8>, PluginError> {
    let input = text.trim_ascii();
    let is_data_url = input
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("data:"));
    let (body, binary) = if is_data_url {
        data_url(&input[5..])?
    } else {
        (input, false)
    };
    let compact = compact_body(body, is_data_url)?;
    if compact.len() > MAX_RAW_BYTES.div_ceil(3) * 4 {
        return Err(PluginError::LimitExceeded);
    }
    // Select one alphabet and padding mode. Reject mixed alphabets and partial padding.
    let url = compact.iter().any(|&c| matches!(c, b'-' | b'_'));
    let engine = match (url, compact.ends_with(b"=")) {
        (false, true) => &general_purpose::STANDARD,
        (false, false) => &general_purpose::STANDARD_NO_PAD,
        (true, true) => &general_purpose::URL_SAFE,
        (true, false) => &general_purpose::URL_SAFE_NO_PAD,
    };
    // Only "bytes" outputs have a delivery tag. A text output must be lossless.
    let tagged = action != DECODE_TEXT;
    let mut output = Vec::new();
    if tagged {
        output.push(u8::from(action == DECODE_FILE || binary));
    }
    engine
        .decode_vec(compact, &mut output)
        .map_err(|_| PluginError::InvalidInput)?;
    if output.len() > MAX_RAW_BYTES + usize::from(tagged) {
        return Err(PluginError::LimitExceeded);
    }
    if action == DECODE_TEXT {
        let text = std::str::from_utf8(&output).map_err(|_| PluginError::InvalidInput)?;
        if text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
        {
            return Err(PluginError::InvalidInput);
        }
    }
    Ok(output)
}
