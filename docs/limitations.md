# Known limitations

This file is the canonical, unflattering list of what Solis does **not** do. Each application also
shows a *Help → Known Limitations* window built from the same facts. Nothing here is a roadmap
promise; it is a description of the current commit.

## Across the whole suite

| Area | Limitation |
|---|---|
| **Adobe parity** | No percentage, benchmark or parity score is claimed. Solis is an independent implementation with its own document models. |
| **File formats** | Native projects are JSON. There is **no** `.psd` round-trip for text layers, layer styles or smart objects; **no** `.ai`/`.svg` **import** in Vector (export only); **no** `.indd`, `.aep`, `.prproj`, `.xd` or `.fla` reading. |
| **Color management** | sRGB, CIE XYZ/Lab and a CMYK *separation* exist in `solis-color`, but ICC profiles are not applied and there is no soft-proofing. Wide-gamut and print-accurate workflows are out of scope for now. |
| **Bit depth** | The raster pipeline is 8-bit RGBA per channel (f32 during math). EXR/HDR can be *decoded*, but editing and export are 8-bit. |
| **Video** | There is no built-in H.264/HEVC decoder. Video work uses a local FFmpeg binary (`SOLIS_FFMPEG_DIR`, then `PATH`). If it is missing the app says so and still-image/audio work continues. |
| **Window system** | One window per application. The shell uses left/right/top/bottom panels, not a dockable multi-document workspace. |
| **Plugins** | `wasmi` sandbox with ABI v1. Canvas has a plugin manager; the other apps do not expose plugins yet. A plugin is a filter/automation, not a UI extension. |
| **Undo history** | Byte-budgeted and in memory; it is not persisted across restarts. |
| **Autosave** | A JSON recovery journal, not a crash-consistent database. Recovery happens at next launch. |
| **Accessibility** | No screen-reader support and no UI scaling beyond the OS DPI. |
| **Localisation** | English only. |

## Solis Canvas

- No smart objects, no layer styles (drop shadow, bevel, glow), no 3D.
- Text layers keep live type inside Solis, but PSD export flattens them to pixels.
- PSD export is 8-bit RGB(A), uncompressed, without layer effects or smart objects.
- Brushes are procedural dabs; there are no pattern brushes, no brush-tip images and no pressure
  curves from a tablet (pointer pressure is used where the platform reports it).
- Selections are raster masks: there is no quick-select, magic-wand tolerance preview or
  refine-edge.
- Filters run on the CPU; very large documents on the full-image filters are slow (no GPU kernels).

## Solis Darkroom

- Catalog is a single JSON file, not a database; very large catalogs will load slowly.
- RAW demosaic is bilinear — not comparable to Adobe Camera Raw's adaptive demosaicers.
- No DCP/ICC camera profiles; no soft proofing; no 16-bit export.
- Sharpening *detail/masking* and noise-reduction *detail* are stored but inert.
- No local adjustments, no AI masks, no HDR merge, panorama, stacking or super-resolution.
- No face/people recognition, no maps, no collections/smart collections.
- No Print, Book, Slideshow or Web modules.
- No XMP sidecar write-back; metadata is read-only and partial (no GPS, no maker notes).
- No undo/redo history stack for develop edits (sliders reset, but there is no step-back list).
- Proofs are downscaled to a long-edge budget, so 100 % view shows the proof, not full pixels.

## Solis Vector

- **No SVG, AI or EPS import.** SVG export exists; PDF export is vector.
- No pattern brushes, no symbols, no mesh gradients, no envelope warp, no 3D.
- PDF export flattens gradients to a solid average colour and has no transparency groups.
- Placed raster images are footprints only (linked, not embedded).
- Text on path bakes glyph outlines; editing the text afterwards requires re-applying it.
- Live shapes are a fixed set of 7; custom shape builders are not scriptable.
- Pathfinder booleans operate on flattened polygons, so results are not curve-exact.
- No plugins.

## Engine crates

- `solis-image`: 15 filters, 17-field adjustments, tiled/striped operations with cancellation; the
  tiling is cooperative, not preemptive.
- `solis-text`: shaping is `rustybuzz`; complex scripts depend on the fonts installed on the
  machine. There is no font fallback chain beyond what `fontdb` reports.
- `solis-media`: timeline and compositor are implemented; there is no NLE application on top of
  them yet. Export to a video file requires FFmpeg.
- `solis-audio`: WAV encode and Symphonia decode; no real-time ASIO/WASAPI exclusive mode.
- `solis-pdf`: editing via `lopdf`, rasterization via `hayro`, text extraction is heuristic.
- `solis-plugin`: ABI v1 is filter/automation only; no WASI, no filesystem, no network, no clock.
