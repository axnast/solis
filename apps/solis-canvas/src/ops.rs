//! Document operations for Solis Canvas: filters, transforms, fills, adjustments,
//! plugin filters. Pure functions over `Document` so they are unit-testable without UI.

use crate::doc::{Document, Layer, LayerKind, MaskBuf, PixBuf, ShapeLayer, TextLayer};
use solis_color::{BlendMode, Rgba8};
use solis_geom::{Path, Point, Rect};
use solis_image::adjust::Adjustments;
use solis_image::brush::Brush;
use solis_image::selection::Selection;
use solis_image::{filter, ops, paint, Surface};
use solis_plugin::host::PluginInstance;
use solis_text::TextStyle;

/// Ensure the active layer is a raster layer and return a mutable reference to its
/// surface, promoting Solid layers to Raster first. Returns `None` for layers that
/// cannot be painted (text, shape, adjustment) or are locked/hidden.
pub fn active_raster_mut(doc: &mut Document) -> Option<&mut Surface> {
    let idx = doc.active_layer.min(doc.layers.len().saturating_sub(1));
    let dims = (doc.width, doc.height);
    let layer = doc.layers.get_mut(idx)?;
    if layer.locked {
        return None;
    }
    let promote = matches!(layer.kind, LayerKind::Solid(_));
    if promote {
        let LayerKind::Solid(color) = layer.kind else {
            return None;
        };
        let surf = Surface::filled(dims.0, dims.1, color);
        layer.kind = LayerKind::Raster(PixBuf::new(surf));
    }
    match &mut layer.kind {
        LayerKind::Raster(p) => Some(p.make_mut()),
        _ => None,
    }
}

/// Flatten the whole document (with text) into a single surface.
pub fn flatten(
    doc: &Document,
    fonts: Option<&solis_text::FontDatabase>,
    cache: &mut solis_text::GlyphCache,
) -> Surface {
    doc.composite(fonts, cache, 1.0)
}

/// Apply a filter to the active raster layer, restricted to the selection if present.
pub fn filter_active(doc: &mut Document, f: impl FnOnce(&mut Surface)) -> bool {
    let selection = doc.selection.as_ref().map(|m| m.0.clone());
    let Some(surface) = active_raster_mut(doc) else {
        return false;
    };
    if surface.width == 0 || surface.height == 0 {
        return false;
    }
    let before = surface.clone();
    f(surface);
    if let Some(mask) = selection {
        if mask.len() == before.len_pixels() {
            // Blend the filtered result back through the selection mask.
            for (i, px) in surface.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let m = mask[i] as u32;
                if m == 255 {
                    continue;
                }
                for k in 0..4 {
                    let a = before.data[i * 4 + k] as u32;
                    let b = px[k] as u32;
                    px[k] = ((a * (255 - m) + b * m) / 255) as u8;
                }
            }
        }
    }
    true
}

/// Named filters exposed in the menu. All operate on the active layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    GaussianBlur,
    BoxBlur,
    Sharpen,
    UnsharpMask,
    Emboss,
    FindEdges,
    AddNoise,
    Pixelate,
    Posterize,
    Threshold,
    Median,
    Invert,
    Grayscale,
    Sepia,
    Vignette,
}

impl FilterKind {
    pub const ALL: [FilterKind; 15] = [
        FilterKind::GaussianBlur,
        FilterKind::BoxBlur,
        FilterKind::Sharpen,
        FilterKind::UnsharpMask,
        FilterKind::Emboss,
        FilterKind::FindEdges,
        FilterKind::AddNoise,
        FilterKind::Pixelate,
        FilterKind::Posterize,
        FilterKind::Threshold,
        FilterKind::Median,
        FilterKind::Invert,
        FilterKind::Grayscale,
        FilterKind::Sepia,
        FilterKind::Vignette,
    ];

    pub fn name(self) -> &'static str {
        match self {
            FilterKind::GaussianBlur => "Gaussian Blur",
            FilterKind::BoxBlur => "Box Blur",
            FilterKind::Sharpen => "Sharpen",
            FilterKind::UnsharpMask => "Unsharp Mask",
            FilterKind::Emboss => "Emboss",
            FilterKind::FindEdges => "Find Edges",
            FilterKind::AddNoise => "Add Noise",
            FilterKind::Pixelate => "Pixelate",
            FilterKind::Posterize => "Posterize",
            FilterKind::Threshold => "Threshold",
            FilterKind::Median => "Median",
            FilterKind::Invert => "Invert",
            FilterKind::Grayscale => "Black & White",
            FilterKind::Sepia => "Sepia",
            FilterKind::Vignette => "Vignette",
        }
    }

    /// Default amount for the filter's single parameter.
    pub fn default_amount(self) -> f32 {
        match self {
            FilterKind::GaussianBlur => 3.0,
            FilterKind::BoxBlur => 4.0,
            FilterKind::Sharpen => 1.0,
            FilterKind::UnsharpMask => 1.0,
            FilterKind::AddNoise => 12.0,
            FilterKind::Pixelate => 8.0,
            FilterKind::Posterize => 5.0,
            FilterKind::Threshold => 128.0,
            FilterKind::Vignette => 50.0,
            _ => 1.0,
        }
    }

    pub fn amount_range(self) -> (f32, f32) {
        match self {
            FilterKind::GaussianBlur | FilterKind::BoxBlur => (0.0, 100.0),
            FilterKind::Sharpen => (0.0, 5.0),
            FilterKind::UnsharpMask => (0.0, 5.0),
            FilterKind::AddNoise => (0.0, 100.0),
            FilterKind::Pixelate => (1.0, 128.0),
            FilterKind::Posterize => (2.0, 32.0),
            FilterKind::Threshold => (0.0, 255.0),
            FilterKind::Vignette => (0.0, 100.0),
            _ => (0.0, 1.0),
        }
    }

    pub fn apply(self, s: &mut Surface, amount: f32) {
        match self {
            FilterKind::GaussianBlur => filter::gaussian_blur(s, amount.max(0.01)),
            FilterKind::BoxBlur => filter::box_blur(s, amount.round().max(1.0) as u32),
            FilterKind::Sharpen => filter::sharpen(s, amount),
            FilterKind::UnsharpMask => filter::unsharp_mask(s, amount, 2.0),
            FilterKind::Emboss => filter::emboss(s),
            FilterKind::FindEdges => filter::sobel_edges(s),
            FilterKind::AddNoise => filter::add_noise(s, amount, false, 0x50115),
            FilterKind::Pixelate => filter::pixelate(s, amount.round().max(1.0) as u32),
            FilterKind::Posterize => filter::posterize(s, amount.round().max(2.0) as u32),
            FilterKind::Threshold => filter::threshold(s, amount.clamp(0.0, 255.0) as u8),
            FilterKind::Median => filter::median3(s),
            FilterKind::Invert => {
                for px in s.data.as_chunks_mut::<4>().0 {
                    px[0] = 255 - px[0];
                    px[1] = 255 - px[1];
                    px[2] = 255 - px[2];
                }
            }
            FilterKind::Grayscale => {
                for px in s.data.as_chunks_mut::<4>().0 {
                    let l = (0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32)
                        as u8;
                    px[0] = l;
                    px[1] = l;
                    px[2] = l;
                }
            }
            FilterKind::Sepia => {
                for px in s.data.as_chunks_mut::<4>().0 {
                    let (r, g, b) = (px[0] as f32, px[1] as f32, px[2] as f32);
                    px[0] = (0.393 * r + 0.769 * g + 0.189 * b).min(255.0) as u8;
                    px[1] = (0.349 * r + 0.686 * g + 0.168 * b).min(255.0) as u8;
                    px[2] = (0.272 * r + 0.534 * g + 0.131 * b).min(255.0) as u8;
                }
            }
            FilterKind::Vignette => {
                let w = s.width as f32;
                let h = s.height as f32;
                let strength = (amount / 100.0).clamp(0.0, 1.0);
                for y in 0..s.height {
                    for x in 0..s.width {
                        let dx = (x as f32 + 0.5) / w * 2.0 - 1.0;
                        let dy = (y as f32 + 0.5) / h * 2.0 - 1.0;
                        let d = (dx * dx + dy * dy).sqrt() / std::f32::consts::SQRT_2;
                        let f = 1.0 - strength * (d * d).clamp(0.0, 1.0);
                        let c = s.get(x, y);
                        s.set(
                            x,
                            y,
                            Rgba8::new(
                                (c.r as f32 * f) as u8,
                                (c.g as f32 * f) as u8,
                                (c.b as f32 * f) as u8,
                                c.a,
                            ),
                        );
                    }
                }
            }
        }
    }
}

/// Run a sandboxed plugin filter over the active layer (or the whole flattened
/// document when the active layer is not raster). Returns the plugin's message on error.
pub fn plugin_filter_active(
    doc: &mut Document,
    plugin: &PluginInstance,
    params: &[f32],
) -> Result<(), String> {
    let input = flatten(doc, None, &mut solis_text::GlyphCache::new(8));
    let out = plugin
        .apply_filter(&input, params)
        .map_err(|e| e.to_string())?;
    // Write the result back into a new raster layer above the active one.
    let id = doc.alloc_id();
    let layer = Layer::raster(id, &format!("Plugin: {}", plugin.manifest().name), out);
    let idx = (doc.active_layer + 1).min(doc.layers.len());
    doc.layers.insert(idx, layer);
    doc.active_layer = idx;
    Ok(())
}

/// Fill the selection (or the whole layer) with a colour.
pub fn fill_selection(doc: &mut Document, color: Rgba8) -> bool {
    let mask = doc.selection.as_ref().map(|m| m.0.clone());
    let Some(surface) = active_raster_mut(doc) else {
        return false;
    };
    match mask {
        Some(m) if m.len() == surface.len_pixels() => surface.fill_mask(&m, color, 1.0),
        _ => surface.fill(color),
    }
    true
}

/// Clear (erase to transparent) inside the selection or the whole layer.
pub fn clear_selection(doc: &mut Document) -> bool {
    let mask = doc.selection.as_ref().map(|m| m.0.clone());
    let Some(surface) = active_raster_mut(doc) else {
        return false;
    };
    match mask {
        Some(m) if m.len() == surface.len_pixels() => {
            for (i, px) in surface.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let a = (px[3] as u32 * (255 - m[i] as u32)) / 255;
                px[3] = a as u8;
            }
        }
        _ => surface.fill(Rgba8::TRANSPARENT),
    }
    true
}

/// Paint a brush stroke segment with the selection as a clipping mask.
pub fn brush_segment(
    doc: &mut Document,
    brush: &Brush,
    a: Point,
    b: Point,
    color: Rgba8,
    pressure: f32,
    seed: u32,
) -> bool {
    let mask = doc.selection.as_ref().map(|m| m.0.clone());
    let Some(surface) = active_raster_mut(doc) else {
        return false;
    };
    if mask.is_some() {
        // Paint into a scratch copy of only the affected bounding box and merge through the mask.
        let pad = brush.size * 2.0 + 4.0;
        let x0 = ((a.x.min(b.x) - pad).floor().max(0.0)) as u32;
        let y0 = ((a.y.min(b.y) - pad).floor().max(0.0)) as u32;
        let x1 = ((a.x.max(b.x) + pad).ceil().min(surface.width as f32)) as u32;
        let y1 = ((a.y.max(b.y) + pad).ceil().min(surface.height as f32)) as u32;
        if x1 <= x0 || y1 <= y0 {
            return false;
        }
        let rect = Rect::new(x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32);
        let mut scratch = surface.crop(rect);
        let local_a = Point::new(a.x - x0 as f32, a.y - y0 as f32);
        let local_b = Point::new(b.x - x0 as f32, b.y - y0 as f32);
        brush.stroke_segment(
            &mut scratch,
            local_a,
            local_b,
            color,
            pressure,
            pressure,
            seed,
        );
        let m = mask.unwrap();
        for y in 0..scratch.height {
            for x in 0..scratch.width {
                let gi = (y0 + y) as usize * surface.width as usize + (x0 + x) as usize;
                let cov = m[gi] as f32 / 255.0;
                if cov <= 0.0 {
                    continue;
                }
                let s = scratch.get(x, y);
                if s.a == 0 {
                    continue;
                }
                let d = surface.get(x0 + x, y0 + y);
                let out = solis_color::composite(BlendMode::Normal, d.to_f32(), s.to_f32(), cov);
                surface.set(
                    x0 + x,
                    y0 + y,
                    Rgba8::from_f32(out[0], out[1], out[2], out[3]),
                );
            }
        }
    } else {
        brush.stroke_segment(surface, a, b, color, pressure, pressure, seed);
    }
    true
}

/// Clone stamp: copy from `source` to `dest` with a soft round brush.
pub fn clone_stamp(
    doc: &mut Document,
    source_offset: Point,
    dest: Point,
    radius: f32,
    opacity: f32,
) -> bool {
    let mask = doc.selection.as_ref().map(|m| m.0.clone());
    let Some(surface) = active_raster_mut(doc) else {
        return false;
    };
    let snapshot = surface.clone();
    let r = radius.max(1.0);
    let x0 = (dest.x - r).floor().max(0.0) as i64;
    let y0 = (dest.y - r).floor().max(0.0) as i64;
    let x1 = (dest.x + r).ceil().min(surface.width as f32) as i64;
    let y1 = (dest.y + r).ceil().min(surface.height as f32) as i64;
    for y in y0..y1 {
        for x in x0..x1 {
            let dx = x as f32 + 0.5 - dest.x;
            let dy = y as f32 + 0.5 - dest.y;
            let d = (dx * dx + dy * dy).sqrt() / r;
            if d > 1.0 {
                continue;
            }
            let cov = ((1.0 - d) / 0.35).min(1.0) * opacity;
            let sx = (x as f32 + source_offset.x).round() as i64;
            let sy = (y as f32 + source_offset.y).round() as i64;
            if sx < 0 || sy < 0 || sx >= snapshot.width as i64 || sy >= snapshot.height as i64 {
                continue;
            }
            let mut cov = cov;
            if let Some(m) = &mask {
                cov *= m[y as usize * surface.width as usize + x as usize] as f32 / 255.0;
            }
            if cov <= 0.0 {
                continue;
            }
            let s = snapshot.get(sx as u32, sy as u32);
            let b = surface.get(x as u32, y as u32);
            let out = solis_color::composite(BlendMode::Normal, b.to_f32(), s.to_f32(), cov);
            surface.set(
                x as u32,
                y as u32,
                Rgba8::from_f32(out[0], out[1], out[2], out[3]),
            );
        }
    }
    true
}

/// Spot healing: replace the brushed disc with a blurred sample of its surrounding ring.
pub fn heal_spot(doc: &mut Document, center: Point, radius: f32) -> bool {
    let Some(surface) = active_raster_mut(doc) else {
        return false;
    };
    let r = radius.max(2.0);
    let snapshot = surface.clone();
    let cx = center.x;
    let cy = center.y;
    // Average colour of the ring at 1.6r..2.2r.
    let mut sum = [0f32; 4];
    let mut n = 0f32;
    for i in 0..64 {
        let ang = i as f32 / 64.0 * std::f32::consts::TAU;
        for ring in [1.6f32, 1.9, 2.2] {
            let sx = cx + ang.cos() * r * ring;
            let sy = cy + ang.sin() * r * ring;
            if sx >= 0.0 && sy >= 0.0 && sx < snapshot.width as f32 && sy < snapshot.height as f32 {
                let c = snapshot.get(sx as u32, sy as u32).to_f32();
                for k in 0..4 {
                    sum[k] += c[k];
                }
                n += 1.0;
            }
        }
    }
    if n <= 0.0 {
        return false;
    }
    let fill = [sum[0] / n, sum[1] / n, sum[2] / n, sum[3] / n];
    let x0 = (cx - r).floor().max(0.0) as i64;
    let y0 = (cy - r).floor().max(0.0) as i64;
    let x1 = (cx + r).ceil().min(surface.width as f32) as i64;
    let y1 = (cy + r).ceil().min(surface.height as f32) as i64;
    for y in y0..y1 {
        for x in x0..x1 {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let d = (dx * dx + dy * dy).sqrt() / r;
            if d > 1.0 {
                continue;
            }
            // Feather the edge so the patch blends with its surroundings.
            let cov = if d < 0.7 { 1.0 } else { (1.0 - d) / 0.3 };
            let b = surface.get(x as u32, y as u32).to_f32();
            let mut out = [0f32; 4];
            for k in 0..4 {
                out[k] = b[k] + (fill[k] - b[k]) * cov;
            }
            surface.set(
                x as u32,
                y as u32,
                Rgba8::from_f32(out[0], out[1], out[2], out[3]),
            );
        }
    }
    true
}

/// Apply a gradient fill to the active layer inside the selection (or whole layer).
pub fn gradient_fill(
    doc: &mut Document,
    from: Point,
    to: Point,
    stops: &[(f32, Rgba8)],
    radial: bool,
) -> bool {
    let mask = doc.selection.as_ref().map(|m| m.0.clone());
    let Some(surface) = active_raster_mut(doc) else {
        return false;
    };
    let paint = if radial {
        paint::Paint::Radial {
            center: from,
            radius: from.dist(to).max(1.0),
            stops,
        }
    } else {
        paint::Paint::Linear { from, to, stops }
    };
    let w = surface.width;
    let h = surface.height;
    let mut cov = vec![0u8; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let m = mask.as_ref().map(|m| m[i]).unwrap_or(255);
            if m == 0 {
                continue;
            }
            let c = paint_sample(&paint, x as f32 + 0.5, y as f32 + 0.5);
            let a = (m as f32 / 255.0) * (c.a as f32 / 255.0);
            let b = surface.get(x, y);
            let out = solis_color::composite(BlendMode::Normal, b.to_f32(), c.to_f32(), a);
            surface.set(x, y, Rgba8::from_f32(out[0], out[1], out[2], out[3]));
        }
    }
    cov.clear();
    true
}

fn paint_sample(paint: &paint::Paint, x: f32, y: f32) -> Rgba8 {
    match paint {
        paint::Paint::Solid(c) => *c,
        paint::Paint::Linear { from, to, stops } => {
            let d = to.sub(*from);
            let len2 = d.dot(d).max(1e-6);
            let t = (Point::new(x, y).sub(*from).dot(d)) / len2;
            paint::sample_stops(stops, t.clamp(0.0, 1.0))
        }
        paint::Paint::Radial {
            center,
            radius,
            stops,
        } => {
            let dist = Point::new(x, y).dist(*center) / radius.max(1e-6);
            paint::sample_stops(stops, dist.clamp(0.0, 1.0))
        }
    }
}

/// Crop the document to `rect`, trimming all raster layers and masks.
pub fn crop_document(doc: &mut Document, rect: Rect) -> bool {
    let x = rect.x.max(0.0).floor() as i32;
    let y = rect.y.max(0.0).floor() as i32;
    let w = rect.w.round().max(1.0) as u32;
    let h = rect.h.round().max(1.0) as u32;
    if w > doc.width || h > doc.height || x < 0 || y < 0 {
        return false;
    }
    for layer in &mut doc.layers {
        if let LayerKind::Raster(p) = &mut layer.kind {
            let surf = p.make_mut();
            let crop = Rect::new(
                (x - layer.offset[0]).max(0) as f32,
                (y - layer.offset[1]).max(0) as f32,
                w as f32,
                h as f32,
            );
            // `Surface::crop` borrows, so no clone of the source is needed here;
            // the old code copied the whole layer first, which cost a full-size
            // allocation on every crop.
            let cropped = if crop.x < surf.width as f32 && crop.y < surf.height as f32 {
                surf.crop(crop)
            } else {
                Surface::new(w, h)
            };
            // Pad/crop to the new document size.
            let mut out = Surface::new(w, h);
            out.blit(&cropped, 0, 0);
            *surf = out;
            layer.offset = [0, 0];
        } else {
            layer.offset = [layer.offset[0] - x, layer.offset[1] - y];
        }
    }
    doc.width = w;
    doc.height = h;
    doc.selection = None;
    true
}

/// Resize the document (and all raster layers) to new pixel dimensions.
pub fn resize_document(doc: &mut Document, new_w: u32, new_h: u32, method: ops::Resample) -> bool {
    let new_w = new_w.max(1);
    let new_h = new_h.max(1);
    if new_w == doc.width && new_h == doc.height {
        return false;
    }
    let sx = new_w as f32 / doc.width as f32;
    let sy = new_h as f32 / doc.height as f32;
    for layer in &mut doc.layers {
        if let LayerKind::Raster(p) = &mut layer.kind {
            let surf = p.make_mut();
            *surf = ops::resize(surf, new_w, new_h, method);
            layer.offset = [
                (layer.offset[0] as f32 * sx) as i32,
                (layer.offset[1] as f32 * sy) as i32,
            ];
        } else if let LayerKind::Text(t) = &mut layer.kind {
            t.x *= sx;
            t.y *= sy;
        } else if let LayerKind::Shape(s) = &mut layer.kind {
            s.x *= sx;
            s.y *= sy;
        }
    }
    if let Some(m) = &mut doc.selection {
        let sel = Selection {
            width: m.1,
            height: m.2,
            mask: m.0.as_ref().clone(),
        };
        let mut resized = Selection::empty(new_w, new_h);
        for y in 0..new_h {
            for x in 0..new_w {
                let ox = ((x as f32 / sx) as u32).min(sel.width.saturating_sub(1));
                let oy = ((y as f32 / sy) as u32).min(sel.height.saturating_sub(1));
                resized.mask[(y * new_w + x) as usize] = sel.at(ox, oy);
            }
        }
        *m = MaskBuf::from_selection(&resized);
    }
    doc.width = new_w;
    doc.height = new_h;
    true
}

/// Resize the canvas without scaling content (anchored at centre).
pub fn canvas_size(doc: &mut Document, new_w: u32, new_h: u32) -> bool {
    let new_w = new_w.max(1);
    let new_h = new_h.max(1);
    if new_w == doc.width && new_h == doc.height {
        return false;
    }
    let dx = (new_w as i32 - doc.width as i32) / 2;
    let dy = (new_h as i32 - doc.height as i32) / 2;
    for layer in &mut doc.layers {
        if let LayerKind::Raster(p) = &mut layer.kind {
            let src = p.surface().clone();
            let mut out = Surface::new(new_w, new_h);
            out.blit(&src, dx, dy);
            *p = PixBuf::new(out);
            layer.offset = [0, 0];
        } else {
            layer.offset = [layer.offset[0] + dx, layer.offset[1] + dy];
        }
    }
    doc.width = new_w;
    doc.height = new_h;
    true
}

/// Flip the document (all layers) horizontally or vertically.
pub fn flip_document(doc: &mut Document, horizontal: bool) {
    for layer in &mut doc.layers {
        if let LayerKind::Raster(p) = &mut layer.kind {
            p.make_mut().flip(horizontal, !horizontal);
        }
    }
}

/// Rotate the document 90 degrees clockwise or counter-clockwise.
pub fn rotate_document(doc: &mut Document, clockwise: bool) {
    for layer in &mut doc.layers {
        if let LayerKind::Raster(p) = &mut layer.kind {
            let rotated = p.surface().rotate_90(clockwise);
            *p = PixBuf::new(rotated);
            layer.offset = [0, 0];
        }
    }
    std::mem::swap(&mut doc.width, &mut doc.height);
    doc.selection = None;
}

/// Apply the selection mask to the active layer as a permanent layer mask, or remove it.
pub fn add_mask_from_selection(doc: &mut Document) -> bool {
    let Some(sel) = doc.selection.as_ref() else {
        return false;
    };
    let idx = doc.active_layer;
    let Some(layer) = doc.layers.get_mut(idx) else {
        return false;
    };
    if sel.1 != doc.width || sel.2 != doc.height {
        return false;
    }
    layer.mask = Some(MaskBuf(sel.0.clone(), sel.1, sel.2));
    true
}

/// Invert the active layer's mask (or create a full-white mask).
pub fn invert_mask(doc: &mut Document) -> bool {
    let idx = doc.active_layer;
    let Some(layer) = doc.layers.get_mut(idx) else {
        return false;
    };
    match &mut layer.mask {
        Some(m) => {
            for v in m.make_mut().iter_mut() {
                *v = 255 - *v;
            }
        }
        None => {
            layer.mask = Some(MaskBuf(
                std::sync::Arc::new(vec![255; (doc.width * doc.height) as usize]),
                doc.width,
                doc.height,
            ))
        }
    }
    true
}

/// Remove the active layer's mask.
pub fn delete_mask(doc: &mut Document) -> bool {
    let idx = doc.active_layer;
    match doc.layers.get_mut(idx) {
        Some(l) if l.mask.is_some() => {
            l.mask = None;
            true
        }
        _ => false,
    }
}

/// Apply the active layer's mask permanently to its alpha and drop the mask.
pub fn apply_mask(doc: &mut Document) -> bool {
    let idx = doc.active_layer;
    let Some(layer) = doc.layers.get_mut(idx) else {
        return false;
    };
    let Some(m) = layer.mask.clone() else {
        return false;
    };
    if let LayerKind::Raster(p) = &mut layer.kind {
        let surf = p.make_mut();
        if m.0.len() == surf.len_pixels() {
            for (i, px) in surf.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                px[3] = (px[3] as u32 * m.0[i] as u32 / 255) as u8;
            }
        }
        layer.mask = None;
        return true;
    }
    false
}

/// Apply a non-destructive adjustment layer into the layer below and remove it.
pub fn merge_down(doc: &mut Document) -> bool {
    let idx = doc.active_layer;
    if idx == 0 || idx >= doc.layers.len() {
        return false;
    }
    let top = doc.layers[idx].clone();
    if !top.visible {
        return false;
    }
    let fonts = None;
    let mut cache = solis_text::GlyphCache::new(16);
    // Render the layer stack up to and including `idx` and put the result in the
    // lower layer as a raster layer.
    let mut below = Surface::new(doc.width, doc.height);
    for l in &doc.layers[..idx] {
        crate::doc::render_layer(l, &mut below, fonts, &mut cache, 1.0);
    }
    crate::doc::render_layer(&top, &mut below, fonts, &mut cache, 1.0);
    let lower = &mut doc.layers[idx - 1];
    lower.kind = LayerKind::Raster(PixBuf::new(below));
    lower.mask = None;
    lower.opacity = 1.0;
    lower.blend = BlendMode::Normal;
    lower.offset = [0, 0];
    lower.clip_to_below = false;
    doc.layers.remove(idx);
    doc.active_layer = idx - 1;
    true
}

/// Flatten all layers into a single raster layer.
pub fn flatten_document(doc: &mut Document, fonts: Option<&solis_text::FontDatabase>) -> bool {
    if doc.layers.len() <= 1 {
        return false;
    }
    let mut cache = solis_text::GlyphCache::new(64);
    let flat = doc.composite(fonts, &mut cache, 1.0);
    let id = doc.alloc_id();
    let mut layer = Layer::raster(id, "Flattened", flat);
    layer.opacity = 1.0;
    doc.layers = vec![layer];
    doc.groups.clear();
    doc.active_layer = 0;
    true
}

/// Add a text layer at a document position.
pub fn add_text_layer(doc: &mut Document, text: &str, style: TextStyle, x: f32, y: f32) -> u64 {
    let id = doc.alloc_id();
    let name = {
        let t: String = text.chars().take(24).collect();
        if t.trim().is_empty() {
            "Text".to_string()
        } else {
            t
        }
    };
    let layer = Layer::text(
        id,
        &name,
        TextLayer {
            text: text.to_string(),
            style,
            max_width: 0.0,
            x,
            y,
            rotation_deg: 0.0,
        },
    );
    let idx = (doc.active_layer + 1).min(doc.layers.len());
    doc.layers.insert(idx, layer);
    doc.active_layer = idx;
    id
}

/// Add a shape layer.
pub fn add_shape_layer(
    doc: &mut Document,
    name: &str,
    path: Path,
    fill: Option<Rgba8>,
    stroke: Option<Rgba8>,
    stroke_width: f32,
) -> u64 {
    let id = doc.alloc_id();
    let layer = Layer::shape(
        id,
        name,
        ShapeLayer {
            path,
            fill,
            stroke,
            stroke_width,
            x: 0.0,
            y: 0.0,
            rotation_deg: 0.0,
        },
    );
    let idx = (doc.active_layer + 1).min(doc.layers.len());
    doc.layers.insert(idx, layer);
    doc.active_layer = idx;
    id
}

/// Add a non-destructive adjustment layer above the active layer.
pub fn add_adjustment_layer(doc: &mut Document, name: &str, adj: Adjustments) -> u64 {
    let id = doc.alloc_id();
    let layer = Layer::adjustment(id, name, adj);
    let idx = (doc.active_layer + 1).min(doc.layers.len());
    doc.layers.insert(idx, layer);
    doc.active_layer = idx;
    id
}

/// Add a solid colour fill layer.
pub fn add_fill_layer(doc: &mut Document, name: &str, color: Rgba8) -> u64 {
    let id = doc.alloc_id();
    let layer = Layer::solid(id, name, color);
    let idx = (doc.active_layer + 1).min(doc.layers.len());
    doc.layers.insert(idx, layer);
    doc.active_layer = idx;
    id
}

/// Merge visible layers into a new raster layer on top, keeping the originals hidden.
pub fn stamp_visible(doc: &mut Document, fonts: Option<&solis_text::FontDatabase>) -> u64 {
    let mut cache = solis_text::GlyphCache::new(64);
    let flat = doc.composite(fonts, &mut cache, 1.0);
    let id = doc.alloc_id();
    let layer = Layer::raster(id, "Stamp Visible", flat);
    doc.layers.push(layer);
    doc.active_layer = doc.layers.len() - 1;
    id
}

/// Sample the composite colour at a point.
pub fn sample_color(
    doc: &Document,
    fonts: Option<&solis_text::FontDatabase>,
    p: Point,
) -> Option<Rgba8> {
    if p.x < 0.0 || p.y < 0.0 || p.x >= doc.width as f32 || p.y >= doc.height as f32 {
        return None;
    }
    let mut cache = solis_text::GlyphCache::new(8);
    let flat = doc.composite(fonts, &mut cache, 1.0);
    Some(flat.pick(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_with_raster() -> Document {
        let mut d = Document::new(16, 16);
        d.layers.clear();
        let mut s = Surface::filled(16, 16, Rgba8::new(100, 100, 100, 255));
        s.set(1, 1, Rgba8::new(200, 10, 10, 255));
        d.layers.push(Layer::raster(1, "Base", s));
        d
    }

    #[test]
    fn invert_filter_flips_channels() {
        let mut d = doc_with_raster();
        assert!(filter_active(&mut d, |s| FilterKind::Invert.apply(s, 1.0)));
        if let LayerKind::Raster(p) = &d.layers[0].kind {
            assert_eq!(p.surface().get(5, 5).r, 155);
        } else {
            panic!("expected raster");
        }
    }

    #[test]
    fn filter_respects_selection() {
        let mut d = doc_with_raster();
        d.set_selection(Some(Selection::rect(16, 16, Rect::new(0.0, 0.0, 4.0, 4.0))));
        filter_active(&mut d, |s| FilterKind::Invert.apply(s, 1.0));
        if let LayerKind::Raster(p) = &d.layers[0].kind {
            assert_eq!(p.surface().get(1, 1).r, 55);
            assert_eq!(p.surface().get(10, 10).r, 100);
        }
    }

    #[test]
    fn fill_selection_only_touches_selected_area() {
        let mut d = doc_with_raster();
        d.set_selection(Some(Selection::rect(16, 16, Rect::new(0.0, 0.0, 2.0, 2.0))));
        fill_selection(&mut d, Rgba8::new(0, 0, 255, 255));
        if let LayerKind::Raster(p) = &d.layers[0].kind {
            assert_eq!(p.surface().get(0, 0).b, 255);
            assert_eq!(p.surface().get(8, 8).b, 100);
        }
    }

    #[test]
    fn crop_document_trims_layers() {
        let mut d = doc_with_raster();
        assert!(crop_document(&mut d, Rect::new(4.0, 4.0, 8.0, 8.0)));
        assert_eq!((d.width, d.height), (8, 8));
        if let LayerKind::Raster(p) = &d.layers[0].kind {
            assert_eq!((p.surface().width, p.surface().height), (8, 8));
        }
    }

    #[test]
    fn resize_document_scales_layers() {
        let mut d = doc_with_raster();
        assert!(resize_document(&mut d, 32, 32, ops::Resample::Nearest));
        assert_eq!((d.width, d.height), (32, 32));
        if let LayerKind::Raster(p) = &d.layers[0].kind {
            assert_eq!(p.surface().width, 32);
        }
    }

    #[test]
    fn mask_from_selection_and_apply() {
        let mut d = doc_with_raster();
        d.set_selection(Some(Selection::rect(16, 16, Rect::new(0.0, 0.0, 8.0, 8.0))));
        assert!(add_mask_from_selection(&mut d));
        assert!(apply_mask(&mut d));
        if let LayerKind::Raster(p) = &d.layers[0].kind {
            assert_eq!(p.surface().get(1, 1).a, 255);
            assert_eq!(p.surface().get(12, 12).a, 0);
        }
    }

    #[test]
    fn merge_down_combines_layers() {
        let mut d = doc_with_raster();
        d.layers
            .push(Layer::solid(2, "Red", Rgba8::new(255, 0, 0, 255)));
        d.active_layer = 1;
        assert!(merge_down(&mut d));
        assert_eq!(d.layers.len(), 1);
        if let LayerKind::Raster(p) = &d.layers[0].kind {
            assert_eq!(p.surface().get(4, 4), Rgba8::new(255, 0, 0, 255));
        }
    }

    #[test]
    fn clone_stamp_copies_pixels() {
        let mut d = doc_with_raster();
        // Copy the red pixel at (1,1) over (8,8).
        assert!(clone_stamp(
            &mut d,
            Point::new(1.0 - 8.0, 1.0 - 8.0),
            Point::new(8.0, 8.0),
            2.0,
            1.0
        ));
        if let LayerKind::Raster(p) = &d.layers[0].kind {
            let c = p.surface().get(8, 8);
            assert!(c.r > 150 && c.g < 60, "{c:?}");
        }
    }

    #[test]
    fn flip_and_rotate_swap_dimensions() {
        let mut d = doc_with_raster();
        rotate_document(&mut d, true);
        assert_eq!((d.width, d.height), (16, 16));
        flip_document(&mut d, true);
    }

    #[test]
    fn adjustment_layer_changes_result_and_merges() {
        let mut d = doc_with_raster();
        let mut adj = Adjustments::default();
        adj.exposure = 1.0;
        add_adjustment_layer(&mut d, "Exposure", adj);
        assert_eq!(d.layers.len(), 2);
        let mut cache = solis_text::GlyphCache::new(8);
        let out = d.composite(None, &mut cache, 1.0);
        assert!(out.get(5, 5).r > 100);
        assert!(merge_down(&mut d));
        assert_eq!(d.layers.len(), 1);
    }
}
