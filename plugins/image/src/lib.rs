use std::io::{Cursor, Write};
use uclip_plugin_sdk::{
    alloc, finish, read_item_input, Item,
    PluginError::{self, InvalidInput, LimitExceeded},
};

const MAX_PIXELS: usize = 4 * 1024 * 1024;

#[no_mangle]
pub extern "C" fn uclip_alloc(len: i32) -> i32 {
    alloc(len)
}

#[no_mangle]
pub extern "C" fn uclip_run(action: i32, ptr: i32, len: i32, width: i32, height: i32) -> i64 {
    // SAFETY: the host copied input bytes to the buffer from uclip_alloc.
    let item = unsafe { read_item_input(ptr, len, width, height) };
    finish(item.and_then(|item| match item {
        Item::Png(bytes) if (0..4).contains(&action) => {
            convert(action, bytes, width as usize, height as usize)
        }
        _ => Err(InvalidInput),
    }))
}

fn convert(action: i32, bytes: &[u8], w: usize, h: usize) -> Result<Vec<u8>, PluginError> {
    if w > 16384 || h > 16384 || w * h > MAX_PIXELS || bytes.len() > 16 * 1024 * 1024 {
        return Err(LimitExceeded);
    }
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info().map_err(|_| InvalidInput)?;
    let mut data = vec![0; w * h * 4];
    let info = reader.next_frame(&mut data).map_err(|_| InvalidInput)?;
    if info.color_type != png::ColorType::Rgba
        || info.width as usize != w
        || info.height as usize != h
    {
        return Err(InvalidInput);
    }
    drop(reader);
    let mut out = vec![1]; // host-owned file
    if action == 1 {
        half(&mut data, w, h);
        let mut encoder = png::Encoder::new(&mut out, w.div_ceil(2) as u32, h.div_ceil(2) as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(|_| LimitExceeded)?;
        writer.write_image_data(&data).map_err(|_| LimitExceeded)?;
        writer.finish().map_err(|_| LimitExceeded)?;
    } else {
        // JPEG cannot represent transparency. Composite on white in place.
        for i in 0..w * h {
            let alpha = data[4 * i + 3] as u32;
            for c in 0..3 {
                let color = data[4 * i + c] as u32;
                data[3 * i + c] = (255 - ((255 - color) * alpha + 127) / 255) as u8;
            }
        }
        let quality = if action == 0 { 65 } else { 92 };
        jpeg_encoder::Encoder::new(&mut out, quality)
            .encode(
                &data[..w * h * 3],
                w as u16,
                h as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|_| InvalidInput)?;
        if action == 3 {
            out = pdf(&out[1..], w, h);
        }
    }
    Ok(out)
}

// Box filter in premultiplied alpha, keeping the edge row/column of odd sizes.
fn half(data: &mut Vec<u8>, w: usize, h: usize) {
    let mut dst = 0;
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let mut sum = [0u32; 3];
            let mut alpha = 0;
            let mut count = 0;
            for row in y..(y + 2).min(h) {
                for col in x..(x + 2).min(w) {
                    let src = (row * w + col) * 4;
                    let a = data[src + 3] as u32;
                    for c in 0..3 {
                        sum[c] += data[src + c] as u32 * a;
                    }
                    alpha += a;
                    count += 1;
                }
            }
            for c in 0..3 {
                data[dst + c] = ((sum[c] + alpha / 2) / alpha.max(1)) as u8;
            }
            data[dst + 3] = ((alpha + count / 2) / count) as u8;
            dst += 4;
        }
    }
    data.truncate(dst);
}

fn pdf(jpeg: &[u8], w: usize, h: usize) -> Vec<u8> {
    // Offsets start at the PDF signature, after the UClip delivery byte.
    let mut out = b"\x01%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    let draw = format!("q\n{w} 0 0 {h} 0 0 cm\n/Im0 Do\nQ\n");
    let objects=[
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>"),
        format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>",jpeg.len()),
        format!("<< /Length {} >>",draw.len()),
    ];
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len() - 1);
        writeln!(out, "{} 0 obj\n{object}", i + 1).unwrap();
        if i >= 3 {
            out.extend_from_slice(b"stream\n");
            out.extend_from_slice(if i == 3 { jpeg } else { draw.as_bytes() });
            out.extend_from_slice(b"\nendstream\n");
        }
        out.extend_from_slice(b"endobj\n");
    }
    let xref = out.len() - 1;
    out.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        writeln!(out, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(
        out,
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"
    )
    .unwrap();
    out
}
