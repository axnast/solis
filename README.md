<div align="center">

# ✦ SOLIS

### The offline creative suite, forged in pure Rust.

**One design language. One engine. Zero accounts. Zero telemetry. Zero network.**

[![Rust](https://img.shields.io/badge/Rust-1.85%2B-000000?style=for-the-badge&logo=rust&logoColor=white)](https://www.rust-lang.org)
[![License](https://img.shields.io/badge/License-MIT-22c55e?style=for-the-badge)](LICENSE)
[![Offline](https://img.shields.io/badge/Network-None-ef4444?style=for-the-badge)](#-offline-by-construction)
[![Status](https://img.shields.io/badge/Status-Alpha-f59e0b?style=for-the-badge)](#-honest-status)

[Architecture](#-architecture) · [Crates](#-the-ten-engines) · [Apps](#-applications) · [Build](#-build-from-source) · [Status](#-honest-status) · [Roadmap](#-roadmap)

</div>

---

> **Solis** is a modular creative ecosystem — a family of professional applications that share one
> color engine, one geometry kernel, one typography stack, one compositor, one audio engine, one PDF
> engine, one UI shell and one sandboxed plugin runtime. Everything is written in Rust, runs entirely
> on your machine, and is designed from the ground up for **bounded memory, predictable CPU use and
> small installs**.

This repository is under active construction. Read [Honest Status](#-honest-status) before you rely
on anything here — we would rather tell you exactly what works than pretend.

---

## ✦ Why Solis

| | |
|---|---|
| **🛡 Offline by construction** | No login, no license server, no telemetry, no crash uploads, no update pings. The binaries contain no HTTP client. Your files never leave the machine. |
| **🧩 One engine, many apps** | A brush stroke in Canvas, a shape in Vector and a title in Motion all travel through the same `solis-geom`, `solis-color` and `solis-image` kernels. Behavior is consistent by design, not by convention. |
| **🪶 Light by design** | No Electron. No Chromium. No web runtime. The UI is immediate-mode `egui` on a plain OpenGL surface. Dependencies are pure Rust wherever a pure-Rust crate exists. |
| **📐 Bounded resources** | Image operations run in stripes and tiles with cancellation tokens. Plugins run under an instruction-fuel budget and a memory cap. Undo history is byte-budgeted. Autosave is a journal, not a copy of your disk. |
| **🔌 Sandboxed plugins** | WebAssembly plugins run inside the pure-Rust `wasmi` interpreter with **no WASI imports** — no filesystem, no network, no clock — unless the host explicitly grants a capability. |
| **🧾 Open formats first** | PNG, JPEG, TIFF, WebP, GIF, BMP, TGA, QOI, EXR, HDR, PNM, ICO; WAV, FLAC, MP3, OGG, AAC; PSD import/export; PDF read/write/rasterize; SRT subtitles; `.cube` 3D LUTs. Native projects are plain JSON. |

---

## ✦ Architecture

```
                         ┌──────────────────────────────────────────────┐
                         │              SOLIS APPLICATIONS              │
                         │  Canvas · Darkroom · Vector · Press · …      │
                         └───────────────────────┬──────────────────────┘
                                                 │
              ┌──────────────────────────────────┼──────────────────────────────────┐
              │                                  │                                  │
      ┌───────▼────────┐                ┌────────▼────────┐                ┌────────▼────────┐
      │   solis-ui     │                │  solis-plugin   │                │   solis-core    │
      │ shell · theme  │                │ wasmi sandbox   │                │ undo · autosave │
      │ canvas · curves│                │ manifests · ABI │                │ jobs · settings │
      └───────┬────────┘                └────────┬────────┘                └────────┬────────┘
              │                                  │                                  │
   ┌──────────┼──────────┬───────────┬───────────┼───────────┬───────────┐          │
   │          │          │           │           │           │           │          │
┌──▼───┐ ┌───▼───┐ ┌────▼────┐ ┌────▼────┐ ┌────▼────┐ ┌────▼────┐ ┌────▼────┐     │
│image │ │ color │ │  geom   │ │  text   │ │  media  │ │  audio  │ │   pdf   │◄────┘
│raster│ │ sRGB  │ │ paths   │ │ shaping │ │timeline │ │  PCM    │ │ lopdf   │
│filters│ │ LUTs │ │ strokes │ │ ab_glyph│ │compositor│ │ effects │ │ hayro   │
└──────┘ └───────┘ └─────────┘ └─────────┘ └─────────┘ └─────────┘ └─────────┘
```

**10 library crates · 15 engine modules in the image kernel alone · one shared UI shell.**

---

## ✦ The Ten Engines

| Crate | What it does | Lines | Tests |
|---|---|---:|---:|
| **`solis-core`** | Foundation: typed errors, byte-budgeted undo history, cancellation/progress tokens, settings, recovery journals, shortcut maps, timecode units, recent files. | 777 | 11 ✅ |
| **`solis-color`** | sRGB transfer functions, CIE XYZ/Lab, CMYK separation, 19 blend modes, 3D LUT interpolation. Dependency-free. | 748 | 12 ✅ |
| **`solis-geom`** | Affine transforms, Bézier math, path model, flattening, strokes with joins/caps/dashing, boolean operations, polygon winding. | 911 | 13 ✅ |
| **`solis-image`** | The raster kernel: surfaces, tiling, selections, brushes, 15 filters, 17-field adjustments, paint/gradient rasterizer, RAW development, EXR/HDR, EXIF, **PSD import/export**. | 3,259 | 45 ✅ |
| **`solis-text`** | System font discovery (`fontdb`), OpenType shaping (`rustybuzz`), line breaking, alignment, glyph rasterization (`ab_glyph`), text-to-path. | 772 | 7 ✅ |
| **`solis-ui`** | Shared shell: menus, status bar, shortcuts, offline help, theme switching, zoomable canvas with overlays, histogram, curve editor, color picker, timeline strip, project host, embedded brand marks and **embedded toolbar icon atlas**. | 2,212 | 31 ✅ |
| **`solis-media`** | Non-destructive timeline (tracks, clips, transitions, keyframes, markers), compositor, PNG-sequence render, optional FFmpeg bridge, proxies, SRT subtitles. | 1,571 | 26 ✅ |
| **`solis-audio`** | f32 de-interleaved buffers, Symphonia decode, WAV encode, effects, multitrack mixer, resampling/pitch/time-stretch, spectrum analysis, playback. | 1,398 | 19 ✅ |
| **`solis-pdf`** | PDF reading/editing via `lopdf` (merge, extract, rotate, delete, optimize, metadata), rasterization via `hayro`, text extraction/search, content builder, vector path output. | 817 | 6 ✅ |
| **`solis-plugin`** | Sandboxed WebAssembly plugins: manifest + capabilities, `wasmi` host, fuel budget, memory cap, filter/automation ABI v1, install registry. | 650 | 6 ✅ |

**Total library code: ~13,100 lines · 169 tests passing, 0 failing** (unit tests plus the audio
mixer and video pipeline end-to-end tests, which are the only consumers of those two crates today).

---

## ✦ Applications

Solis apps are built on the shared shell (`solis-ui`) and the engines above. Each app is a real
program with its own document model, undo/redo, autosave and offline user guide.

| Application | Role | Status |
|---|---|---|
| **Solis Canvas** | Layered raster image editor (Photoshop-class) | ✅ **Working** — layered document, 21 tools, 19 blend modes, masks/groups/clipping, adjustment layers, selections, 15 filters, PSD import/export, RAW develop, plugin manager, autosave. **52 tests passing** (incl. end-to-end headless UI + file I/O tests); release binary builds. |
| **Solis Darkroom** | RAW photo development (Lightroom-class) | ✅ **Working** — persistent catalog, non-destructive develop stack (basic/curve/split-tone/HSL/detail/crop), presets, batch export, bounded proof cache, before/after view. **115 tests passing** (incl. end-to-end headless UI + catalog-on-disk tests). |
| **Solis Vector** | Vector illustration (Illustrator-class) | ✅ **Working** — Bézier document model, 7 live shapes, Pathfinder booleans, outline stroke, 8 vector brushes, pen/anchor editing, text on path, SVG + vector PDF + raster export. **89 tests passing** (incl. end-to-end headless UI + export tests); release binary builds. |
| **Solis Motion** | Non-linear video editor (Premiere-class) | ⏳ **Not started** — the `solis-media` timeline, compositor and FFmpeg bridge exist as tested library code, but no Motion application exists yet. |
| **Solis Press** | Page layout (InDesign-class) | ⏳ Planned |
| **Solis Bridge** | Asset browser (Bridge-class) | ⏳ Planned |
| **Solis Wave** | Audio workstation (Audition-class) | ⏳ Planned |
| **Solis Encode** | Media encoder (Media Encoder-class) | ⏳ Planned |
| **Solis Motion Graphics** | Compositing & motion graphics (After Effects-class) | ⏳ Planned |
| **Solis PDF** | PDF editor (Acrobat-class) | ⏳ Planned |
| **Solis XD** | Interface design (XD-class) | ⏳ Planned |
| **Solis Puppet** | Character animation (Character Animator-class) | ⏳ Planned |
| **Solis Site** | Web design (Dreamweaver-class) | ⏳ Planned |
| **Solis Animate** | 2D animation (Animate-class) | ⏳ Planned |

Each shipped app carries its own brand mark. The core mark (no letters) is used for the family and
the launcher; the lettered marks identify individual applications. See
**[docs/branding.md](docs/branding.md)** for the full mapping (`Cv` Canvas, `Dr` Darkroom, `Ve`
Vector, `Pr` Press, `Br` Bridge, `Mo` Motion, `Mg` Motion Graphics, `En` Encode, `Wv` Wave, `An`
Animate, `Pd` PDF, `Xd` XD, `Pu` Puppet, `St` Site).

<p align="center"><img src="assets/branding/sheet.png" width="620" alt="The Solis mark family"></p>

> The engine crates are not placeholders: they are complete, tested implementations of the hard
> parts (imaging, color, typography, timeline compositing, audio, PDF, plugin sandbox). The
> applications are the layer being built on top of them, one at a time, each with real features.

---

## ✦ What Works Today

Everything below is implemented **and covered by passing tests** in the ten library crates:

### 🖼 Image kernel (`solis-image`)
- **Formats**: PNG, JPEG, TIFF, WebP, GIF, BMP, TGA, QOI, PNM, ICO, OpenEXR, Radiance HDR, plus a
  zlib-compressed native `.simg` container.
- **Camera RAW**: DNG, CR2, NEF, ARW, RAF, ORF, RW2, PEF, SRW via `rawloader`, with bilinear
  demosaic, as-shot white balance, black/white levels and a filmic shoulder.
- **Adjustments** (17 parameters): exposure, contrast, saturation, brightness, temperature, tint,
  highlights, shadows, vibrance, clarity, hue, dehaze, sharpen, blur, vignette, grain, pixelate.
- **Filters** (15): Gaussian blur, box blur, sharpen, unsharp mask, emboss, Sobel edges, noise,
  pixelate, posterize, threshold, median, invert, grayscale, sepia, vignette.
- **Painting**: procedural brushes (round, square, diamond, calligraphy, airbrush, splatter),
  hardness/flow/spacing/scatter/jitter, eraser, clone, healing; anti-aliased path fill & stroke;
  linear and radial gradients; selection-clipped painting.
- **Selections**: rectangle, ellipse, polygon, magic wand, grow, feather, invert, union, subtract,
  intersect.
- **Compositing**: 19 blend modes, layer masks, clipping, adjustment layers, groups.
- **PSD**: layered import (names, offsets, opacity, visibility, blend modes) and layered export.
- **EXIF**: orientation, camera, lens, exposure, GPS, full tag dump.

### 🎨 Color (`solis-color`)
- Exact sRGB transfer functions, linear RGB, CIE XYZ, Lab, HSV, HSL.
- 19 separable blend modes with correct Porter-Duff compositing.
- `.cube` 3D LUT loading and trilinear interpolation.
- CMYK separation model.

### 📐 Geometry (`solis-geom`)
- Paths with line/cubic verbs, sub-paths, fill rules (non-zero, even-odd).
- Flattening, bounds, area, containment, winding number.
- Stroke outlines with joins, caps, miter limit and dashing.
- Affine transforms (scale, rotate, skew, compose, invert).

### ✍ Typography (`solis-text`)
- Local system font discovery — no bundled proprietary fonts, no downloads.
- OpenType shaping with ligatures and kerning; multi-line wrapping, alignment, tracking,
  underline/strikethrough, baseline shift.
- Glyph rasterization into coverage masks; text-to-path outline extraction.

### 🎬 Media (`solis-media`)
- Timeline model: video/audio/title/adjustment tracks, clips, transitions (dissolve, wipes, slides,
  dip-to-black), keyframes, markers, nested sequences, snapping, split, ripple delete.
- Compositor: transform, opacity, fit/letterbox, LUT application, procedural generators (color
  bars, countdown, gradient, checkerboard).
- Export: PNG sequence in pure Rust; MP4/MOV via **optional** FFmpeg detected at runtime.
- Proxies and SRT subtitles.

### 🔊 Audio (`solis-audio`)
- WAV/FLAC/MP3/OGG/AAC decoding via Symphonia; WAV encoding via `hound`.
- Effects, multitrack mixer, resampling, pitch shift, time stretch, FFT magnitude spectrum,
  waveform peaks, playback and recording through `cpal`.

### 📄 PDF (`solis-pdf`)
- Load, merge, extract pages, delete pages, rotate, optimize, set metadata.
- Rasterize pages to surfaces (`hayro`).
- Extract and search text.
- Build new PDFs from text, images and vector content.

### 🔌 Plugins (`solis-plugin`)
- `plugin.json` manifest with parameters and capability flags.
- WebAssembly filter & automation ABI v1 (`solis_alloc`, `solis_filter`, `solis_free`).
- Fuel budget (default 2 billion instructions), 64 MiB memory cap, no WASI imports.
- Registry with install/enable/disable and per-app roots.

---

## ✦ Offline by Construction

Solis makes a hard promise: **nothing you do in a Solis app is ever sent anywhere.**

- No HTTP client in any crate. No analytics. No crash reporter. No license check.
- Fonts come from your operating system, never from a CDN.
- Help is embedded in each binary and opened from **Help → User Guide** (F2).
- FFmpeg, when used for video, is a **local binary** you already have; if it is absent, the
  application says so in plain language and still-image / audio workflows keep working.
- Project files are human-readable JSON. Recovery journals live under your local app-data folder
  and are deleted on a clean save.

---

## ✦ Build from Source

**Prerequisites:** Rust 1.85 or newer (`rustup` toolchain stable), a C linker, and on Linux the
usual X11/Wayland + OpenGL development packages for `eframe`.

```bash
git clone https://github.com/axnast/solis.git
cd solis

# Everything that exists: engines, the three apps, and their tests.
cargo test --workspace

# Release binaries for every shipped app.
cargo build --release -p solis-canvas -p solis-darkroom -p solis-vector
```

`cargo test --workspace` currently reports **432 tests passing, 0 failing** across 27 test binaries.

Binaries land in `target/release/`:

| Binary | Size (release, stripped) |
|---|---|
| `solis-canvas.exe` | 12.81 MB |
| `solis-vector.exe` | 10.83 MB |
| `solis-darkroom.exe` | 10.64 MB |

### Optional: video encoding

Solis detects FFmpeg automatically:

```powershell
# Windows (PowerShell)
$env:SOLIS_FFMPEG_DIR = "C:\ffmpeg\bin"
```

```bash
# macOS / Linux
export SOLIS_FFMPEG_DIR=/usr/local/bin
```

If FFmpeg is not found, everything except video decode/encode keeps working.

---

## ✦ Repository Layout

```
solis/
├── Cargo.toml                  # workspace: 10 crates + apps
├── assets/
│   └── branding/               # core mark, per-app icons, contact sheet
├── crates/
│   ├── solis-core/             # foundation: undo, autosave, jobs, settings, shortcuts
│   ├── solis-color/            # color spaces, blend modes, LUTs, CMYK
│   ├── solis-geom/             # 2D geometry, paths, strokes, booleans
│   ├── solis-image/            # raster kernel, filters, RAW, PSD, paint
│   ├── solis-text/             # font discovery, shaping, layout, rasterization
│   ├── solis-ui/               # shared egui shell, theme, canvas, editors, branding
│   ├── solis-media/            # timeline, compositor, export, FFmpeg bridge
│   ├── solis-audio/            # PCM buffers, effects, mixer, analysis, playback
│   ├── solis-pdf/              # PDF edit/render/build/text
│   └── solis-plugin/           # wasmi sandbox, manifest, registry
├── apps/
│   ├── solis-canvas/           # layered image editor
│   ├── solis-darkroom/         # RAW catalog + developer
│   └── solis-vector/           # Bézier illustration editor
├── docs/
│   └── branding.md             # mark ↔ app mapping and usage
└── tools/
    └── cargosearch.ps1         # helper: look up crate versions
```

---

## ✦ Honest Status

We publish what is real and label what is not. As of this commit:

| Area | State |
|---|---|
| 10 engine crates | ✅ Implemented, **169 tests passing**, 0 failing |
| `apps/solis-canvas` | ⚠️ **Alpha** — layered editor with 21 tools, 19 blend modes, masks, adjustment layers, filters, PSD import/export. **52 tests passing**, including end-to-end headless UI tests. |
| `apps/solis-darkroom` | ⚠️ **Alpha** — catalog + non-destructive RAW developer, presets, batch export. **115 tests passing**, including end-to-end headless UI tests. |
| `apps/solis-vector` | ⚠️ **Alpha** — Bézier illustration, live shapes, Pathfinder, text on path, SVG/PDF/raster export. **89 tests passing**, including end-to-end headless UI tests. |
| `solis-media` / `solis-audio` | ⚠️ Library-only: tested end-to-end (real H.264 MP4 verified by ffprobe, real WAV that decodes back), but **no application uses them yet**. |
| **Whole workspace** | ✅ **432 tests passing, 0 failing** across 27 test binaries |
| Other 12 applications | ⏳ Not started. No `apps/` directory exists for them yet. |
| Adobe parity claims | ❌ **None are made.** No benchmark or feature-parity percentage is asserted. |
| Benchmarks | ⚠️ Only the idle/resource figures below are measured. No throughput or load benchmark exists yet. |
| CI | ✅ `.github/workflows/ci.yml` builds and tests on Linux, Windows and macOS; `cargo fmt --check` is gating. Clippy is advisory and still reports ~200 lints. |
| Release binaries / tags | ❌ None published yet. Build from source with `cargo build --release`. |
| License | ✅ MIT, `LICENSE` at the repo root. |

### What the tests do and do not prove

Each app has three layers of tests:

1. **Engine unit tests** — the library crates (image kernel, geometry, color, etc.).
2. **App-level unit tests** — document models, undo, project formats.
3. **End-to-end headless UI tests** — these construct the real `eframe::App` against a bare
   `egui::Context` and drive `frame_ui` through `egui::Context::run_ui` with synthetic pointer
   events. They assert that a synthetic click paints pixels (Canvas), that a drag creates a
   Bézier object and undo removes it (Vector), and that a PNG on disk survives import →
   develop → export (Darkroom).

What they do **not** prove: that the visual layout is usable, that every dialog is reachable with a
mouse, or that performance under load is acceptable. No human visual review or usability test has
been done on these builds. Treat the apps as alpha software.

#### A real defect the tests missed

The first screenshot taken of a running build (Windows, default DPI) showed **every tool button as
an empty box**: the toolbar drew Unicode dingbats (`✥`, `◯`, `✒` …) that are not in any font egui
bundles. Every engine and headless test still passed, because none of them looks at what a glyph
actually renders as. It was fixed by replacing the font glyphs with an embedded 24×24 PNG icon
atlas generated by `cargo run -p xtask -- icons`, and it is now guarded by two tests:

- `crates/solis-ui/src/icons.rs` asserts every embedded icon decodes at the right size, has
  visible pixels, is not a solid block, and that the `TextureHandle` is retained (caching only the
  `TextureId` frees the texture immediately, which brought the boxes straight back).
- `crates/solis-ui/tests/font_coverage.rs` scans every UI string literal in all three apps and
  asks egui's **proportional** font whether it can draw each non-ASCII character. The first run
  of that scan found six more tofu characters (`▸`, `●`, `○`, `→`, `⚠`, `★`) that a
  monospace-only check would have missed — the monospace face has them, the proportional face
  does not.

Lesson recorded for the remaining apps: a green test suite is not a screenshot.

### Measured numbers

Every figure below was measured on this machine, not estimated. Reproduce them with the commands
given.

**Machine:** Windows 11, 12 logical cores, 15.3 GB RAM, Rust 1.99.0, `opt-level=2`, thin LTO,
`strip=true`, `panic=abort`.

| Measurement | Canvas | Vector | Darkroom |
|---|---:|---:|---:|
| Release binary on disk | 12.81 MB | 10.83 MB | 10.64 MB |
| Resident set, freshly opened, idle | 111.2 MB | 108.1 MB | 83.1 MB |
| Private (committed) bytes, idle | 119 MB | 104 MB | — |
| Idle CPU, 4×8 s windows after a 20 s warm-up | **0.000 %** | 0.004 % | **0.000 %** |
| Threads at idle | 15 | 11 | 16 |
| Unit + end-to-end tests | 52 | 89 | 115 |

Idle CPU is the sum of `TotalProcessorTime` deltas divided by the window and the core count. All
three apps repaint on demand only (a gesture, a background job, or a notice that has to expire), so
a window left open costs nothing — that is the point of the immediate-mode shell being demand
driven rather than running a fixed 60 Hz loop.

```powershell
# Binary size
Get-ChildItem target\release\solis-*.exe | Select-Object Name, Length

# Idle CPU and RSS (same method as the table)
$p = Start-Process target\release\solis-vector.exe -PassThru
Start-Sleep 20
$proc = Get-Process -Id $p.Id
$c1 = $proc.TotalProcessorTime.TotalMilliseconds
Start-Sleep 8
$proc.Refresh()
[math]::Round(($proc.TotalProcessorTime.TotalMilliseconds - $c1) / 8000 * 100 / [Environment]::ProcessorCount, 3)
[math]::Round($proc.WorkingSet64 / 1MB, 1)
Stop-Process -Id $p.Id
```

> RSS is dominated by the GL drivers and by decoding the embedded 256 px brand icons once; the
> document-independent baseline is roughly 80–110 MB. It does not grow while the app sits idle.
> No application has been profiled under load yet, so no throughput numbers are claimed.

**Known limitations of the engines** (kept deliberately honest):
- RAW demosaic is bilinear — not a match for Adobe Camera Raw's advanced demosaicers.
- PSD export is 8-bit RGB(A), uncompressed, without layer effects or smart objects.
- No PSD text layers and no OCR.
- Color management covers sRGB/XYZ/Lab/CMYK separation; ICC profile *application* is not yet
  implemented, so wide-gamut workflows are not color-accurate.
- The egui shell uses left/right/top/bottom panels rather than a dockable multi-window system.

**Known limitations of the applications** (each app also lists these in Help → Known Limitations):
- Vector: no SVG/AI/EPS **import** (export only), no pattern/symbol brushes, no mesh gradients,
  no envelope warp or 3D, PDF export flattens gradients to a solid average colour.
- Canvas: no smart objects, no layer styles, no 3D; text layers keep live type but PSD round-trip
  flattens them.
- Darkroom: catalog is a single JSON file rather than a database; no face recognition, no maps, no
  publish services (by design — they need a network).

---

## ✦ Roadmap

Ranked by value to a working creative workflow:

1. **Finish Solis Canvas UI** — menus, tool options, layers panel, brush engine wiring, filters,
   adjustment layers, text, export, offline help. *(Highest priority — completes the first app.)*
2. **Land Solis Motion** — timeline UI, monitor, export dialog, project persistence.
3. **Solis Darkroom** — RAW browser, develop module (tone, HSL, detail), batch export, presets.
4. **Solis Vector** — Bézier editing, boolean ops, strokes/gradients, SVG import/export.
5. **Solis Wave** — waveform editing, multitrack mixer UI, spectral view, effects rack.
6. **Solis PDF** — page thumbnails, merge/split/rotate, text search, annotation.
7. **Solis Press** — master pages, text frames, linked images, PDF export.
8. **Solis Bridge** — folder browsing, metadata filtering, thumbnails, batch rename.
9. **Solis Encode** — watch folders, export presets, queue, progress.
10. **Motion graphics, XD, Puppet, Site, Animate** — built on the same engines.
11. **Benchmarks, CI, release packaging, docs site.**
12. **ICC profile support and wider format coverage.**

---

## ✦ Plugin SDK in 30 Seconds

A Solis plugin is a small WebAssembly module plus a `plugin.json`:

```json
{
  "id": "org.example.invert",
  "name": "Invert",
  "version": "1.0.0",
  "wasm": "invert.wasm",
  "capabilities": ["image_filter"],
  "params": [{ "name": "amount", "label": "Amount", "min": 0, "max": 1, "default": 1 }]
}
```

The module exports `solis_alloc`, `solis_filter`, and optionally `solis_free`. The host copies the
RGBA buffer into the plugin's memory, calls the filter under a fuel budget, and copies the result
back. The plugin never touches the filesystem, the network, or host memory.

---

## ✦ License

Solis is released under the **MIT License**. See [`LICENSE`](LICENSE).

---

<div align="center">

**Solis** — *made for people who want their tools to get out of the way.*

*If it is not tested, it is not claimed.*

</div>
