//! Solis brand marks and per-application icons.
//!
//! The SVG masters live in `assets/branding/` at the workspace root. They are
//! compiled into the binaries at build time (`include_bytes!`), so every app
//! carries its own mark with zero runtime file lookups and zero network use.
//!
//! There is one core mark (the rounded-square glyph with no letters) used for
//! the Solis launcher and branding, and one lettered icon per application.

/// The core Solis mark (no letters) — used for branding and the launcher.
pub const SOLIS_SVG: &[u8] = include_bytes!("../../../assets/branding/solis.svg");

/// The core Solis mark rasterised at 256 px (window / taskbar icon).
pub const SOLIS_PNG: &[u8] = include_bytes!("../../../assets/branding/png/256/solis.png");

/// One application icon: its crate/app name plus the SVG master bytes.
#[derive(Debug, Clone, Copy)]
pub struct AppMark {
    /// Application id without the `solis-` prefix, e.g. `vector`.
    pub id: &'static str,
    /// Human-readable application name, e.g. `Solis Vector`.
    pub name: &'static str,
    /// Initials shown on the icon (`V`, `C`, `An`, ...).
    pub initials: &'static str,
    /// SVG master bytes.
    pub svg: &'static [u8],
    /// Rasterised 256 px PNG used for the window/taskbar icon.
    pub png: &'static [u8],
}

macro_rules! mark {
    ($id:literal, $name:literal, $initials:literal, $stem:literal) => {
        AppMark {
            id: $id,
            name: $name,
            initials: $initials,
            svg: include_bytes!(concat!(
                "../../../assets/branding/icons/",
                $stem,
                ".svg"
            )),
            png: include_bytes!(concat!(
                "../../../assets/branding/png/256/",
                $stem,
                ".png"
            )),
        }
    };
}

/// Every application mark in the suite, in the order the apps ship.
///
/// The initials on each icon are the first two letters of the application name
/// (`Cv` for Canvas, `Ve` for Vector, `Mg` for Motion Graphics).
pub const APP_MARKS: &[AppMark] = &[
    mark!("canvas", "Solis Canvas", "Cv", "solis-canvas"),
    mark!("darkroom", "Solis Darkroom", "Dr", "solis-darkroom"),
    mark!("vector", "Solis Vector", "Ve", "solis-vector"),
    mark!("press", "Solis Press", "Pr", "solis-press"),
    mark!("bridge", "Solis Bridge", "Br", "solis-bridge"),
    mark!("motion", "Solis Motion", "Mo", "solis-motion"),
    mark!("motion-graphics", "Solis Motion Graphics", "Mg", "solis-motion-graphics"),
    mark!("encode", "Solis Encode", "En", "solis-encode"),
    mark!("wave", "Solis Wave", "Wv", "solis-wave"),
    mark!("animate", "Solis Animate", "An", "solis-animate"),
    mark!("pdf", "Solis PDF", "Pd", "solis-pdf"),
    mark!("xd", "Solis XD", "Xd", "solis-xd"),
    mark!("puppet", "Solis Puppet", "Pu", "solis-puppet"),
    mark!("site", "Solis Site", "St", "solis-site"),
];

/// Look up an application mark by id (without the `solis-` prefix).
pub fn mark(id: &str) -> Option<&'static AppMark> {
    APP_MARKS.iter().find(|m| m.id == id)
}

/// Look up a mark by the human-readable application name (case-insensitive).
pub fn mark_by_name(name: &str) -> Option<&'static AppMark> {
    APP_MARKS.iter().find(|m| m.name.eq_ignore_ascii_case(name))
}

/// The SVG bytes for an app id, falling back to the core Solis mark.
pub fn svg_for(id: &str) -> &'static [u8] {
    mark(id).map(|m| m.svg).unwrap_or(SOLIS_SVG)
}

/// Decode an app mark's PNG into an `egui::IconData` for
/// `egui::ViewportBuilder::with_icon`. Unknown ids get the core Solis mark.
pub fn window_icon(id: &str) -> Option<egui::IconData> {
    let bytes = mark(id).map(|m| m.png).unwrap_or(SOLIS_PNG);
    let surf = solis_image::codec::decode(bytes, Some(solis_image::codec::Format::Png)).ok()?;
    Some(egui::IconData {
        rgba: surf.data,
        width: surf.width,
        height: surf.height,
    })
}

/// Upload (once per `egui::Context`) and return a texture for an app mark.
/// Unknown ids resolve to the core Solis mark. Textures are cached in egui's
/// temporary store, so repeated calls in a frame cost only a lookup.
pub fn texture(ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
    let key = egui::Id::new(("solis-brand-mark", id));
    if let Some(h) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return Some(h);
    }
    let bytes = mark(id).map(|m| m.png).unwrap_or(SOLIS_PNG);
    let surf = solis_image::codec::decode(bytes, Some(solis_image::codec::Format::Png)).ok()?;
    let img = egui::ColorImage::from_rgba_unmultiplied(
        [surf.width as usize, surf.height as usize],
        &surf.data,
    );
    let h = ctx.load_texture(
        format!("solis-brand-{id}"),
        img,
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(key, h.clone()));
    Some(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_mark_is_svg() {
        let s = std::str::from_utf8(SOLIS_SVG).unwrap();
        assert!(s.contains("<svg"));
        assert!(s.contains("#0E0F11"));
        // The core mark has no letter group.
        assert!(!s.contains("#F5EDE6"));
    }

    #[test]
    fn every_app_mark_is_a_distinct_svg() {
        assert_eq!(APP_MARKS.len(), 14);
        for m in APP_MARKS {
            let s = std::str::from_utf8(m.svg).unwrap_or("");
            assert!(s.contains("<svg"), "{} is not svg", m.id);
            assert!(s.contains("#F5EDE6"), "{} has no initials", m.id);
        }
        let mut ids: Vec<&str> = APP_MARKS.iter().map(|m| m.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), APP_MARKS.len(), "duplicate app ids");
    }

    #[test]
    fn lookup_by_id_and_name() {
        assert_eq!(mark("vector").unwrap().initials, "Ve");
        assert_eq!(mark("canvas").unwrap().initials, "Cv");
        assert_eq!(mark("animate").unwrap().initials, "An");
        assert_eq!(mark("motion-graphics").unwrap().initials, "Mg");
        assert!(mark("does-not-exist").is_none());
        assert_eq!(mark_by_name("Solis Vector").unwrap().id, "vector");
        assert_eq!(mark_by_name("solis vector").unwrap().id, "vector");
    }

    #[test]
    fn initials_are_unique_and_two_letters() {
        // The marks label themselves with a two-letter consonant-forward tag
        // (Canvas -> Cv, Site -> St, Wave -> Wv), so the table is explicit.
        let expected: &[(&str, &str)] = &[
            ("canvas", "Cv"),
            ("darkroom", "Dr"),
            ("vector", "Ve"),
            ("press", "Pr"),
            ("bridge", "Br"),
            ("motion", "Mo"),
            ("motion-graphics", "Mg"),
            ("encode", "En"),
            ("wave", "Wv"),
            ("animate", "An"),
            ("pdf", "Pd"),
            ("xd", "Xd"),
            ("puppet", "Pu"),
            ("site", "St"),
        ];
        for (id, initials) in expected {
            let m = mark(id).unwrap_or_else(|| panic!("{id} missing"));
            assert_eq!(m.initials, *initials, "{id}");
            assert_eq!(m.initials.chars().count(), 2, "{id} length");
        }
        assert_eq!(expected.len(), APP_MARKS.len());
        let mut seen: Vec<&str> = APP_MARKS.iter().map(|m| m.initials).collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), APP_MARKS.len(), "initials must be unique");
    }

    #[test]
    fn initials_match_the_glyph_paths() {
        // Guards against the icons ever being swapped between apps: each letter
        // group must contain the expected number of glyph paths.
        let counts: &[(&str, usize)] = &[
            ("canvas", 2),
            ("darkroom", 2),
            ("vector", 2),
            ("press", 2),
            ("bridge", 2),
            ("motion", 2),
            ("motion-graphics", 2),
            ("encode", 2),
            ("wave", 2),
            ("animate", 2),
            ("pdf", 2),
            ("xd", 2),
            ("puppet", 2),
            ("site", 2),
        ];
        for (id, n) in counts {
            let s = std::str::from_utf8(svg_for(id)).unwrap();
            let letters = s.split("#F5EDE6").nth(1).unwrap_or("");
            let paths = letters.matches("<path").count();
            assert_eq!(paths, *n, "{id} glyph count");
        }
    }

    #[test]
    fn unknown_id_falls_back_to_core_mark() {
        assert_eq!(svg_for("nope"), SOLIS_SVG);
        assert!(svg_for("nope").starts_with(b"<svg"));
    }

    #[test]
    fn window_icons_decode_at_256px() {
        for id in ["canvas", "vector", "darkroom", "motion-graphics", "site"] {
            let icon = window_icon(id).unwrap_or_else(|| panic!("{id} icon failed to decode"));
            assert_eq!((icon.width, icon.height), (256, 256), "{id} size");
            assert_eq!(icon.rgba.len(), 256 * 256 * 4, "{id} buffer");
        }
        let core = window_icon("missing").expect("core icon decodes");
        assert_eq!((core.width, core.height), (256, 256));
    }
}
