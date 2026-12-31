# Solis brand marks

The Solis identity is one rounded-square mark used everywhere, with a two-letter
app tag in the corner. The core mark carries no letters and is used for the
launcher, the repo, the docs and anything that stands for the family as a whole.

![Solis brand marks](branding/sheet.png)

## Files

```
assets/branding/
├── solis.svg              # core mark, no letters (branding + launcher)
├── sheet.svg / sheet.png  # contact sheet of the whole family
├── icons/                 # SVG masters, one per application
│   ├── solis-canvas.svg
│   ├── solis-darkroom.svg
│   └── ...
└── png/
    ├── <app>.png          # 512 px raster (screenshots, docs)
    └── 256/<app>.png      # 256 px raster (window + taskbar icon)
```

The SVG masters use a `640 × 640` viewBox starting at `(270, 404)` and share one
gradient pair (`w` for the ring stroke, `a` for the inner glow), so they can be
inlined side by side without id collisions once the ids are rewritten — see
`sheet.svg` for a working example.

## Mark → application mapping

The tag is the first consonant-forward pair of the application name, not a plain
abbreviation. `Site` is `St` (not `Si`), `Wave` is `Wv`, `Canvas` is `Cv`.

| Icon file | Application | Tag | Replaces | Crate |
| --- | --- | --- | --- | --- |
| `solis.svg` | Solis (core brand) | — | — | workspace |
| `solis-canvas.svg` | Solis Canvas | `Cv` | Adobe Photoshop | `apps/solis-canvas` |
| `solis-darkroom.svg` | Solis Darkroom | `Dr` | Lightroom Classic | `apps/solis-darkroom` |
| `solis-vector.svg` | Solis Vector | `Ve` | Adobe Illustrator | `apps/solis-vector` |
| `solis-press.svg` | Solis Press | `Pr` | Adobe InDesign | `apps/solis-press` |
| `solis-bridge.svg` | Solis Bridge | `Br` | Adobe Bridge | `apps/solis-bridge` |
| `solis-motion.svg` | Solis Motion | `Mo` | Adobe Premiere Pro | `apps/solis-motion` |
| `solis-motion-graphics.svg` | Solis Motion Graphics | `Mg` | After Effects | `apps/solis-motion-graphics` |
| `solis-encode.svg` | Solis Encode | `En` | Media Encoder | `apps/solis-encode` |
| `solis-wave.svg` | Solis Wave | `Wv` | Adobe Audition | `apps/solis-wave` |
| `solis-animate.svg` | Solis Animate | `An` | Adobe Animate | `apps/solis-animate` |
| `solis-pdf.svg` | Solis PDF | `Pd` | Acrobat Pro | `apps/solis-pdf` |
| `solis-xd.svg` | Solis XD | `Xd` | Adobe XD | `apps/solis-xd` |
| `solis-puppet.svg` | Solis Puppet | `Pu` | Character Animator | `apps/solis-puppet` |
| `solis-site.svg` | Solis Site | `St` | Dreamweaver | `apps/solis-site` |

The mapping is asserted in code (`crates/solis-ui/src/branding.rs`), so a swapped
or missing icon fails `cargo test -p solis-ui`.

## Using the marks in an application

Marks are compiled into every binary at build time — no runtime file lookups, no
network, nothing to install.

```rust
use solis_ui::branding;

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Solis Vector")
        .with_app_id("org.solis.vector");

    // Native window / taskbar icon (256 px, decoded from the embedded PNG).
    if let Some(icon) = branding::window_icon("vector") {
        viewport = viewport.with_icon(icon);
    }

    // The shell shows the mark in the status bar and in Help ▸ About /
    // Help ▸ Solis family.
    let shell = solis_ui::AppShell::new("Vector", env!("CARGO_PKG_VERSION"))
        .with_brand("vector");

    # let _ = (viewport, shell);
    # unreachable!()
}
```

Other helpers:

| Function | Purpose |
| --- | --- |
| `branding::svg_for(id)` | `&'static [u8]` SVG master; unknown ids fall back to the core mark |
| `branding::mark(id)` / `mark_by_name(name)` | `AppMark { id, name, initials, svg, png }` |
| `branding::window_icon(id)` | `egui::IconData` for `ViewportBuilder::with_icon` |
| `branding::texture(ctx, id)` | cached `egui::TextureHandle` for drawing the mark inside the UI |
| `branding::SOLIS_SVG` / `SOLIS_PNG` | the core mark as bytes |

## Colour

| Token | Hex | Use |
| --- | --- | --- |
| Background | `#0E0F11` | icon tile, app chrome |
| Highlight | `#F59E0B` | inner glow (55% → 0%) |
| Warm gradient | `#FFD166` → `#F05A1A` → `#A2553C` | the ring stroke, offset `.25 / .55 / 1` |
| Lettering | `#F5EDE6` | the two-letter app tag |
| Accent dot | `#FFCB5C` | the centre node of the mark |

The UI theme in `crates/solis-ui/src/theme.rs` uses these values as its accent
family so the in-app chrome and the icons read as one system.

## Regenerating the raster output

The PNGs are checked in, so nothing needs a rasteriser to build. To regenerate
them from the SVG masters (any headless browser works; this is the exact command
used here):

```powershell
$chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe"
Get-ChildItem assets\branding\icons\*.svg | ForEach-Object {
    $uri = ([uri]("file:///" + $_.FullName.Replace('\','/'))).AbsoluteUri
    & $chrome --headless --disable-gpu --hide-scrollbars `
        --window-size=256,256 --screenshot="assets\branding\png\256\$($_.BaseName).png" $uri
}
```

Use `--force-device-scale-factor=2` for a 512 px render into `assets/branding/png/`.

## Rules

- Never restyle an app icon's ring or gradient — the ring is the family constant.
- Never give the core mark letters; the letters are what identify a single app.
- Never invent a tag: the app's tag lives in `APP_MARKS` and in the SVG itself.
- The mark is a brand asset, not a UI glyph. Do not use it as a toolbar icon.
