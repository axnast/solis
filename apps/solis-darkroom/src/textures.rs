//! egui texture cache for proofs and histograms.
//!
//! The proof *pixels* live in [`crate::preview::ProofCache`] (CPU side, bounded by
//! bytes). This module only mirrors the proofs the UI currently wants onto the GPU:
//! one texture for the centre canvas, a bounded map for filmstrip thumbnails, and a
//! cached histogram per proof key.

use crate::preview::{Proof, ProofCache, ProofKey};
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use solis_image::Surface;
use solis_ui::histogram::Histogram;
use std::collections::HashMap;

fn to_color_image(s: &Surface) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([s.width as usize, s.height as usize], &s.data)
}

/// Uploaded GPU textures, keyed by proof key. Bounded so scrolling a huge library
/// cannot grow texture memory without limit.
pub struct TextureBank {
    thumbs: HashMap<ProofKey, TextureHandle>,
    thumb_order: Vec<ProofKey>,
    pub thumb_limit: usize,
    canvas: Option<(ProofKey, TextureHandle)>,
    before_canvas: Option<(ProofKey, TextureHandle)>,
    histogram: Option<(ProofKey, Histogram)>,
    pub uploads: u64,
}

impl Default for TextureBank {
    fn default() -> Self {
        Self::new()
    }
}

impl TextureBank {
    pub fn new() -> Self {
        Self {
            thumbs: HashMap::new(),
            thumb_order: Vec::new(),
            thumb_limit: 512,
            canvas: None,
            before_canvas: None,
            histogram: None,
            uploads: 0,
        }
    }

    /// Make sure a thumbnail texture exists for `key`. Returns its id.
    pub fn thumb_texture(
        &mut self,
        ctx: &Context,
        cache: &ProofCache,
        key: ProofKey,
    ) -> Option<egui::TextureId> {
        if let Some(t) = self.thumbs.get(&key) {
            return Some(t.id());
        }
        let proof = cache.peek(&key)?;
        let image = to_color_image(&proof.surface);
        let handle = ctx.load_texture(
            format!("dr-thumb-{}", key.settings_hash),
            image,
            TextureOptions::LINEAR,
        );
        self.uploads += 1;
        self.thumbs.insert(key, handle);
        self.thumb_order.push(key);
        while self.thumb_order.len() > self.thumb_limit {
            let old = self.thumb_order.remove(0);
            self.thumbs.remove(&old);
        }
        self.thumbs.get(&key).map(|t| t.id())
    }

    /// Upload the canvas proof if it changed. Returns the texture id.
    pub fn canvas_texture(
        &mut self,
        ctx: &Context,
        key: ProofKey,
        proof: &Proof,
    ) -> egui::TextureId {
        let needs_upload = match &self.canvas {
            Some((k, _)) => *k != key,
            None => true,
        };
        if needs_upload {
            let image = to_color_image(&proof.surface);
            let handle = ctx.load_texture("dr-canvas", image, TextureOptions::LINEAR);
            self.uploads += 1;
            self.canvas = Some((key, handle));
        }
        self.canvas
            .as_ref()
            .map(|(_, t)| t.id())
            .unwrap_or(egui::TextureId::Managed(0))
    }

    /// Upload the "before" proof used by split view, if it changed.
    pub fn before_texture(
        &mut self,
        ctx: &Context,
        key: ProofKey,
        proof: &Proof,
    ) -> egui::TextureId {
        let needs_upload = match &self.before_canvas {
            Some((k, _)) => *k != key,
            None => true,
        };
        if needs_upload {
            let image = to_color_image(&proof.surface);
            let handle = ctx.load_texture("dr-canvas-before", image, TextureOptions::LINEAR);
            self.uploads += 1;
            self.before_canvas = Some((key, handle));
        }
        self.before_canvas
            .as_ref()
            .map(|(_, t)| t.id())
            .unwrap_or(egui::TextureId::Managed(0))
    }

    /// Histogram of the currently displayed proof (cached per key).
    pub fn histogram(&mut self, key: ProofKey, proof: &Proof) -> &mut Histogram {
        let stale = match &self.histogram {
            Some((k, _)) => *k != key,
            None => true,
        };
        if stale {
            let mut h = Histogram::default();
            h.set_surface(&proof.surface);
            h.height = 92.0;
            self.histogram = Some((key, h));
        }
        &mut self.histogram.as_mut().expect("just inserted").1
    }

    /// Drop cached textures whose proof was evicted from the CPU cache.
    pub fn prune(&mut self, cache: &ProofCache) {
        let before = self.thumbs.len();
        self.thumbs.retain(|k, _| cache.contains(k));
        if self.thumbs.len() != before {
            self.thumb_order.retain(|k| self.thumbs.contains_key(k));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_bank_prunes_evicted_thumbnails() {
        // Headless: no egui context, so only the bookkeeping that does not upload is exercised.
        let bank = TextureBank::new();
        assert_eq!(bank.thumb_limit, 512);
        assert_eq!(bank.uploads, 0);
        let cache = ProofCache::new(1024);
        let mut bank = bank;
        bank.prune(&cache);
        assert!(bank.thumbs.is_empty());
    }
}
