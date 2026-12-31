//! Adobe Photoshop (PSD) interoperability: import layers and export layered PSDs.
//!
//! Reading uses the `psd` crate (parses layer records, blend modes, opacity, visibility
//! and channel data). Writing is an original, minimal PSD v1 writer: 8-bit RGB(A),
//! uncompressed channels, per-layer names, blend-mode keys, opacity, visibility,
//! and a flattened composite image for viewers that ignore layers.

use crate::surface::Surface;
use solis_color::{BlendMode, Rgba8};
use solis_core::{Result, SolisError};

/// One imported layer.
#[derive(Debug, Clone)]
pub struct PsdLayerData {
    pub name: String,
    pub surface: Surface,
    pub left: i32,
    pub top: i32,
    pub opacity: f32,
    pub visible: bool,
    pub blend_mode: BlendMode,
}

/// Imported PSD document.
#[derive(Debug, Clone)]
pub struct PsdDocument {
    pub width: u32,
    pub height: u32,
    pub layers: Vec<PsdLayerData>,
    /// Flattened composite stored in the PSD, if present.
    pub composite: Option<Surface>,
}

/// The `psd` crate keeps its `BlendMode` enum private, so we map by its debug name.
fn map_blend(b: &impl std::fmt::Debug) -> BlendMode {
    let name = format!("{b:?}");
    match name.as_str() {
        "Multiply" => BlendMode::Multiply,
        "Screen" => BlendMode::Screen,
        "Overlay" => BlendMode::Overlay,
        "Darken" => BlendMode::Darken,
        "Lighten" => BlendMode::Lighten,
        "ColorDodge" => BlendMode::ColorDodge,
        "ColorBurn" => BlendMode::ColorBurn,
        "HardLight" => BlendMode::HardLight,
        "SoftLight" => BlendMode::SoftLight,
        "Difference" => BlendMode::Difference,
        "Exclusion" => BlendMode::Exclusion,
        "Hue" => BlendMode::Hue,
        "Saturation" => BlendMode::Saturation,
        "Color" => BlendMode::Color,
        "Luminosity" => BlendMode::Luminosity,
        "LinearDodge" => BlendMode::Add,
        "LinearBurn" | "Subtract" => BlendMode::Subtract,
        "Divide" => BlendMode::Divide,
        _ => BlendMode::Normal,
    }
}

fn blend_key(mode: BlendMode) -> &'static [u8; 4] {
    match mode {
        BlendMode::Normal => b"norm",
        BlendMode::Multiply => b"mul ",
        BlendMode::Screen => b"scrn",
        BlendMode::Overlay => b"over",
        BlendMode::Darken => b"dark",
        BlendMode::Lighten => b"lite",
        BlendMode::ColorDodge => b"div ",
        BlendMode::ColorBurn => b"idiv",
        BlendMode::HardLight => b"hLit",
        BlendMode::SoftLight => b"sLit",
        BlendMode::Difference => b"diff",
        BlendMode::Exclusion => b"smud",
        BlendMode::Hue => b"hue ",
        BlendMode::Saturation => b"sat ",
        BlendMode::Color => b"colr",
        BlendMode::Luminosity => b"lum ",
        BlendMode::Add => b"lddg",
        BlendMode::Subtract => b"fsub",
        BlendMode::Divide => b"fdiv",
    }
}

/// Parse a PSD file into layers and composite.
pub fn read_psd(bytes: &[u8]) -> Result<PsdDocument> {
    let psd = psd::Psd::from_bytes(bytes).map_err(|e| SolisError::invalid(format!("psd: {e}")))?;
    let width = psd.width();
    let height = psd.height();
    if width == 0 || height == 0 || (width as u64) * (height as u64) > 200_000_000 {
        return Err(SolisError::ResourceLimit(format!(
            "psd dimensions {width}x{height}"
        )));
    }
    let mut layers = Vec::new();
    for l in psd.layers() {
        let lw = l.width() as u32;
        let lh = l.height() as u32;
        if lw == 0 || lh == 0 {
            continue;
        }
        // Section dividers (group markers) have no pixels.
        let rgba = l.rgba();
        if rgba.len() < (lw * lh * 4) as usize {
            continue;
        }
        let surface = Surface::from_rgba(lw, lh, rgba[..(lw * lh * 4) as usize].to_vec());
        layers.push(PsdLayerData {
            name: l.name().to_string(),
            surface,
            left: l.layer_left(),
            top: l.layer_top(),
            opacity: l.opacity() as f32 / 255.0,
            visible: !l.visible(), // the crate exposes the raw hidden flag bit
            blend_mode: map_blend(&l.blend_mode()),
        });
    }
    // Use the stored merged image; recompositing the layer list with Solis' own
    // compositor is also available via `flatten_layers`.
    let flat = psd.rgba();
    // The crate returns layers top-first; Solis uses bottom-to-top everywhere.
    layers.reverse();
    let composite = if flat.len() == (width * height * 4) as usize {
        Some(Surface::from_rgba(width, height, flat))
    } else {
        None
    };
    Ok(PsdDocument {
        width,
        height,
        layers,
        composite,
    })
}

/// Export a stack of layers as a PSD. `layers` are in bottom-to-top order.
/// `composite` is the flattened image written to the merged image data section.
pub fn write_psd(
    width: u32,
    height: u32,
    layers: &[PsdLayerData],
    composite: &Surface,
) -> Result<Vec<u8>> {
    if width == 0 || height == 0 || composite.width != width || composite.height != height {
        return Err(SolisError::invalid("psd export: invalid dimensions"));
    }
    let mut out: Vec<u8> = Vec::with_capacity(1024 + composite.data.len());
    // ---- File header ----
    out.extend_from_slice(b"8BPS");
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&[0u8; 6]);
    out.extend_from_slice(&4u16.to_be_bytes()); // RGBA
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&8u16.to_be_bytes()); // depth
    out.extend_from_slice(&3u16.to_be_bytes()); // RGB color mode
                                                // ---- Color mode data ----
    out.extend_from_slice(&0u32.to_be_bytes());
    // ---- Image resources ----
    out.extend_from_slice(&0u32.to_be_bytes());

    // ---- Layer and mask information ----
    let mut layer_info: Vec<u8> = Vec::new();
    // Layer count: negative => first alpha channel is the merged transparency.
    layer_info.extend_from_slice(&(-(layers.len() as i16)).to_be_bytes());
    for l in layers {
        let lw = l.surface.width as i32;
        let lh = l.surface.height as i32;
        let top = l.top;
        let left = l.left;
        let bottom = top + lh;
        let right = left + lw;
        layer_info.extend_from_slice(&top.to_be_bytes());
        layer_info.extend_from_slice(&left.to_be_bytes());
        layer_info.extend_from_slice(&bottom.to_be_bytes());
        layer_info.extend_from_slice(&right.to_be_bytes());
        layer_info.extend_from_slice(&4u16.to_be_bytes()); // channels
        let chan_len = 2u32 + (lw as u32 * lh as u32);
        // Channel ids: -1 alpha, 0 R, 1 G, 2 B
        for id in [-1i16, 0, 1, 2] {
            layer_info.extend_from_slice(&id.to_be_bytes());
            layer_info.extend_from_slice(&chan_len.to_be_bytes());
        }
        layer_info.extend_from_slice(b"8BIM");
        layer_info.extend_from_slice(blend_key(l.blend_mode));
        layer_info.push((l.opacity.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        layer_info.push(0); // clipping: base
        layer_info.push(if l.visible { 0x00 } else { 0x02 }); // flags: bit 1 = hidden
        layer_info.push(0); // filler
                            // Extra data: mask (0), blending ranges (0), pascal name padded to 4 bytes.
        let mut extra: Vec<u8> = Vec::new();
        extra.extend_from_slice(&0u32.to_be_bytes());
        extra.extend_from_slice(&0u32.to_be_bytes());
        let name_bytes = l.name.as_bytes();
        let name_len = name_bytes.len().min(255);
        extra.push(name_len as u8);
        extra.extend_from_slice(&name_bytes[..name_len]);
        while !extra.len().is_multiple_of(4) {
            extra.push(0);
        }
        layer_info.extend_from_slice(&(extra.len() as u32).to_be_bytes());
        layer_info.extend_from_slice(&extra);
    }
    // Channel image data (uncompressed = compression 0) for every layer in order.
    for l in layers {
        let _n = (l.surface.width * l.surface.height) as usize;
        // Channel data follows the same order as the channel ids above: A, R, G, B.
        for ch in [3usize, 0, 1, 2] {
            layer_info.extend_from_slice(&0u16.to_be_bytes()); // raw
            let plane: Vec<u8> = l
                .surface
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[ch])
                .collect();
            layer_info.extend_from_slice(&plane);
        }
    }
    // Layer info block length must be even.
    if layer_info.len() % 2 == 1 {
        layer_info.push(0);
    }
    let mut layer_and_mask: Vec<u8> = Vec::new();
    layer_and_mask.extend_from_slice(&(layer_info.len() as u32).to_be_bytes());
    layer_and_mask.extend_from_slice(&layer_info);
    layer_and_mask.extend_from_slice(&0u32.to_be_bytes()); // global layer mask info
    out.extend_from_slice(&(layer_and_mask.len() as u32).to_be_bytes());
    out.extend_from_slice(&layer_and_mask);

    // ---- Image data (merged composite), raw planar ----
    out.extend_from_slice(&0u16.to_be_bytes());
    let n = (width * height) as usize;
    for ch in 0..4usize {
        match ch {
            0 => out.extend(composite.data.as_chunks::<4>().0.iter().map(|p| p[0])),
            1 => out.extend(composite.data.as_chunks::<4>().0.iter().map(|p| p[1])),
            2 => out.extend(composite.data.as_chunks::<4>().0.iter().map(|p| p[2])),
            _ => out.extend(composite.data.as_chunks::<4>().0.iter().map(|p| p[3])),
        }
    }
    let _ = n;
    Ok(out)
}

/// Build a PSD layer from a surface positioned at the document origin.
pub fn layer_from_surface(
    name: &str,
    surface: &Surface,
    opacity: f32,
    mode: BlendMode,
    visible: bool,
) -> PsdLayerData {
    PsdLayerData {
        name: name.to_string(),
        surface: surface.clone(),
        left: 0,
        top: 0,
        opacity,
        visible,
        blend_mode: mode,
    }
}

/// Flatten layers (bottom-to-top) into one surface using their offsets, opacity, mode.
pub fn flatten_layers(width: u32, height: u32, layers: &[PsdLayerData]) -> Surface {
    let mut out = Surface::new(width, height);
    for l in layers {
        if !l.visible {
            continue;
        }
        out.composite_over(&l.surface, l.left, l.top, l.blend_mode, l.opacity);
    }
    out
}

/// Convenience: a solid colour layer record.
pub fn solid_layer(name: &str, width: u32, height: u32, color: Rgba8) -> PsdLayerData {
    PsdLayerData {
        name: name.to_string(),
        surface: Surface::filled(width, height, color),
        left: 0,
        top: 0,
        opacity: 1.0,
        visible: true,
        blend_mode: BlendMode::Normal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn psd_roundtrip_layers() {
        let mut top = Surface::filled(8, 6, Rgba8::new(255, 0, 0, 255));
        top.set(0, 0, Rgba8::new(0, 0, 255, 128));
        let bottom = Surface::filled(8, 6, Rgba8::new(0, 255, 0, 255));
        let layers = vec![
            layer_from_surface("Bottom", &bottom, 1.0, BlendMode::Normal, true),
            layer_from_surface("Top", &top, 0.5, BlendMode::Multiply, true),
        ];
        let comp = flatten_layers(8, 6, &layers);
        let bytes = write_psd(8, 6, &layers, &comp).unwrap();
        let doc = read_psd(&bytes).unwrap();
        assert_eq!((doc.width, doc.height), (8, 6));
        assert_eq!(doc.layers.len(), 2);
        assert_eq!(doc.layers[0].name, "Bottom");
        assert_eq!(doc.layers[1].name, "Top");
        assert!((doc.layers[1].opacity - 0.5).abs() < 0.01);
        assert_eq!(doc.layers[1].blend_mode, BlendMode::Multiply);
        assert_eq!(doc.layers[1].surface.get(0, 0), Rgba8::new(0, 0, 255, 128));
        assert_eq!(doc.layers[0].surface.get(4, 4), Rgba8::new(0, 255, 0, 255));
        let c = doc.composite.unwrap();
        assert_eq!(c.get(4, 4).r, 0);
    }

    #[test]
    fn hidden_layer_flag_survives() {
        let s = Surface::filled(2, 2, Rgba8::WHITE);
        let layers = vec![layer_from_surface(
            "Hidden",
            &s,
            1.0,
            BlendMode::Normal,
            false,
        )];
        let bytes = write_psd(2, 2, &layers, &s).unwrap();
        let doc = read_psd(&bytes).unwrap();
        assert!(!doc.layers[0].visible);
    }
}
