//! Build tooling for Solis. Not shipped in any application.
//!
//! `cargo run -p xtask -- icons` regenerates the toolbar icon PNGs in
//! `crates/solis-ui/assets/icons/` from the vector descriptions below.
//!
//! Why a generator instead of hand-drawn PNGs: the icons are simple geometric
//! marks, so describing them in code keeps them consistent (same stroke width,
//! same grid, same optical weight) and makes a new tool icon a two-line change.
//!
//! This exists because the toolbar previously drew Unicode dingbats that egui's
//! bundled fonts do not contain, so every tool button rendered as an empty box.

use std::path::PathBuf;

#[derive(Clone, Copy)]
enum Shape {
    /// A stroked polyline through the given points.
    Line(&'static [(f32, f32)]),
    /// A stroked axis-aligned rounded box: x, y, w, h, corner radius.
    Rect(f32, f32, f32, f32, f32),
    /// A filled circle.
    Dot((f32, f32), f32),
    /// A stroked ellipse: centre, rx, ry.
    Ellipse((f32, f32), f32, f32),
    /// A stroked elliptical arc: centre, rx, ry, start degrees, end degrees.
    Arc((f32, f32), f32, f32, f32, f32),
    /// A stroked spiral: centre, start radius, end radius, turns.
    Spiral((f32, f32), f32, f32, f32),
    /// A stroked n-pointed star: centre, outer radius, inner radius, rotation degrees.
    Star((f32, f32), f32, f32, u32, f32),
    /// A solid, filled n-pointed star.
    StarFilled((f32, f32), f32, f32, u32, f32),
}

struct IconDef {
    name: &'static str,
    shapes: &'static [Shape],
}

const ICONS: &[IconDef] = &[
    IconDef {
        name: "move",
        shapes: &[
            Shape::Line(&[(12.0, 3.0), (12.0, 21.0)]),
            Shape::Line(&[(3.0, 12.0), (21.0, 12.0)]),
            Shape::Line(&[(12.0, 3.0), (9.0, 6.0)]),
            Shape::Line(&[(12.0, 3.0), (15.0, 6.0)]),
            Shape::Line(&[(12.0, 21.0), (9.0, 18.0)]),
            Shape::Line(&[(12.0, 21.0), (15.0, 18.0)]),
            Shape::Line(&[(3.0, 12.0), (6.0, 9.0)]),
            Shape::Line(&[(3.0, 12.0), (6.0, 15.0)]),
            Shape::Line(&[(21.0, 12.0), (18.0, 9.0)]),
            Shape::Line(&[(21.0, 12.0), (18.0, 15.0)]),
        ],
    },
    IconDef {
        name: "rect-select",
        shapes: &[
            // Dashed rectangle.
            Shape::Line(&[(4.0, 5.0), (9.0, 5.0)]),
            Shape::Line(&[(13.0, 5.0), (20.0, 5.0)]),
            Shape::Line(&[(4.0, 19.0), (9.0, 19.0)]),
            Shape::Line(&[(13.0, 19.0), (20.0, 19.0)]),
            Shape::Line(&[(4.0, 5.0), (4.0, 10.0)]),
            Shape::Line(&[(4.0, 14.0), (4.0, 19.0)]),
            Shape::Line(&[(20.0, 5.0), (20.0, 10.0)]),
            Shape::Line(&[(20.0, 14.0), (20.0, 19.0)]),
        ],
    },
    IconDef {
        name: "ellipse-select",
        shapes: &[Shape::Ellipse((12.0, 12.0), 8.5, 7.0)],
    },
    IconDef {
        name: "lasso",
        shapes: &[
            Shape::Ellipse((12.0, 10.0), 7.0, 6.0),
            Shape::Line(&[(7.5, 15.0), (7.0, 21.0)]),
        ],
    },
    IconDef {
        name: "poly-select",
        shapes: &[Shape::Line(&[
            (11.0, 4.0),
            (20.0, 9.0),
            (16.0, 19.0),
            (6.0, 19.0),
            (4.0, 9.0),
            (11.0, 4.0),
        ])],
    },
    IconDef {
        name: "magic-wand",
        shapes: &[
            Shape::Line(&[(5.0, 19.0), (15.0, 9.0)]),
            Shape::Line(&[(15.0, 9.0), (17.0, 4.0)]),
            Shape::Line(&[(17.0, 4.0), (20.0, 7.0)]),
            Shape::Line(&[(20.0, 7.0), (15.0, 9.0)]),
            Shape::Line(&[(19.0, 15.0), (19.0, 19.0)]),
            Shape::Line(&[(17.0, 17.0), (21.0, 17.0)]),
        ],
    },
    IconDef {
        name: "crop",
        shapes: &[
            Shape::Line(&[(7.0, 3.0), (7.0, 17.0)]),
            Shape::Line(&[(7.0, 17.0), (21.0, 17.0)]),
            Shape::Line(&[(3.0, 7.0), (17.0, 7.0)]),
            Shape::Line(&[(17.0, 7.0), (17.0, 21.0)]),
        ],
    },
    IconDef {
        name: "brush",
        shapes: &[
            // Handle, ferrule, and a fat bristle head so it reads as a brush
            // rather than a plain diagonal line.
            Shape::Line(&[(20.0, 4.0), (12.0, 12.0)]),
            Shape::Line(&[(12.0, 12.0), (14.0, 14.0)]),
            Shape::Line(&[(14.0, 14.0), (9.0, 19.0)]),
            Shape::Line(&[(9.0, 19.0), (4.0, 20.0)]),
            Shape::Line(&[(4.0, 20.0), (5.0, 15.0)]),
            Shape::Line(&[(5.0, 15.0), (12.0, 12.0)]),
        ],
    },
    IconDef {
        name: "eraser",
        shapes: &[
            // A tilted block (not 45°, so it does not read as a diamond) with the
            // divider line that separates the rubber tip from the holder.
            Shape::Line(&[(4.0, 16.0), (10.0, 9.0)]),
            Shape::Line(&[(10.0, 9.0), (19.0, 14.0)]),
            Shape::Line(&[(19.0, 14.0), (13.0, 21.0)]),
            Shape::Line(&[(13.0, 21.0), (4.0, 16.0)]),
            Shape::Line(&[(7.0, 12.5), (16.0, 17.5)]),
        ],
    },
    IconDef {
        name: "clone",
        shapes: &[
            Shape::Line(&[(4.0, 19.0), (20.0, 19.0)]),
            Shape::Line(&[(7.0, 19.0), (7.0, 14.0)]),
            Shape::Line(&[(17.0, 19.0), (17.0, 14.0)]),
            Shape::Line(&[(7.0, 14.0), (17.0, 14.0)]),
            Shape::Line(&[(10.0, 14.0), (11.0, 5.0)]),
            Shape::Line(&[(11.0, 5.0), (13.0, 5.0)]),
            Shape::Line(&[(13.0, 5.0), (14.0, 14.0)]),
        ],
    },
    IconDef {
        name: "healing",
        shapes: &[
            Shape::Ellipse((12.0, 12.0), 8.0, 8.0),
            Shape::Line(&[(12.0, 7.0), (12.0, 17.0)]),
            Shape::Line(&[(7.0, 12.0), (17.0, 12.0)]),
        ],
    },
    IconDef {
        name: "gradient",
        shapes: &[
            Shape::Rect(3.5, 6.0, 17.0, 12.0, 1.0),
            Shape::Line(&[(9.0, 6.0), (9.0, 18.0)]),
            Shape::Line(&[(15.0, 6.0), (15.0, 18.0)]),
        ],
    },
    IconDef {
        name: "fill",
        shapes: &[
            Shape::Line(&[(4.0, 12.0), (12.0, 4.0)]),
            Shape::Line(&[(12.0, 4.0), (19.0, 11.0)]),
            Shape::Line(&[(19.0, 11.0), (11.0, 19.0)]),
            Shape::Line(&[(11.0, 19.0), (4.0, 12.0)]),
            Shape::Line(&[(16.0, 3.0), (16.0, 8.0)]),
            Shape::Dot((19.5, 19.5), 2.0),
        ],
    },
    IconDef {
        name: "picker",
        shapes: &[Shape::Line(&[
            (4.0, 20.0),
            (12.0, 12.0),
            (15.0, 9.0),
            (19.0, 5.0),
            (16.0, 2.0),
            (12.0, 6.0),
            (9.0, 9.0),
            (12.0, 12.0),
        ])],
    },
    IconDef {
        name: "text",
        shapes: &[
            Shape::Line(&[(5.0, 5.0), (19.0, 5.0)]),
            Shape::Line(&[(12.0, 5.0), (12.0, 20.0)]),
            Shape::Line(&[(9.0, 20.0), (15.0, 20.0)]),
        ],
    },
    IconDef {
        name: "shape-rect",
        shapes: &[Shape::Rect(4.0, 6.0, 16.0, 12.0, 0.0)],
    },
    IconDef {
        name: "shape-ellipse",
        shapes: &[Shape::Ellipse((12.0, 12.0), 8.0, 8.0)],
    },
    IconDef {
        name: "shape-line",
        shapes: &[Shape::Line(&[(5.0, 19.0), (19.0, 5.0)])],
    },
    IconDef {
        name: "pen",
        shapes: &[
            Shape::Line(&[(12.0, 3.0), (5.0, 14.0)]),
            Shape::Line(&[(5.0, 14.0), (12.0, 21.0)]),
            Shape::Line(&[(12.0, 21.0), (19.0, 14.0)]),
            Shape::Line(&[(19.0, 14.0), (12.0, 3.0)]),
            Shape::Line(&[(12.0, 9.0), (12.0, 15.0)]),
        ],
    },
    IconDef {
        name: "hand",
        shapes: &[
            Shape::Line(&[(6.0, 12.0), (6.0, 6.0)]),
            Shape::Line(&[(9.0, 12.0), (9.0, 4.0)]),
            Shape::Line(&[(12.0, 12.0), (12.0, 4.0)]),
            Shape::Line(&[(15.0, 12.0), (15.0, 6.0)]),
            Shape::Line(&[(6.0, 12.0), (5.0, 15.0)]),
            Shape::Line(&[(5.0, 15.0), (8.0, 21.0)]),
            Shape::Line(&[(8.0, 21.0), (16.0, 21.0)]),
            Shape::Line(&[(16.0, 21.0), (18.0, 14.0)]),
            Shape::Line(&[(18.0, 14.0), (15.0, 12.0)]),
        ],
    },
    IconDef {
        name: "zoom",
        shapes: &[
            Shape::Ellipse((10.5, 10.5), 6.5, 6.5),
            Shape::Line(&[(15.5, 15.5), (20.0, 20.0)]),
            Shape::Line(&[(7.5, 10.5), (13.5, 10.5)]),
            Shape::Line(&[(10.5, 7.5), (10.5, 13.5)]),
        ],
    },
    // ---------------------------------------------------------------- vector
    IconDef {
        name: "direct-select",
        shapes: &[
            // Hollow arrow with an anchor point at its base.
            Shape::Line(&[(6.0, 4.0), (6.0, 18.0)]),
            Shape::Line(&[(6.0, 18.0), (10.0, 14.0)]),
            Shape::Line(&[(10.0, 14.0), (14.0, 20.0)]),
            Shape::Line(&[(6.0, 4.0), (16.0, 11.0)]),
            Shape::Line(&[(16.0, 11.0), (10.0, 14.0)]),
            Shape::Dot((18.5, 6.5), 2.0),
        ],
    },
    IconDef {
        name: "curvature",
        shapes: &[
            // A curved path with two anchors.
            Shape::Arc((12.0, 16.0), 9.0, 9.0, 200.0, 340.0),
            Shape::Dot((4.0, 12.5), 2.0),
            Shape::Dot((20.0, 12.5), 2.0),
        ],
    },
    IconDef {
        name: "pencil",
        shapes: &[
            // Pencil body outline with a tapered tip at the lower left.
            Shape::Line(&[(19.0, 5.0), (10.0, 14.0)]),
            Shape::Line(&[(19.0, 5.0), (17.0, 9.0)]),
            Shape::Line(&[(17.0, 9.0), (9.0, 19.0)]),
            Shape::Line(&[(9.0, 19.0), (5.0, 20.0)]),
            Shape::Line(&[(5.0, 20.0), (6.0, 16.0)]),
            Shape::Line(&[(6.0, 16.0), (14.0, 8.0)]),
            Shape::Line(&[(14.0, 8.0), (19.0, 5.0)]),
            Shape::Line(&[(14.0, 8.0), (17.0, 9.0)]),
        ],
    },
    IconDef {
        name: "polygon",
        shapes: &[Shape::Line(&[
            (12.0, 4.0),
            (20.0, 10.0),
            (17.0, 20.0),
            (7.0, 20.0),
            (4.0, 10.0),
            (12.0, 4.0),
        ])],
    },
    IconDef {
        name: "star",
        shapes: &[Shape::Star((12.0, 12.0), 9.0, 4.0, 5, 270.0)],
    },
    IconDef {
        name: "star-filled",
        shapes: &[Shape::StarFilled((12.0, 12.0), 9.0, 4.0, 5, 270.0)],
    },
    IconDef {
        name: "spiral",
        shapes: &[Shape::Spiral((12.0, 12.0), 2.0, 9.0, 2.0)],
    },
    IconDef {
        name: "arc",
        shapes: &[Shape::Arc((12.0, 14.0), 9.0, 9.0, 180.0, 360.0)],
    },
    IconDef {
        name: "knife",
        shapes: &[
            // A craft-knife blade plus a handle, clearly not a single stroke.
            Shape::Line(&[(20.0, 4.0), (9.0, 15.0)]),
            Shape::Line(&[(9.0, 15.0), (11.0, 9.0)]),
            Shape::Line(&[(11.0, 9.0), (17.0, 3.0)]),
            Shape::Line(&[(17.0, 3.0), (20.0, 4.0)]),
            Shape::Line(&[(9.0, 15.0), (4.0, 20.0)]),
            Shape::Line(&[(4.0, 20.0), (6.0, 14.0)]),
            Shape::Line(&[(6.0, 14.0), (9.0, 15.0)]),
        ],
    },
    // ------------------------------------------------- panel inline controls
    // These replace geometric Unicode symbols (⧉ ▲ ✕ 👁 ● ▣), none of which
    // exist in the bundled fonts either.
    IconDef {
        name: "duplicate",
        shapes: &[
            Shape::Rect(3.5, 3.5, 12.0, 12.0, 1.0),
            Shape::Rect(8.5, 8.5, 12.0, 12.0, 1.0),
        ],
    },
    IconDef {
        name: "arrow-up",
        shapes: &[
            Shape::Line(&[(12.0, 20.0), (12.0, 5.0)]),
            Shape::Line(&[(12.0, 5.0), (6.0, 11.0)]),
            Shape::Line(&[(12.0, 5.0), (18.0, 11.0)]),
        ],
    },
    IconDef {
        name: "arrow-down",
        shapes: &[
            Shape::Line(&[(12.0, 4.0), (12.0, 19.0)]),
            Shape::Line(&[(12.0, 19.0), (6.0, 13.0)]),
            Shape::Line(&[(12.0, 19.0), (18.0, 13.0)]),
        ],
    },
    IconDef {
        name: "close",
        shapes: &[
            Shape::Line(&[(5.0, 5.0), (19.0, 19.0)]),
            Shape::Line(&[(19.0, 5.0), (5.0, 19.0)]),
        ],
    },
    IconDef {
        name: "eye",
        shapes: &[
            // An eye: upper and lower lens arcs plus a pupil.
            Shape::Arc((12.0, 12.0), 9.5, 6.5, 20.0, 160.0),
            Shape::Arc((12.0, 12.0), 9.5, 6.5, 200.0, 340.0),
            Shape::Dot((12.0, 12.0), 2.6),
        ],
    },
    IconDef {
        name: "eye-off",
        shapes: &[
            Shape::Arc((12.0, 12.0), 9.5, 6.5, 20.0, 160.0),
            Shape::Arc((12.0, 12.0), 9.5, 6.5, 200.0, 340.0),
            // The strike-through that marks it as hidden.
            Shape::Line(&[(4.0, 20.0), (20.0, 4.0)]),
        ],
    },
    IconDef {
        name: "dot-filled",
        shapes: &[Shape::Dot((12.0, 12.0), 4.2)],
    },
    IconDef {
        name: "dot-hollow",
        shapes: &[Shape::Ellipse((12.0, 12.0), 4.2, 4.2)],
    },
    IconDef {
        name: "lock",
        shapes: &[
            // Shackle plus body.
            Shape::Arc((12.0, 9.5), 4.5, 4.5, 180.0, 360.0),
            Shape::Line(&[(7.5, 9.5), (7.5, 13.0)]),
            Shape::Line(&[(16.5, 9.5), (16.5, 13.0)]),
            Shape::Rect(4.5, 12.0, 15.0, 9.5, 1.5),
        ],
    },
    IconDef {
        name: "lock-open",
        shapes: &[
            // The shackle is lifted and swung to the right, leaving the left
            // side of the body open: this is what distinguishes it from `lock`.
            Shape::Arc((15.0, 8.0), 4.5, 4.5, 180.0, 340.0),
            Shape::Line(&[(10.5, 8.0), (10.5, 11.0)]),
            Shape::Rect(4.5, 12.0, 15.0, 9.5, 1.5),
        ],
    },
];

const SIZE: u32 = 24;
/// 4x4 samples per pixel.
const SS: u32 = 4;
const STROKE: f32 = 1.7;

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("icons") => generate_icons(),
        other => {
            eprintln!("usage: cargo run -p xtask -- icons");
            if let Some(o) = other {
                eprintln!("unexpected argument: {o}");
            }
            std::process::exit(2);
        }
    }
}

fn out_dir() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask has no parent directory")
        .to_path_buf();
    root.join("crates/solis-ui/assets/icons")
}

fn generate_icons() {
    let dir = out_dir();
    std::fs::create_dir_all(&dir).expect("could not create the icon directory");
    for def in ICONS {
        let rgba = rasterize(def.shapes);
        let path = dir.join(format!("{}.png", def.name));
        let surface = solis_image::Surface::from_rgba(SIZE, SIZE, rgba);
        solis_image::codec::save(&surface, &path, 100)
            .unwrap_or_else(|e| panic!("could not write {}: {e}", path.display()));
        println!("wrote {}", path.display());
    }
    println!("{} icons written to {}", ICONS.len(), dir.display());
}

/// Rasterize the shapes into white-on-transparent RGBA with 4x4 supersampling.
fn rasterize(shapes: &[Shape]) -> Vec<u8> {
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];
    for py in 0..SIZE {
        for px in 0..SIZE {
            let mut hits = 0u32;
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = px as f32 + (sx as f32 + 0.5) / SS as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / SS as f32;
                    if shapes.iter().any(|s| covers(s, x, y)) {
                        hits += 1;
                    }
                }
            }
            let a = ((hits as f32 / (SS * SS) as f32) * 255.0).round() as u8;
            let i = ((py * SIZE + px) * 4) as usize;
            rgba[i] = 255;
            rgba[i + 1] = 255;
            rgba[i + 2] = 255;
            rgba[i + 3] = a;
        }
    }
    rgba
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 <= f32::EPSILON {
        return dist(p, a);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    dist(p, (a.0 + t * dx, a.1 + t * dy))
}

fn covers(shape: &Shape, x: f32, y: f32) -> bool {
    let p = (x, y);
    let half = STROKE * 0.5;
    match *shape {
        Shape::Line(pts) => pts
            .windows(2)
            .any(|w| dist_to_segment(p, w[0], w[1]) <= half),
        Shape::Rect(rx, ry, w, h, corner) => {
            let cx = rx + w * 0.5;
            let cy = ry + h * 0.5;
            let hx = (w * 0.5 - corner).max(0.0);
            let hy = (h * 0.5 - corner).max(0.0);
            let qx = (x - cx).abs() - hx;
            let qy = (y - cy).abs() - hy;
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            let inside = qx.max(qy).min(0.0);
            let sd = outside + inside - corner;
            sd.abs() <= half
        }
        Shape::Dot(c, r) => dist(p, c) <= r,
        Shape::Ellipse(c, rx, ry) => {
            // Sample the ellipse's edge as a polygon: exact enough at 24 px.
            let steps = 72;
            let mut prev = (c.0 + rx, c.1);
            for i in 1..=steps {
                let a = i as f32 * std::f32::consts::TAU / steps as f32;
                let next = (c.0 + rx * a.cos(), c.1 + ry * a.sin());
                if dist_to_segment(p, prev, next) <= half {
                    return true;
                }
                prev = next;
            }
            false
        }
        Shape::Arc(c, rx, ry, start, end) => {
            let steps = 96;
            let span = (end - start).to_radians();
            let first = start.to_radians();
            let mut prev = (c.0 + rx * first.cos(), c.1 + ry * first.sin());
            for i in 1..=steps {
                let a = first + span * (i as f32 / steps as f32);
                let next = (c.0 + rx * a.cos(), c.1 + ry * a.sin());
                if dist_to_segment(p, prev, next) <= half {
                    return true;
                }
                prev = next;
            }
            false
        }
        Shape::Spiral(c, r0, r1, turns) => {
            let steps = 200;
            let total = turns * std::f32::consts::TAU;
            let mut prev = (c.0 + r0, c.1);
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                let a = total * t;
                let r = r0 + (r1 - r0) * t;
                let next = (c.0 + r * a.cos(), c.1 + r * a.sin());
                if dist_to_segment(p, prev, next) <= half {
                    return true;
                }
                prev = next;
            }
            false
        }
        Shape::Star(c, outer, inner, points, rot) => {
            let mut pts = Vec::new();
            for i in 0..(points * 2) {
                let r = if i % 2 == 0 { outer } else { inner };
                let a = rot.to_radians() + i as f32 * std::f32::consts::PI / points as f32;
                pts.push((c.0 + r * a.cos(), c.1 + r * a.sin()));
            }
            pts.push(pts[0]);
            pts.windows(2)
                .any(|w| dist_to_segment(p, w[0], w[1]) <= half)
        }
        Shape::StarFilled(c, outer, inner, points, rot) => {
            let mut pts = Vec::new();
            for i in 0..(points * 2) {
                let r = if i % 2 == 0 { outer } else { inner };
                let a = rot.to_radians() + i as f32 * std::f32::consts::PI / points as f32;
                pts.push((c.0 + r * a.cos(), c.1 + r * a.sin()));
            }
            // Even-odd ray cast: count how many edges a ray to the right crosses.
            let mut crossings = 0;
            for i in 0..pts.len() {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                if (a.1 > y) != (b.1 > y) {
                    let x_at = a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0);
                    if x < x_at {
                        crossings += 1;
                    }
                }
            }
            crossings % 2 == 1
        }
    }
}
