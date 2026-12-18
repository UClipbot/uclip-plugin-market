use uclip_plugin_sdk::{alloc, finish, read_item_input, Item, PluginError, MAX_ITEM_BYTES};

#[no_mangle]
pub extern "C" fn uclip_alloc(len: i32) -> i32 {
    alloc(len)
}

#[no_mangle]
pub extern "C" fn uclip_run(action: i32, ptr: i32, len: i32, width: i32, height: i32) -> i64 {
    if action != 0 {
        return PluginError::InvalidInput.code();
    }
    // SAFETY: The host allocated and populated the input using uclip_alloc.
    let item = unsafe { read_item_input(ptr, len, width, height) };
    finish(item.and_then(|item| {
        let data = match item {
            Item::Text(text) => text.as_bytes(),
            Item::Png(bytes) => bytes,
        };
        if data.len() >= MAX_ITEM_BYTES {
            return Err(PluginError::LimitExceeded);
        }
        let mut output = Vec::with_capacity(data.len() + 1);
        output.push(1); // v2 file delivery. The host controls the path and extension.
        output.extend_from_slice(data);
        Ok(output)
    }))
}
