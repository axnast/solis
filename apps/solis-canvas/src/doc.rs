//! Solis Canvas document model: layers, groups, masks, adjustments, text, shapes and
//! the compositing pipeline that turns them into a surface.
//!
//! Pixel data lives behind `Arc` so undo snapshots and layer copies are cheap:
//! editing a layer replaces the `Arc` (copy-on-write), and every other snapshot
//! keeps sharing the untouched buffer.

use base64::Engine;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use solis_color::{BlendMode, Rgba8};
use solis_geom::{Path, Point};
use solis_image::adjust::Adjustments;
use solis_image::brush::Brush;
use solis_image::codec;
use solis_image::selection::Selection;
use solis_image::Surface;
use solis_text::{FontDatabase, GlyphCache, TextStyle};
use std::sync::Arc;

/// Reference-counted RGBA surface with compressed on-disk representation.
#[derive(Clone)]
pub struct PixBuf(pub Arc<Surface>);

impl std::fmt::Debug for PixBuf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PixBuf({}x{})", self.0.width, self.0.height)
    }
}

impl PixBuf {
    pub fn new(s: Surface) -> Self {
        Self(Arc::new(s))
    }
    pub fn surface(&self) -> &Surface {
        &self.0
    }
    /// Detach for in-place editing.
    pub fn make_mut(&mut self) -> &mut Surface {
        Arc::make_mut(&mut self.0)
    }
    pub fn bytes(&self) -> usize {
        match Arc::try_unwrap(self.0.clone()) {
            Ok(s) => s.bytes(),
            Err(arc) => arc.bytes(),
        }
    }
}

impl From<Surface> for PixBuf {
    fn from(s: Surface) -> Self {
        Self::new(s)
    }
}

/// 8-bit coverage mask with compressed storage.
#[derive(Clone)]
pub struct MaskBuf(pub Arc<Vec<u8>>, pub u32, pub u32);

impl std::fmt::Debug for MaskBuf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MaskBuf({}x{})", self.1, self.2)
    }
}

impl MaskBuf {
    pub fn make_mut(&mut self) -> &mut Vec<u8> {
        Arc::make_mut(&mut self.0)
    }
    pub fn from_selection(sel: &Selection) -> Self {
        Self(Arc::new(sel.mask.clone()), sel.width, sel.height)
    }
}

fn encode_block(w: u32, h: u32, data: &[u8]) -> String {
    // zlib + base64 keeps project files small; this is the on-disk pixel encoding.
    let raw = codec::encode_simg(&Surface::from_rgba(w, h, data.to_vec()));
    base64::engine::general_purpose::STANDARD.encode(raw)
}

fn decode_block(s: &str) -> Option<(u32, u32, Vec<u8>)> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(s).ok()?;
    let surf = codec::decode_simg(&bytes).ok()?;
    Some((surf.width, surf.height, surf.data))
}

impl Serialize for PixBuf {
    fn serialize<S: Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        let s = &*self.0;
        ser.serialize_str(&encode_block(s.width, s.height, &s.data))
    }
}

impl<'de> Deserialize<'de> for PixBuf {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let s = String::deserialize(de)?;
        let (w, h, data) =
            decode_block(&s).ok_or_else(|| serde::de::Error::custom("invalid pixel block"))?;
        Ok(PixBuf::new(Surface::from_rgba(w, h, data)))
    }
}

impl Serialize for MaskBuf {
    fn serialize<S: Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        let mut packed = Vec::new();
        packed.extend_from_slice(&self.1.to_le_bytes());
        packed.extend_from_slice(&self.2.to_le_bytes());
        packed.extend_from_slice(&self.0);
        ser.serialize_str(&base64::engine::general_purpose::STANDARD.encode(packed))
    }
}

impl<'de> Deserialize<'de> for MaskBuf {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let s = String::deserialize(de)?;
        let raw = base64::engine::general_purpose::STANDARD
            .decode(&s)
            .map_err(serde::de::Error::custom)?;
        if raw.len() < 8 {
            return Err(serde::de::Error::custom("mask too short"));
        }
        let w = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
        let h = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
        Ok(MaskBuf(Arc::new(raw[8..].to_vec()), w, h))
    }
}

/// Free-form text layer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextLayer {
    pub text: String,
    pub style: TextStyle,
    pub max_width: f32,
    /// Top-left position of the rendered text block in document pixels.
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub rotation_deg: f32,
}

/// Vector shape layer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShapeLayer {
    pub path: Path,
    pub fill: Option<Rgba8>,
    pub stroke: Option<Rgba8>,
    pub stroke_width: f32,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub rotation_deg: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LayerKind {
    Raster(PixBuf),
    Solid(Rgba8),
    Adjustment(Box<Adjustments>),
    Text(Box<TextLayer>),
    Shape(Box<ShapeLayer>),
}

impl LayerKind {
    pub fn label(&self) -> &'static str {
        match self {
            LayerKind::Raster(_) => "Pixel",
            LayerKind::Solid(_) => "Fill",
            LayerKind::Adjustment(_) => "Adjustment",
            LayerKind::Text(_) => "Text",
            LayerKind::Shape(_) => "Shape",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Layer {
    pub id: u64,
    pub name: String,
    pub kind: LayerKind,
    pub opacity: f32,
    pub blend: BlendMode,
    pub visible: bool,
    pub locked: bool,
    /// Offset of the layer content within the document (raster/fill layers).
    pub offset: [i32; 2],
    /// Group membership (index into `Document::groups`).
    pub group: Option<u64>,
    /// Layer mask; multiplies the layer's alpha.
    pub mask: Option<MaskBuf>,
    /// Clip to the alpha of the layer below (Photoshop clipping mask).
    pub clip_to_below: bool,
}

impl Layer {
    pub fn raster(id: u64, name: &str, surface: Surface) -> Self {
        Self {
            id,
            name: name.to_string(),
            kind: LayerKind::Raster(PixBuf::new(surface)),
            opacity: 1.0,
            blend: BlendMode::Normal,
            visible: true,
            locked: false,
            offset: [0, 0],
            group: None,
            mask: None,
            clip_to_below: false,
        }
    }

    pub fn solid(id: u64, name: &str, color: Rgba8) -> Self {
        Self {
            id,
            name: name.to_string(),
            kind: LayerKind::Solid(color),
            opacity: 1.0,
            blend: BlendMode::Normal,
            visible: true,
            locked: false,
            offset: [0, 0],
            group: None,
            mask: None,
            clip_to_below: false,
        }
    }

    pub fn adjustment(id: u64, name: &str, adj: Adjustments) -> Self {
        Self {
            id,
            name: name.to_string(),
            kind: LayerKind::Adjustment(Box::new(adj)),
            opacity: 1.0,
            blend: BlendMode::Normal,
            visible: true,
            locked: false,
            offset: [0, 0],
            group: None,
            mask: None,
            clip_to_below: false,
        }
    }

    pub fn text(id: u64, name: &str, t: TextLayer) -> Self {
        Self {
            id,
            name: name.to_string(),
            kind: LayerKind::Text(Box::new(t)),
            opacity: 1.0,
            blend: BlendMode::Normal,
            visible: true,
            locked: false,
            offset: [0, 0],
            group: None,
            mask: None,
            clip_to_below: false,
        }
    }

    pub fn shape(id: u64, name: &str, s: ShapeLayer) -> Self {
        Self {
            id,
            name: name.to_string(),
            kind: LayerKind::Shape(Box::new(s)),
            opacity: 1.0,
            blend: BlendMode::Normal,
            visible: true,
            locked: false,
            offset: [0, 0],
            group: None,
            mask: None,
            clip_to_below: false,
        }
    }

    /// Estimated retained memory of this layer (for undo accounting).
    pub fn bytes(&self) -> usize {
        let own = match &self.kind {
            LayerKind::Raster(p) => {
                if Arc::strong_count(&p.0).lt(&2) {
                    p.bytes()
                } else {
                    0
                }
            }
            LayerKind::Text(t) => t.text.len() + t.style.family.len() + 128,
            LayerKind::Shape(s) => s.path.subpaths.len() * 96,
            _ => 256,
        };
        own + self.mask.as_ref().map(|m| m.0.len()).unwrap_or(0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: u64,
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    pub expanded: bool,
}

/// A full image document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document {
    pub schema_version: u32,
    pub width: u32,
    pub height: u32,
    pub dpi: f32,
    pub name: String,
    /// Layers bottom-to-top.
    pub layers: Vec<Layer>,
    pub groups: Vec<Group>,
    pub active_layer: usize,
    pub next_id: u64,
    /// Document-wide selection (serialized like a mask).
    pub selection: Option<MaskBuf>,
    #[serde(default)]
    pub note: String,
}

impl Default for Document {
    fn default() -> Self {
        Self::new(1280, 800)
    }
}

impl Document {
    pub fn new(width: u32, height: u32) -> Self {
        let mut d = Self {
            schema_version: 1,
            width: width.max(1),
            height: height.max(1),
            dpi: 72.0,
            name: "Untitled".into(),
            layers: Vec::new(),
            groups: Vec::new(),
            active_layer: 0,
            next_id: 1,
            selection: None,
            note: String::new(),
        };
        let id = d.alloc_id();
        let mut bg = Surface::filled(d.width, d.height, Rgba8::WHITE);
        // A subtle default gradient so a fresh document is not a flat void.
        for y in 0..d.height {
            let t = y as f32 / d.height.max(1) as f32;
            for x in 0..d.width {
                let c = bg.get(x, y);
                let v = (c.r as f32 * (1.0 - t * 0.06)) as u8;
                bg.set(x, y, Rgba8::new(v, v, c.b, 255));
            }
        }
        d.layers.push(Layer::raster(id, "Background", bg));
        d
    }

    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn active(&self) -> Option<&Layer> {
        self.layers.get(self.active_layer)
    }

    pub fn active_mut(&mut self) -> Option<&mut Layer> {
        self.layers.get_mut(self.active_layer)
    }

    pub fn layer_index(&self, id: u64) -> Option<usize> {
        self.layers.iter().position(|l| l.id == id)
    }

    pub fn add_layer(&mut self, mut layer: Layer, above_active: bool) -> usize {
        let idx = if above_active {
            (self.active_layer + 1).min(self.layers.len())
        } else {
            self.layers.len()
        };
        layer.id = layer.id.max(1);
        self.layers.insert(idx, layer);
        self.active_layer = idx;
        idx
    }

    pub fn remove_active(&mut self) -> Option<Layer> {
        if self.layers.len() <= 1 {
            return None;
        }
        let idx = self.active_layer.min(self.layers.len() - 1);
        let l = self.layers.remove(idx);
        self.active_layer = idx
            .saturating_sub(1)
            .min(self.layers.len().saturating_sub(1));
        Some(l)
    }

    pub fn duplicate_active(&mut self) -> Option<usize> {
        let l = self.active()?.clone();
        let mut copy = l;
        copy.id = self.alloc_id();
        copy.name = format!("{} copy", copy.name);
        let idx = self.active_layer + 1;
        self.layers.insert(idx, copy);
        self.active_layer = idx;
        Some(idx)
    }

    pub fn move_layer(&mut self, from: usize, to: usize) {
        if from >= self.layers.len() || to >= self.layers.len() || from == to {
            return;
        }
        let l = self.layers.remove(from);
        self.layers.insert(to, l);
        self.active_layer = to;
    }

    pub fn group_of(&self, id: u64) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn group_of_mut(&mut self, id: u64) -> Option<&mut Group> {
        self.groups.iter_mut().find(|g| g.id == id)
    }

    /// Create a group from the active layer (and any selected contiguous layers).
    pub fn group_active(&mut self) -> Option<u64> {
        let idx = self.active_layer;
        self.layers.get(idx)?;
        let gid = self.alloc_id();
        let name = format!("Group {}", self.groups.len() + 1);
        self.groups.push(Group {
            id: gid,
            name,
            visible: true,
            opacity: 1.0,
            blend: BlendMode::Normal,
            expanded: true,
        });
        self.layers[idx].group = Some(gid);
        // Absorb neighbours that already share the same group.
        if let Some(g) = self.layers[idx].group {
            let mut i = idx;
            while i > 0 && self.layers[i - 1].group == Some(g) {
                i -= 1;
            }
        }
        Some(gid)
    }

    pub fn selection_mask(&self) -> Option<&[u8]> {
        self.selection.as_ref().map(|m| m.0.as_slice())
    }

    pub fn set_selection(&mut self, sel: Option<Selection>) {
        self.selection = sel.map(|s| MaskBuf::from_selection(&s));
    }

    pub fn select_all(&mut self) {
        self.selection = Some(MaskBuf(
            Arc::new(vec![255; (self.width * self.height) as usize]),
            self.width,
            self.height,
        ));
    }

    pub fn deselect(&mut self) {
        self.selection = None;
    }

    /// Scale factor that keeps the working surface within a memory budget.
    pub fn render_scale(&self, max_pixels: u64) -> f32 {
        let total = self.width as u64 * self.height as u64;
        if total <= max_pixels {
            1.0
        } else {
            (max_pixels as f64 / total as f64).sqrt() as f32
        }
    }

    /// Composite all visible layers into a new surface.
    ///
    /// `fonts`/`cache` are used for text layers; pass `None` to skip text rendering.
    /// `scale` < 1 renders a downscaled proof (used for zoomed-out previews).
    pub fn composite(
        &self,
        fonts: Option<&FontDatabase>,
        cache: &mut GlyphCache,
        scale: f32,
    ) -> Surface {
        let w = ((self.width as f32 * scale).round() as u32).max(1);
        let h = ((self.height as f32 * scale).round() as u32).max(1);
        let mut out = Surface::new(w, h);
        // Group surfaces are built lazily per contiguous run of members.
        let mut i = 0usize;
        while i < self.layers.len() {
            let layer = &self.layers[i];
            if let Some(gid) = layer.group {
                // Collect the contiguous run belonging to this group.
                let start = i;
                let mut end = i;
                while end + 1 < self.layers.len() && self.layers[end + 1].group == Some(gid) {
                    end += 1;
                }
                let Some(group) = self.group_of(gid) else {
                    i = end + 1;
                    continue;
                };
                if !group.visible {
                    i = end + 1;
                    continue;
                }
                let mut gsurf = Surface::new(w, h);
                for l in &self.layers[start..=end] {
                    render_layer(l, &mut gsurf, fonts, cache, scale);
                }
                out.composite_over(&gsurf, 0, 0, group.blend, group.opacity);
                i = end + 1;
                continue;
            }
            render_layer(layer, &mut out, fonts, cache, scale);
            i += 1;
        }
        out
    }
}

/// Composite a single layer onto `dst`.
///
/// `dst` holds everything composited below the current layer when this is called, so
/// clipping masks and adjustment layers can read it directly.
pub fn render_layer(
    layer: &Layer,
    dst: &mut Surface,
    fonts: Option<&FontDatabase>,
    cache: &mut GlyphCache,
    scale: f32,
) {
    if !layer.visible || layer.opacity <= 0.0 {
        return;
    }
    match &layer.kind {
        LayerKind::Raster(p) => {
            let src = p.surface();
            let scaled = if (scale - 1.0).abs() > 1e-3 {
                solis_image::ops::resize(
                    src,
                    ((src.width as f32 * scale).round() as u32).max(1),
                    ((src.height as f32 * scale).round() as u32).max(1),
                    solis_image::ops::Resample::Bilinear,
                )
            } else {
                src.clone()
            };
            composite_with_mask(dst, &scaled, layer, scale, false);
        }
        LayerKind::Solid(c) => {
            let src = Surface::filled(dst.width, dst.height, *c);
            composite_with_mask(dst, &src, layer, scale, false);
        }
        LayerKind::Adjustment(adj) => {
            let mut src = adj.apply(dst, None);
            if src.width != dst.width || src.height != dst.height {
                src = solis_image::ops::resize(
                    &src,
                    dst.width,
                    dst.height,
                    solis_image::ops::Resample::Bilinear,
                );
            }
            // Adjustment layers replace pixels; honour layer opacity and mask through blending.
            let mask = layer.mask.as_ref();
            for y in 0..dst.height {
                for x in 0..dst.width {
                    let i = dst.index(x, y);
                    let m = mask
                        .map(|m| m.0[y as usize * m.1 as usize + x as usize] as f32 / 255.0)
                        .unwrap_or(1.0);
                    if m <= 0.0 {
                        continue;
                    }
                    let a = layer.opacity * m;
                    let s = &src.data[i..i + 4];
                    for k in 0..4 {
                        let bv = dst.data[i + k] as f32;
                        let sv = s[k] as f32;
                        dst.data[i + k] = (bv + (sv - bv) * a).clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
        LayerKind::Text(t) => {
            if let Some(fonts) = fonts {
                if let Some(src) =
                    solis_text::render::render_text(fonts, cache, &t.text, &t.style, t.max_width)
                {
                    let scaled = if (scale - 1.0).abs() > 1e-3 {
                        solis_image::ops::resize(
                            &src,
                            ((src.width as f32 * scale).round() as u32).max(1),
                            ((src.height as f32 * scale).round() as u32).max(1),
                            solis_image::ops::Resample::Bilinear,
                        )
                    } else {
                        src
                    };
                    let mut tmp = layer.clone();
                    tmp.offset = [t.x.round() as i32, t.y.round() as i32];
                    composite_with_mask(dst, &scaled, &tmp, scale, false);
                }
            }
        }
        LayerKind::Shape(s) => {
            let pw = ((dst.width as f32) + 4.0).ceil() as u32;
            let ph = ((dst.height as f32) + 4.0).ceil() as u32;
            let mut src = Surface::new(pw, ph);
            let tf = solis_geom::Affine::translate(s.x, s.y);
            let path = s.path.transformed(tf);
            if let Some(fill) = s.fill {
                solis_image::paint::fill_path(&mut src, &path, fill, 1.0);
            }
            if let Some(stroke) = s.stroke {
                let style = solis_geom::stroke::StrokeStyle {
                    width: s.stroke_width.max(0.1),
                    join: solis_geom::stroke::LineJoin::Round,
                    cap: solis_geom::stroke::LineCap::Round,
                    miter_limit: 4.0,
                };
                solis_image::paint::stroke_path(&mut src, &path, stroke, style, 1.0);
            }
            let scaled = if (scale - 1.0).abs() > 1e-3 {
                solis_image::ops::resize(
                    &src,
                    ((src.width as f32 * scale).round() as u32).max(1),
                    ((src.height as f32 * scale).round() as u32).max(1),
                    solis_image::ops::Resample::Bilinear,
                )
            } else {
                src
            };
            composite_with_mask(dst, &scaled, layer, scale, false);
        }
    }
}

fn composite_with_mask(
    dst: &mut Surface,
    src: &Surface,
    layer: &Layer,
    scale: f32,
    _is_group: bool,
) {
    let ox = (layer.offset[0] as f32 * scale).round() as i32;
    let oy = (layer.offset[1] as f32 * scale).round() as i32;
    let mask = layer.mask.as_ref();
    for sy in 0..src.height as i32 {
        let dy = oy + sy;
        if dy < 0 || dy >= dst.height as i32 {
            continue;
        }
        for sx in 0..src.width as i32 {
            let dx = ox + sx;
            if dx < 0 || dx >= dst.width as i32 {
                continue;
            }
            let s = src.get(sx as u32, sy as u32);
            if s.a == 0 {
                continue;
            }
            let mut alpha = layer.opacity;
            if let Some(m) = mask {
                let mx = (sx as f32 / scale.max(1e-3)) as u32;
                let my = (sy as f32 / scale.max(1e-3)) as u32;
                if mx < m.1 && my < m.2 {
                    alpha *= m.0[my as usize * m.1 as usize + mx as usize] as f32 / 255.0;
                }
            }
            // Clipping mask: restrict source alpha to the composite already drawn below.
            if layer.clip_to_below {
                alpha *= dst.get(dx as u32, dy as u32).a as f32 / 255.0;
            }
            if alpha <= 0.002 {
                continue;
            }
            let b = dst.get(dx as u32, dy as u32);
            let out = solis_color::composite(layer.blend, b.to_f32(), s.to_f32(), alpha);
            dst.set(
                dx as u32,
                dy as u32,
                Rgba8::from_f32(out[0], out[1], out[2], out[3]),
            );
        }
    }
}

/// Convert the document to a PSD layer stack.
pub fn to_psd_layers(
    doc: &Document,
    fonts: Option<&FontDatabase>,
    cache: &mut GlyphCache,
) -> Vec<solis_image::psd::PsdLayerData> {
    let mut out = Vec::new();
    for l in &doc.layers {
        if !l.visible {
            continue;
        }
        let mut tmp = Surface::new(doc.width, doc.height);
        render_layer(l, &mut tmp, fonts, cache, 1.0);
        out.push(solis_image::psd::PsdLayerData {
            name: l.name.clone(),
            surface: tmp,
            left: 0,
            top: 0,
            opacity: l.opacity,
            visible: true,
            blend_mode: l.blend,
        });
    }
    out
}

/// Default brush library for a new document.
pub fn default_brushes() -> Vec<Brush> {
    solis_image::brush::builtin_presets()
}

/// Turn a shape path into a selection.
pub fn path_selection(doc: &Document, path: &Path) -> Selection {
    Selection::polygon(doc.width, doc.height, path)
}

/// Rectangle selection clamped to the document.
pub fn rect_selection(doc: &Document, r: solis_geom::Rect) -> Selection {
    Selection::rect(doc.width, doc.height, r)
}

/// Sample the composite colour at a point (eyedropper).
pub fn sample_pixel(surface: &Surface, p: Point) -> Rgba8 {
    surface.pick(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_stacks_layers() {
        let mut d = Document::new(8, 8);
        d.layers.clear();
        d.layers
            .push(Layer::solid(1, "Bottom", Rgba8::new(255, 0, 0, 255)));
        let mut top = Layer::solid(2, "Top", Rgba8::new(0, 0, 255, 255));
        top.opacity = 0.5;
        d.layers.push(top);
        let mut cache = GlyphCache::new(64);
        let out = d.composite(None, &mut cache, 1.0);
        let c = out.get(4, 4);
        assert!(c.r > 120 && c.r < 135, "r={}", c.r);
        assert!(c.b > 120 && c.b < 135, "b={}", c.b);
    }

    #[test]
    fn adjustment_layer_applies_to_lower_layers() {
        let mut d = Document::new(4, 4);
        d.layers.clear();
        d.layers
            .push(Layer::solid(1, "Grey", Rgba8::new(128, 128, 128, 255)));
        let mut adj = Adjustments::default();
        adj.exposure = 1.0; // one stop brighter
        d.layers.push(Layer::adjustment(2, "Brighten", adj));
        let mut cache = GlyphCache::new(64);
        let out = d.composite(None, &mut cache, 1.0);
        assert!(out.get(1, 1).r > 128);
    }

    #[test]
    fn hidden_layer_is_skipped() {
        let mut d = Document::new(4, 4);
        d.layers.clear();
        d.layers
            .push(Layer::solid(1, "A", Rgba8::new(255, 255, 255, 255)));
        let mut hidden = Layer::solid(2, "B", Rgba8::new(0, 0, 0, 255));
        hidden.visible = false;
        d.layers.push(hidden);
        let mut cache = GlyphCache::new(64);
        let out = d.composite(None, &mut cache, 1.0);
        assert_eq!(out.get(2, 2).r, 255);
    }

    #[test]
    fn group_opacity_applies_once() {
        let mut d = Document::new(4, 4);
        d.layers.clear();
        d.layers.push(Layer::solid(1, "Base", Rgba8::WHITE));
        let mut a = Layer::solid(2, "A", Rgba8::new(255, 0, 0, 255));
        let mut b = Layer::solid(3, "B", Rgba8::new(0, 255, 0, 255));
        a.group = Some(9);
        b.group = Some(9);
        d.layers.push(a);
        d.layers.push(b);
        d.groups.push(Group {
            id: 9,
            name: "G".into(),
            visible: true,
            opacity: 0.5,
            blend: BlendMode::Normal,
            expanded: true,
        });
        let mut cache = GlyphCache::new(64);
        let out = d.composite(None, &mut cache, 1.0);
        let c = out.get(1, 1);
        // The group is composited once at 50% over white, so the green member wins
        // inside the group (g stays 255) while the white base shows through at half
        // strength in red and blue. Applying group opacity per member would instead
        // leave g around 191 and r around 127 after two half-strength blends.
        assert_eq!(c.g, 255, "g={}", c.g);
        assert!(c.r > 120 && c.r < 135, "r={}", c.r);
        assert!(c.b > 120 && c.b < 135, "b={}", c.b);
    }

    #[test]
    fn pixel_buffer_serde_roundtrip() {
        let s = Surface::filled(3, 2, Rgba8::new(10, 20, 30, 255));
        let p = PixBuf::new(s);
        let json = serde_json::to_string(&p).unwrap();
        let back: PixBuf = serde_json::from_str(&json).unwrap();
        assert_eq!(back.surface().get(1, 1), Rgba8::new(10, 20, 30, 255));
    }

    #[test]
    fn document_serde_roundtrip() {
        let d = Document::new(6, 5);
        let json = serde_json::to_string(&d).unwrap();
        let back: Document = serde_json::from_str(&json).unwrap();
        assert_eq!((back.width, back.height), (6, 5));
        assert_eq!(back.layers.len(), d.layers.len());
    }

    #[test]
    fn scale_down_reduces_output() {
        let d = Document::new(64, 32);
        let mut cache = GlyphCache::new(64);
        let out = d.composite(None, &mut cache, 0.5);
        assert_eq!((out.width, out.height), (32, 16));
    }
}
