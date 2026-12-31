//! Built-in and user develop presets.
//!
//! Built-ins are compiled into the binary (so the app is fully useful offline and
//! with an empty config dir). User presets are JSON files in
//! `<config>/Solis Darkroom/presets/` and are loaded on demand.

use crate::catalog::UserPreset;
use crate::develop::{Crop, DevelopSettings, HslBand, Sharpening, SplitToning};
use std::path::{Path, PathBuf};

/// One selectable preset: either built in or read from disk.
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    pub name: String,
    pub description: String,
    pub settings: DevelopSettings,
    pub builtin: bool,
}

impl Preset {
    pub fn new(name: &str, description: &str, settings: DevelopSettings) -> Self {
        Self {
            name: name.to_string(),
            description: description.to_string(),
            settings,
            builtin: true,
        }
    }
}

fn band(hue: f32, sat: f32, lum: f32) -> HslBand {
    HslBand {
        hue,
        saturation: sat,
        luminance: lum,
    }
}

/// The presets shipped with the app.
///
/// They are deliberately plain settings objects (no machine-learned looks), so each
/// one is reproducible and inspectable by the user.
pub fn builtin_presets() -> Vec<Preset> {
    let mut out = Vec::new();

    out.push(Preset::new(
        "Punchy",
        "High contrast, strong colour and a little clarity. Good for street and travel.",
        DevelopSettings {
            exposure: 0.15,
            contrast: 28.0,
            highlights: -22.0,
            shadows: 18.0,
            vibrance: 32.0,
            saturation: 6.0,
            clarity: 24.0,
            blacks: -12.0,
            sharpening: Sharpening {
                amount: 40.0,
                radius: 1.0,
                detail: 30.0,
                masking: 10.0,
            },
            ..Default::default()
        },
    ));

    out.push(Preset::new(
        "Matte",
        "Lifted blacks and a flattened curve for a filmic, faded look.",
        DevelopSettings {
            contrast: -14.0,
            highlights: -18.0,
            shadows: 26.0,
            blacks: 22.0,
            vibrance: 10.0,
            tone_curve: vec![[0.0, 0.10], [0.5, 0.52], [1.0, 0.94]],
            split_toning: SplitToning {
                shadow_hue: 200.0,
                shadow_saturation: 14.0,
                highlight_hue: 40.0,
                highlight_saturation: 8.0,
                balance: 0.0,
            },
            ..Default::default()
        },
    ));

    out.push(Preset::new(
        "B&W",
        "Desaturated with a contrast S-curve and a cool shadow tint.",
        DevelopSettings {
            saturation: -100.0,
            contrast: 22.0,
            clarity: 18.0,
            tone_curve: vec![[0.0, 0.0], [0.25, 0.20], [0.75, 0.82], [1.0, 1.0]],
            split_toning: SplitToning {
                shadow_hue: 220.0,
                shadow_saturation: 18.0,
                highlight_hue: 45.0,
                highlight_saturation: 6.0,
                balance: -10.0,
            },
            grain: 18.0,
            sharpening: Sharpening {
                amount: 35.0,
                radius: 1.2,
                detail: 40.0,
                masking: 0.0,
            },
            ..Default::default()
        },
    ));

    out.push(Preset::new(
        "Portrait warm",
        "Gentle contrast, warm skin, softened detail. Pair with the orange HSL band.",
        DevelopSettings {
            exposure: 0.25,
            contrast: 6.0,
            highlights: -14.0,
            shadows: 14.0,
            temperature: 12.0,
            tint: 4.0,
            vibrance: 14.0,
            clarity: -8.0,
            sharpening: Sharpening {
                amount: 22.0,
                radius: 1.4,
                detail: 20.0,
                masking: 55.0,
            },
            noise_reduction: 18.0,
            hsl: crate::develop::Hsl {
                orange: band(2.0, 10.0, 6.0),
                red: band(0.0, 4.0, 2.0),
                ..Default::default()
            },
            ..Default::default()
        },
    ));

    out.push(Preset::new(
        "Landscape",
        "Punchy skies, deeper foliage, stronger clarity and a slight vignette.",
        DevelopSettings {
            contrast: 18.0,
            highlights: -30.0,
            shadows: 22.0,
            whites: 8.0,
            blacks: -16.0,
            vibrance: 26.0,
            clarity: 30.0,
            dehaze: 14.0,
            lens_vignette: -18.0,
            sharpening: Sharpening {
                amount: 55.0,
                radius: 1.0,
                detail: 45.0,
                masking: 20.0,
            },
            hsl: crate::develop::Hsl {
                blue: band(-4.0, 22.0, -10.0),
                aqua: band(-2.0, 16.0, -6.0),
                green: band(6.0, 18.0, -8.0),
                ..Default::default()
            },
            ..Default::default()
        },
    ));

    out.push(Preset::new(
        "Golden hour",
        "Warm highlights, cool shadows and lifted exposure.",
        DevelopSettings {
            exposure: 0.20,
            temperature: 20.0,
            tint: 6.0,
            highlights: 6.0,
            shadows: 16.0,
            vibrance: 20.0,
            split_toning: SplitToning {
                shadow_hue: 215.0,
                shadow_saturation: 12.0,
                highlight_hue: 38.0,
                highlight_saturation: 24.0,
                balance: 20.0,
            },
            ..Default::default()
        },
    ));

    out.push(Preset::new(
        "Cool night",
        "Blue-shifted shadows for night and twilight shots.",
        DevelopSettings {
            exposure: 0.35,
            temperature: -22.0,
            tint: -6.0,
            contrast: 12.0,
            shadows: 30.0,
            highlights: -10.0,
            vibrance: 12.0,
            noise_reduction: 55.0,
            noise_detail: 40.0,
            split_toning: SplitToning {
                shadow_hue: 230.0,
                shadow_saturation: 26.0,
                highlight_hue: 190.0,
                highlight_saturation: 10.0,
                balance: 0.0,
            },
            ..Default::default()
        },
    ));

    out.push(Preset::new(
        "High key",
        "Bright, airy, minimal contrast for studio and product work.",
        DevelopSettings {
            exposure: 0.8,
            contrast: -18.0,
            highlights: -20.0,
            shadows: 30.0,
            whites: 20.0,
            vibrance: 8.0,
            sharpening: Sharpening {
                amount: 28.0,
                radius: 1.0,
                detail: 25.0,
                masking: 0.0,
            },
            ..Default::default()
        },
    ));

    out.push(Preset::new(
        "Square crop",
        "1:1 centred crop with the edit stack untouched.",
        DevelopSettings {
            crop: Crop {
                x: 0.1667,
                y: 0.0,
                w: 0.6666,
                h: 1.0,
            },
            ..Default::default()
        },
    ));

    out
}

/// Look up a built-in preset by name (case-insensitive).
pub fn find_builtin(name: &str) -> Option<Preset> {
    let n = name.trim().to_lowercase();
    builtin_presets()
        .into_iter()
        .find(|p| p.name.to_lowercase() == n)
}

/// Apply a preset to settings, returning the merged result.
///
/// Presets are full settings blobs, so applying one replaces the edit stack (that is
/// what Lightroom does too). Use [`merge_preset`] for a field-wise merge.
pub fn apply_preset(current: &DevelopSettings, preset: &Preset) -> DevelopSettings {
    let mut next = preset.settings.clone();
    // Presets never change the crop unless they say so (keeps user framing).
    if preset.settings.crop.is_full() {
        next.crop = current.crop;
        next.straighten = current.straighten;
    }
    next
}

/// Field-wise merge: only non-default preset fields overwrite the current settings.
pub fn merge_preset(current: &DevelopSettings, preset: &Preset) -> DevelopSettings {
    let base = DevelopSettings::default();
    let p = &preset.settings;
    let mut out = current.clone();
    macro_rules! merge {
        ($field:ident) => {
            if (p.$field - base.$field).abs() > 1e-6 {
                out.$field = p.$field;
            }
        };
    }
    merge!(exposure);
    merge!(contrast);
    merge!(highlights);
    merge!(shadows);
    merge!(whites);
    merge!(blacks);
    merge!(temperature);
    merge!(tint);
    merge!(vibrance);
    merge!(saturation);
    merge!(clarity);
    merge!(dehaze);
    merge!(hue);
    merge!(straighten);
    merge!(noise_reduction);
    merge!(noise_detail);
    merge!(lens_vignette);
    merge!(grain);
    if !p.tone_curve.is_empty() && p.tone_curve.len() != 2 {
        out.tone_curve = p.tone_curve.clone();
    }
    if !p.crop.is_full() {
        out.crop = p.crop;
    }
    if !p.split_toning.is_identity() {
        out.split_toning = p.split_toning;
    }
    if !p.hsl.is_identity() {
        out.hsl = p.hsl;
    }
    if p.sharpening != base.sharpening {
        out.sharpening = p.sharpening;
    }
    out
}

/// Preset store backed by a config directory.
#[derive(Debug, Clone)]
pub struct PresetStore {
    pub dir: PathBuf,
    pub user: Vec<UserPreset>,
    pub errors: Vec<String>,
}

impl PresetStore {
    pub fn new(dir: PathBuf) -> Self {
        let mut s = Self {
            dir,
            user: Vec::new(),
            errors: Vec::new(),
        };
        s.reload();
        s
    }

    /// Preset directory next to the catalog inside the app config dir.
    pub fn default_dir() -> PathBuf {
        solis_core::settings::config_dir("Solis Darkroom").join("presets")
    }

    pub fn reload(&mut self) {
        self.user.clear();
        self.errors.clear();
        let rd = match std::fs::read_dir(&self.dir) {
            Ok(rd) => rd,
            Err(_) => return,
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("json"))
                != Some(true)
            {
                continue;
            }
            match load_user_preset(&path) {
                Ok(p) => self.user.push(p),
                Err(e) => {
                    if self.errors.len() < 20 {
                        self.errors.push(format!("{}: {e}", path.display()));
                    }
                }
            }
        }
        self.user.sort_by_key(|a| a.name.to_lowercase());
    }

    /// All presets: built-ins first, then user presets.
    pub fn all(&self) -> Vec<Preset> {
        let mut v = builtin_presets();
        for u in &self.user {
            v.push(Preset {
                name: u.name.clone(),
                description: "User preset".to_string(),
                settings: u.settings.clone(),
                builtin: false,
            });
        }
        v
    }

    /// Look up a preset by name (case-insensitive), built-ins and user presets alike.
    ///
    /// The dialog uses this to warn before a user preset shadows a built-in name.
    pub fn find(&self, name: &str) -> Option<Preset> {
        self.all()
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name.trim()))
    }

    /// Save the given settings as a named user preset. Overwrites same-named presets.
    pub fn save(&mut self, name: &str, settings: &DevelopSettings) -> Result<PathBuf, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("preset name must not be empty".into());
        }
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let up = UserPreset {
            name: name.to_string(),
            settings: settings.clone(),
        };
        let path = self.dir.join(format!("{}.json", sanitize_file_stem(name)));
        let json = serde_json::to_string_pretty(&up).map_err(|e| e.to_string())?;
        solis_core::error::write_file_atomic(&path, json.as_bytes()).map_err(|e| e.to_string())?;
        self.reload();
        Ok(path)
    }

    pub fn delete(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if find_builtin(name).is_some() {
            return Err("built-in presets cannot be deleted".into());
        }
        let path = self.dir.join(format!("{}.json", sanitize_file_stem(name)));
        if path.exists() {
            std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        self.reload();
        Ok(())
    }

    /// True when a user preset with that name exists.
    pub fn has_user_preset(&self, name: &str) -> bool {
        self.user
            .iter()
            .any(|u| u.name.eq_ignore_ascii_case(name.trim()))
    }
}

fn load_user_preset(path: &Path) -> Result<UserPreset, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

/// Make a filesystem-safe file stem out of a preset name.
pub fn sanitize_file_stem(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim().to_string();
    if trimmed.is_empty() {
        "preset".to_string()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "solis-darkroom-presets-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn builtin_presets_are_named_and_non_identity() {
        let presets = builtin_presets();
        assert!(
            presets.len() >= 8,
            "expected several built-ins, got {}",
            presets.len()
        );
        for p in &presets {
            assert!(!p.name.is_empty());
            assert!(p.builtin);
            assert!(!p.settings.is_identity(), "preset {} does nothing", p.name);
        }
        let names: Vec<&str> = presets.iter().map(|p| p.name.as_str()).collect();
        for want in ["Punchy", "Matte", "B&W", "Portrait warm", "Landscape"] {
            assert!(names.contains(&want), "missing built-in {want}");
        }
    }

    #[test]
    fn apply_preset_changes_pixels_and_keeps_user_crop() {
        use solis_color::Rgba8;
        use solis_image::Surface;
        let mut current = DevelopSettings {
            crop: Crop {
                x: 0.25,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            },
            ..Default::default()
        };
        let p = find_builtin("punchy").unwrap();
        let merged = apply_preset(&current, &p);
        assert_eq!(
            merged.crop, current.crop,
            "crop must survive a non-crop preset"
        );
        assert!((merged.contrast - 28.0).abs() < 1e-6);

        let src = Surface::filled(4, 4, Rgba8::new(120, 120, 120, 255));
        let out = merged.apply(&src);
        assert_ne!(
            out.get(0, 0),
            src.get(0, 0),
            "preset must visibly change pixels"
        );

        // The crop-only preset overrides the crop.
        current.crop = Crop::default();
        let square = find_builtin("Square crop").unwrap();
        let merged = apply_preset(&current, &square);
        assert!(!merged.crop.is_full());
    }

    #[test]
    fn bw_preset_produces_greyscale() {
        use solis_color::Rgba8;
        use solis_image::Surface;
        let src = Surface::filled(2, 2, Rgba8::new(200, 60, 40, 255));
        let p = find_builtin("B&W").unwrap();
        // Desaturation itself must be neutral.
        let mut neutral = p.settings.clone();
        neutral.split_toning = SplitToning::default();
        let out = neutral.apply(&src);
        let c = out.get(0, 0);
        assert!(
            (c.r as i32 - c.b as i32).abs() < 6,
            "desaturation left colour: {c:?}"
        );
        // With the preset's cool shadow tint the shadows lean blue, as documented.
        let tinted = p.settings.apply(&src).get(0, 0);
        assert!(
            tinted.b >= tinted.r,
            "B&W preset shadow tint should be cool: {tinted:?}"
        );
    }

    #[test]
    fn merge_preset_only_overrides_non_defaults() {
        let current = DevelopSettings {
            exposure: 2.0,
            saturation: 30.0,
            ..Default::default()
        };
        // A hypothetical preset that only sets contrast.
        let p = Preset {
            name: "Contrast only".into(),
            description: String::new(),
            settings: DevelopSettings {
                contrast: 15.0,
                ..Default::default()
            },
            builtin: false,
        };
        let merged = merge_preset(&current, &p);
        assert!(
            (merged.exposure - 2.0).abs() < 1e-6,
            "existing exposure must survive"
        );
        assert!((merged.saturation - 30.0).abs() < 1e-6);
        assert!((merged.contrast - 15.0).abs() < 1e-6);
    }

    #[test]
    fn user_preset_save_load_delete_roundtrip() {
        let dir = temp_dir("roundtrip");
        let mut store = PresetStore::new(dir.clone());
        assert!(store.user.is_empty());

        let settings = DevelopSettings {
            exposure: 1.25,
            contrast: -12.0,
            ..Default::default()
        };
        let path = store.save("My look / v2", &settings).unwrap();
        assert!(path.exists(), "preset file must be written");
        assert_eq!(store.user.len(), 1);
        assert!(store.has_user_preset("My look / v2"));

        // A fresh store reads it back from disk.
        let store2 = PresetStore::new(dir.clone());
        let found = store2
            .find("my look / v2")
            .expect("preset should be found case-insensitively");
        assert!(!found.builtin);
        assert!((found.settings.exposure - 1.25).abs() < 1e-6);
        assert_eq!(found.settings.contrast, -12.0);

        let mut store3 = PresetStore::new(dir.clone());
        store3.delete("My look / v2").unwrap();
        assert!(store3.user.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preset_store_lists_builtins_before_user() {
        let dir = temp_dir("order");
        let mut store = PresetStore::new(dir.clone());
        store
            .save(
                "AAA user",
                &DevelopSettings {
                    contrast: 5.0,
                    ..Default::default()
                },
            )
            .unwrap();
        let all = store.all();
        assert!(all[0].builtin);
        assert_eq!(all.last().unwrap().name, "AAA user");
        assert!(!all.last().unwrap().builtin);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_preset_file_is_reported_not_fatal() {
        let dir = temp_dir("corrupt");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("broken.json"), b"{ not json").unwrap();
        let store = PresetStore::new(dir.clone());
        assert_eq!(store.user.len(), 0);
        assert_eq!(store.errors.len(), 1);
        assert!(store.all().iter().all(|p| p.builtin));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builtin_preset_cannot_be_deleted_or_shadowed_silently() {
        let dir = temp_dir("builtin-delete");
        let mut store = PresetStore::new(dir.clone());
        assert!(store.delete("Punchy").is_err());
        assert_eq!(sanitize_file_stem("a/b:c*"), "a_b_c_");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preset_settings_serde_roundtrip() {
        let p = find_builtin("Landscape").unwrap();
        let json = serde_json::to_string(&p.settings).unwrap();
        let back: DevelopSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back, p.settings);
    }
}
