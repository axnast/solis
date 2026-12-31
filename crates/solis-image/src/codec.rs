//! Image codecs: PNG, JPEG, TIFF, GIF, BMP, WebP, QOI, TGA, OpenEXR, HDR and
//! generic "Solis Image" container (`.simg`) wrapping raw RGBA with metadata.
//! All decoding is offline and dependency-licence-audited (see docs/LICENSES.md).

use crate::surface::Surface;
use solis_core::{Result, SolisError};
use std::io::Cursor;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Tiff,
    Gif,
    Bmp,
    WebP,
    Qoi,
    Tga,
    Exr,
    Hdr,
    Pnm,
    Ico,
    Simg,
}

impl Format {
    pub fn from_path(path: &Path) -> Option<Format> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "png" => Format::Png,
            "jpg" | "jpeg" => Format::Jpeg,
            "tif" | "tiff" => Format::Tiff,
            "gif" => Format::Gif,
            "bmp" => Format::Bmp,
            "webp" => Format::WebP,
            "qoi" => Format::Qoi,
            "tga" => Format::Tga,
            "exr" => Format::Exr,
            "hdr" => Format::Hdr,
            "pnm" | "ppm" | "pgm" | "pbm" => Format::Pnm,
            "ico" => Format::Ico,
            "simg" => Format::Simg,
            _ => return None,
        })
    }

    pub fn extension(&self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
            Format::Tiff => "tiff",
            Format::Gif => "gif",
            Format::Bmp => "bmp",
            Format::WebP => "webp",
            Format::Qoi => "qoi",
            Format::Tga => "tga",
            Format::Exr => "exr",
            Format::Hdr => "hdr",
            Format::Pnm => "ppm",
            Format::Ico => "ico",
            Format::Simg => "simg",
        }
    }

    pub fn supports_alpha(&self) -> bool {
        !matches!(self, Format::Jpeg | Format::Bmp | Format::Pnm | Format::Hdr)
    }
}

/// Decode an image from bytes, guessing format from the extension or magic bytes.
pub fn decode(bytes: &[u8], hint: Option<Format>) -> Result<Surface> {
    let fmt = hint.or_else(|| detect_format(bytes));
    match fmt {
        Some(Format::Simg) => decode_simg(bytes),
        Some(Format::Exr) => crate::hdr::decode_exr(bytes),
        Some(Format::Hdr) => crate::hdr::decode_hdr(bytes),
        Some(Format::Tiff) => decode_tiff(bytes),
        Some(Format::Png) => decode_png(bytes),
        _ => {
            // Fall back to the `image` crate for the remaining common formats.
            let img = image::load_from_memory(bytes)
                .map_err(|e| SolisError::invalid(format!("image decode failed: {e}")))?;
            Ok(from_dynamic(img))
        }
    }
}

pub fn load(path: &Path) -> Result<Surface> {
    let bytes = std::fs::read(path).map_err(|e| solis_core::error::io_err(path, e))?;
    decode(&bytes, Format::from_path(path))
}

fn from_dynamic(img: image::DynamicImage) -> Surface {
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    Surface::from_rgba(w, h, rgba.into_raw())
}

/// Read the pixel dimensions of an encoded image from its header.
///
/// This never decodes pixels, so it is cheap enough to run over a whole folder
/// during an import scan. It exists because EXIF is frequently absent (PNG,
/// WebP, screenshots, files written by other editors), and a catalog that
/// records 0×0 for those files cannot sort, filter or lay out a grid by size.
///
/// Returns `None` when the header is truncated or the format is not one we can
/// read a size from; callers should fall back to decoding or leave it unknown.
pub fn probe_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let fmt = detect_format(bytes)?;
    match fmt {
        Format::Png => {
            // Signature (8) + length (4) + "IHDR" (4) + width (4) + height (4).
            if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
                return None;
            }
            let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
            let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
            (w > 0 && h > 0).then_some((w, h))
        }
        Format::Gif => {
            if bytes.len() < 10 {
                return None;
            }
            let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
            let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
            (w > 0 && h > 0).then_some((w, h))
        }
        Format::Bmp => {
            if bytes.len() < 26 {
                return None;
            }
            let w = i32::from_le_bytes(bytes[18..22].try_into().ok()?);
            let h = i32::from_le_bytes(bytes[22..26].try_into().ok()?);
            let w = w.unsigned_abs();
            let h = h.unsigned_abs();
            (w > 0 && h > 0).then_some((w, h))
        }
        Format::Jpeg => jpeg_dimensions(bytes),
        Format::WebP => webp_dimensions(bytes),
        // TIFF and the HDR containers keep their size in a directory that needs
        // more than a fixed-offset peek; the catalog simply leaves those unknown
        // rather than paying a full decode during a scan.
        _ => None,
    }
}

/// Walk the JPEG marker segments to the SOFn frame header.
fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2; // skip SOI
    while i + 4 <= bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        // Skip fill bytes.
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        let marker = *bytes.get(i)?;
        i += 1;
        match marker {
            // Standalone markers with no length field.
            0xD8 | 0x01 | 0xD0..=0xD7 => continue,
            // End of image / start of scan: no frame header ahead.
            0xD9 | 0xDA => return None,
            _ => {}
        }
        let len = u16::from_be_bytes([*bytes.get(i)?, *bytes.get(i + 1)?]) as usize;
        if len < 2 {
            return None;
        }
        // SOF0..SOF15, excluding DHT (C4), JPG (C8) and DAC (CC).
        if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            if i + 7 > bytes.len() {
                return None;
            }
            let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
            let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            return (w > 0 && h > 0).then_some((w, h));
        }
        i += len;
    }
    None
}

/// WebP: VP8 (lossy), VP8L (lossless) or VP8X (extended).
fn webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 30 {
        return None;
    }
    match &bytes[12..16] {
        b"VP8 " => {
            // Frame tag (3) + start code 9D 01 2A + 14-bit width/height.
            if bytes.len() < 30 || bytes[23..26] != [0x9D, 0x01, 0x2A] {
                return None;
            }
            let w = u16::from_le_bytes([bytes[26], bytes[27]]) as u32 & 0x3FFF;
            let h = u16::from_le_bytes([bytes[28], bytes[29]]) as u32 & 0x3FFF;
            (w > 0 && h > 0).then_some((w, h))
        }
        b"VP8L" => {
            if bytes.len() < 25 || bytes[20] != 0x2F {
                return None;
            }
            let b = &bytes[21..25];
            let w = 1 + ((b[0] as u32 | ((b[1] as u32) << 8)) & 0x3FFF);
            let h = 1
                + ((((b[1] as u32) >> 6) | ((b[2] as u32) << 2) | ((b[3] as u32) << 10)) & 0x3FFF);
            (w > 0 && h > 0).then_some((w, h))
        }
        b"VP8X" => {
            let w = 1 + (bytes[24] as u32 | (bytes[25] as u32) << 8 | (bytes[26] as u32) << 16);
            let h = 1 + (bytes[27] as u32 | (bytes[28] as u32) << 8 | (bytes[29] as u32) << 16);
            (w > 0 && h > 0).then_some((w, h))
        }
        _ => None,
    }
}

pub fn detect_format(bytes: &[u8]) -> Option<Format> {
    if bytes.len() < 12 {
        return None;
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(Format::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        Some(Format::Jpeg)
    } else if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        Some(Format::Tiff)
    } else if bytes.starts_with(b"GIF8") {
        Some(Format::Gif)
    } else if bytes.starts_with(b"BM") {
        Some(Format::Bmp)
    } else if &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(Format::WebP)
    } else if bytes.starts_with(b"qoif") {
        Some(Format::Qoi)
    } else if &bytes[0..4] == b"\x76\x2f\x31\x01" {
        Some(Format::Exr)
    } else if bytes.starts_with(b"#?RADIANCE") || bytes.starts_with(b"#?RGBE") {
        Some(Format::Hdr)
    } else if bytes.starts_with(b"P6") || bytes.starts_with(b"P5") || bytes.starts_with(b"P3") {
        Some(Format::Pnm)
    } else if bytes.starts_with(b"\x00\x00\x01\x00") {
        Some(Format::Ico)
    } else if bytes.starts_with(b"SOLISIMG") {
        Some(Format::Simg)
    } else {
        None
    }
}

fn decode_png(bytes: &[u8]) -> Result<Surface> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder
        .read_info()
        .map_err(|e| SolisError::invalid(format!("png header: {e}")))?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| SolisError::invalid(format!("png decode: {e}")))?;
    let (w, h) = (info.width, info.height);
    let data = &buf[..info.buffer_size()];
    let mut out = Surface::new(w, h);
    let color_type = info.color_type;
    match color_type {
        png::ColorType::Rgba => {
            out.data = data.to_vec();
        }
        png::ColorType::Rgb => {
            for (i, px) in data.as_chunks::<3>().0.iter().enumerate() {
                let o = i * 4;
                out.data[o] = px[0];
                out.data[o + 1] = px[1];
                out.data[o + 2] = px[2];
                out.data[o + 3] = 255;
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for (i, px) in data.as_chunks::<2>().0.iter().enumerate() {
                let o = i * 4;
                out.data[o] = px[0];
                out.data[o + 1] = px[0];
                out.data[o + 2] = px[0];
                out.data[o + 3] = px[1];
            }
        }
        png::ColorType::Grayscale => {
            for (i, &v) in data.iter().enumerate() {
                let o = i * 4;
                out.data[o] = v;
                out.data[o + 1] = v;
                out.data[o + 2] = v;
                out.data[o + 3] = 255;
            }
        }
        png::ColorType::Indexed => {
            return Err(SolisError::invalid("indexed PNG should have been expanded"));
        }
    }
    Ok(out)
}

fn decode_tiff(bytes: &[u8]) -> Result<Surface> {
    let mut dec = tiff::decoder::Decoder::new(Cursor::new(bytes))
        .map_err(|e| SolisError::invalid(format!("tiff header: {e}")))?;
    let (w, h) = dec
        .dimensions()
        .map_err(|e| SolisError::invalid(format!("tiff dims: {e}")))?;
    let rgba = dec
        .read_image()
        .map_err(|e| SolisError::invalid(format!("tiff decode: {e}")))?;
    let mut out = Surface::new(w, h);
    match rgba {
        tiff::decoder::DecodingResult::U8(data) => {
            let channels = (data.len() / (w as usize * h as usize)).max(1);
            for i in 0..(w as usize * h as usize) {
                let o = i * 4;
                let s = i * channels;
                out.data[o] = data[s];
                out.data[o + 1] = if channels > 1 { data[s + 1] } else { data[s] };
                out.data[o + 2] = if channels > 2 { data[s + 2] } else { data[s] };
                out.data[o + 3] = if channels > 3 { data[s + 3] } else { 255 };
            }
        }
        tiff::decoder::DecodingResult::U16(data) => {
            let channels = (data.len() / (w as usize * h as usize)).max(1);
            for i in 0..(w as usize * h as usize) {
                let o = i * 4;
                let s = i * channels;
                let conv = |v: u16| (v >> 8) as u8;
                out.data[o] = conv(data[s]);
                out.data[o + 1] = conv(if channels > 1 { data[s + 1] } else { data[s] });
                out.data[o + 2] = conv(if channels > 2 { data[s + 2] } else { data[s] });
                out.data[o + 3] = if channels > 3 { conv(data[s + 3]) } else { 255 };
            }
        }
        _ => return Err(SolisError::unsupported("TIFF sample format")),
    }
    Ok(out)
}

/// Encode a surface to the chosen format.
pub fn encode(s: &Surface, format: Format, quality: u8) -> Result<Vec<u8>> {
    match format {
        Format::Simg => Ok(encode_simg(s)),
        Format::Png => encode_png(s),
        Format::Jpeg
        | Format::WebP
        | Format::Bmp
        | Format::Gif
        | Format::Tga
        | Format::Qoi
        | Format::Ico => {
            let dynimg = image::RgbaImage::from_raw(s.width, s.height, s.data.clone())
                .ok_or_else(|| SolisError::invalid("invalid surface buffer"))?;
            let mut cursor = Cursor::new(Vec::new());
            let dyn_image = image::DynamicImage::ImageRgba8(dynimg);
            let img_format = match format {
                Format::Jpeg => image::ImageFormat::Jpeg,
                Format::WebP => image::ImageFormat::WebP,
                Format::Bmp => image::ImageFormat::Bmp,
                Format::Gif => image::ImageFormat::Gif,
                Format::Tga => image::ImageFormat::Tga,
                Format::Qoi => image::ImageFormat::Qoi,
                Format::Ico => image::ImageFormat::Ico,
                _ => unreachable!(),
            };
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(
                &mut cursor,
                quality.clamp(1, 100),
            );
            if format == Format::Jpeg {
                enc.encode_image(&dyn_image.to_rgb8())
                    .map_err(|e| SolisError::other(format!("jpeg encode: {e}")))?;
            } else {
                dyn_image
                    .write_to(&mut cursor, img_format)
                    .map_err(|e| SolisError::other(format!("encode: {e}")))?;
            }
            Ok(cursor.into_inner())
        }
        Format::Tiff => {
            let mut cursor = Cursor::new(Vec::new());
            let mut enc = tiff::encoder::TiffEncoder::new(&mut cursor)
                .map_err(|e| SolisError::other(format!("tiff encode: {e}")))?;
            enc.write_image::<tiff::encoder::colortype::RGBA8>(s.width, s.height, &s.data)
                .map_err(|e| SolisError::other(format!("tiff write: {e}")))?;
            Ok(cursor.into_inner())
        }
        Format::Exr => crate::hdr::encode_exr(s),
        Format::Hdr | Format::Pnm => Err(SolisError::unsupported("encoding this format")),
    }
}

fn encode_png(s: &Surface) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, s.width, s.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Balanced);
        let mut writer = encoder
            .write_header()
            .map_err(|e| SolisError::other(format!("png header: {e}")))?;
        writer
            .write_image_data(&s.data)
            .map_err(|e| SolisError::other(format!("png write: {e}")))?;
    }
    Ok(out)
}

pub fn save(s: &Surface, path: &Path, quality: u8) -> Result<()> {
    let fmt = Format::from_path(path).unwrap_or(Format::Png);
    let bytes = encode(s, fmt, quality)?;
    solis_core::error::write_file_atomic(path, &bytes)
}

const SIMG_MAGIC: &[u8; 8] = b"SOLISIMG";
const SIMG_VERSION: u16 = 1;

/// Solis native image container: magic + version + dims + zlib-compressed RGBA.
pub fn encode_simg(s: &Surface) -> Vec<u8> {
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;
    let mut out = Vec::with_capacity(s.data.len() / 2 + 32);
    out.extend_from_slice(SIMG_MAGIC);
    out.extend_from_slice(&SIMG_VERSION.to_le_bytes());
    out.extend_from_slice(&s.width.to_le_bytes());
    out.extend_from_slice(&s.height.to_le_bytes());
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::new(6));
    enc.write_all(&s.data).expect("in-memory write");
    let compressed = enc.finish().expect("in-memory finish");
    out.extend_from_slice(&compressed);
    out
}

pub fn decode_simg(bytes: &[u8]) -> Result<Surface> {
    use flate2::read::ZlibDecoder;
    use std::io::Read;
    if bytes.len() < 18 || &bytes[0..8] != SIMG_MAGIC {
        return Err(SolisError::invalid("not a .simg file"));
    }
    let ver = u16::from_le_bytes([bytes[8], bytes[9]]);
    if ver != SIMG_VERSION {
        return Err(SolisError::unsupported(format!(".simg version {ver}")));
    }
    let w = u32::from_le_bytes([bytes[10], bytes[11], bytes[12], bytes[13]]);
    let h = u32::from_le_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]);
    let expected = w as usize * h as usize * 4;
    if expected > 512 * 1024 * 1024 {
        return Err(SolisError::ResourceLimit(format!(
            "image too large: {w}x{h}"
        )));
    }
    let mut dec = ZlibDecoder::new(&bytes[18..]);
    let mut data = Vec::with_capacity(expected);
    dec.read_to_end(&mut data)
        .map_err(|e| SolisError::invalid(format!(".simg decompress: {e}")))?;
    if data.len() != expected {
        return Err(SolisError::invalid(format!(
            ".simg size mismatch: got {} expected {}",
            data.len(),
            expected
        )));
    }
    Ok(Surface::from_rgba(w, h, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use solis_color::Rgba8;

    fn sample() -> Surface {
        let mut s = Surface::new(16, 12);
        for y in 0..12 {
            for x in 0..16 {
                s.set(x, y, Rgba8::new((x * 16) as u8, (y * 20) as u8, 128, 255));
            }
        }
        s
    }

    #[test]
    fn png_roundtrip() {
        let s = sample();
        let bytes = encode(&s, Format::Png, 100).unwrap();
        assert_eq!(detect_format(&bytes), Some(Format::Png));
        let back = decode(&bytes, None).unwrap();
        assert_eq!(back.width, 16);
        assert_eq!(back.get(5, 5), s.get(5, 5));
    }

    #[test]
    fn probe_dimensions_reads_png_header_without_decoding() {
        let s = sample();
        let bytes = encode(&s, Format::Png, 100).unwrap();
        assert_eq!(probe_dimensions(&bytes), Some((16, 12)));
    }

    #[test]
    fn probe_dimensions_reads_jpeg_and_webp() {
        let s = sample();
        let jpeg = encode(&s, Format::Jpeg, 90).unwrap();
        assert_eq!(probe_dimensions(&jpeg), Some((16, 12)));
        let webp = encode(&s, Format::WebP, 90).unwrap();
        assert_eq!(probe_dimensions(&webp), Some((16, 12)));
    }

    #[test]
    fn probe_dimensions_rejects_truncated_and_unknown_data() {
        let s = sample();
        let png = encode(&s, Format::Png, 100).unwrap();
        // A header cut short must not produce a bogus size.
        assert_eq!(probe_dimensions(&png[..20]), None);
        assert_eq!(probe_dimensions(b"not an image at all"), None);
        assert_eq!(probe_dimensions(&[]), None);
    }

    #[test]
    fn simg_roundtrip() {
        let s = sample();
        let bytes = encode_simg(&s);
        let back = decode_simg(&bytes).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn corrupt_simg_rejected() {
        let bad = b"SOLISIMG\x01\x00\x01\x00\x00\x00\x01\x00\x00\x00garbage";
        assert!(decode_simg(bad).is_err());
    }

    #[test]
    fn bmp_roundtrip() {
        let s = sample();
        let bytes = encode(&s, Format::Bmp, 100).unwrap();
        let back = decode(&bytes, None).unwrap();
        assert_eq!(back.width, 16);
        assert_eq!(back.height, 12);
    }
}
