# Solis Darkroom

A non-destructive photo catalog and RAW developer for Windows/macOS/Linux, built on
the shared `solis-*` crates and `eframe`/`egui` 0.38. Think of it as a Lightroom
Classic alternative that is honest about its scope: the workflow is real, the edit
stack is real, and everything it cannot do is listed below rather than hidden.

## What it does

**Catalog / library**
- Persistent JSON catalog (photos, per-photo develop settings, ratings, flags,
  colour labels, keywords, virtual copies). Atomic writes; the catalog is also
  flushed automatically after edits settle.
- Recursive folder import and drag-and-drop onto the window, on a background
  scanner thread. Supported: PNG, JPEG, TIFF, and camera RAW via `solis-image`
  (DNG, CR2, NEF, ARW, RAF, ORF, RW2).
- Grid and single-column filmstrip views, search by name/keyword/camera, filters
  for rating, flag, colour label, virtual copies, RAW-only and missing files.
- Star ratings (0–5), picks/rejects, colour labels, keywords, multi-selection
  (click / Ctrl+click / Shift+click / Shift+arrow), virtual copies, remove from
  catalog, and a missing-file check.

**Develop module (non-destructive)**
- Basic: exposure, contrast, highlights, shadows, whites, blacks, temperature,
  tint, vibrance, saturation, clarity, dehaze, hue.
- Tone curve editor (free-form points, endpoints fixed in x).
- Split toning (shadow/highlight hue + saturation + balance) and 8-band HSL.
- Sharpening (amount + radius), luminance noise reduction (median / median+blur),
  lens vignette and film grain.
- Crop with 8 aspect presets plus free crop, drag handles, rule-of-thirds overlay,
  straighten, and reset.
- 9 built-in presets (Punchy, Matte, B&W, Portrait warm, Landscape, Golden hour,
  Cool night, High key, Square crop) and user presets saved as JSON files.
- Copy/paste develop settings, sync to the selection, reset, before/after/split
  view, fit/100%/zoom, pan.

**Rendering pipeline**
- Original files are decoded on a background worker thread into downscaled proofs
  (configurable long edge, default 1600 px) with the develop stack applied.
- Bounded LRU proof cache with a byte budget (configurable in Preferences); cache
  keys hash the serialised develop settings, so moving a slider invalidates the
  proof automatically.
- Thumbnails are built from the same worker and uploaded on demand; a bounded
  texture bank keeps GPU memory in check.
- Histogram (R/G/B/luminance) computed from the current proof.

**Export**
- Background batch export of the selection or all visible photos to JPEG, PNG or
  TIFF, with JPEG quality, optional long-edge limit, filename pattern tokens
  (`{name}`, `{index}`, `{rating}`), overwrite or auto-numbering, and cancel.

**Interface**
- `AppShell` menu bar (File/Edit/View + Catalog/Photo/Darkroom/Help), keyboard
  shortcuts, an offline user guide, a shortcut reference, and a status bar with
  selection counts, cache state and job progress.
- Lightroom-style keys: 0–5 ratings, P pick, X reject, 6 cycle label, `\`
  before/after, C crop, arrows to navigate (Shift to extend).

## Known limitations

These are real gaps in this build, not placeholders for hidden features.

- **RAW demosaicing is bilinear.** It works and is fast, but it is not a
  camera-tuned or adaptive demosaic, so fine detail and colour moiré on RAW files
  are worse than a dedicated converter. RAW decoding happens in linear space and
  the result is converted to sRGB; there is no camera-specific colour matrix
  (DCP/ICC) or lens correction profile.
- **No colour management beyond sRGB.** No ICC profile embedding or conversion,
  no CMYK, no soft proofing, no wide-gamut working space. Export is 8-bit per
  channel; no 16-bit TIFF.
- **Detail and Masking sliders in Sharpening are stored but not applied.** The
  engine applies amount + radius only. Noise reduction is a median filter (with a
  blur pass at high strengths), not a learned/GPU denoiser; noise detail is stored
  but inert.
- **Straighten clamps at the image edges.** Rotating crops inward and fills no
  pixels, so large angles lose corners rather than extending the frame.
- **No local adjustments.** No graduated/radial filters, brushes, range masks,
  sky/people masking, or AI subject selection.
- **No HDR merge, panorama, focus stacking, or super resolution.**
- **No face/people recognition**, no keyword hierarchies, no collections or smart
  collections (use the filter bar instead).
- **No Print, Book, Slideshow or Web modules.**
- **No cloud sync, shared catalogs, mobile apps, plugins/SDK, or XMP sidecars.**
  Ratings, labels and keywords live in the catalog JSON only; they are not written
  back into JPEG/RAW metadata.
- **EXIF is partial**: camera, lens, exposure time, aperture, focal length, ISO,
  capture date, orientation and dimensions where the file exposes them. GPS and
  maker notes are not parsed.
- **Proofs are downscaled** (long edge budget). The canvas at 100% or beyond is
  interpolating the proof, not reading full-resolution pixels.
- **Crop overlay edits the crop rectangle in normalised image space**; it does not
  show a live re-rendered frame while dragging (the proof updates when the drag
  commits).
- **Single-window desktop app**; no undo/redo history stack in this build, and no
  catalog backup/rotation beyond atomic writes.

## Running

```powershell
$env:CARGO_TARGET_DIR="D:\freedom1\target-darkroom"
cargo run -p solis-darkroom
cargo test -p solis-darkroom
cargo build -p solis-darkroom --release
```

## Where things live

| Path | Purpose |
| --- | --- |
| `<config>/Solis Darkroom/catalog.json` | Default catalog |
| `<config>/Solis Darkroom/preferences.json` | Proof budget, layout, last catalog, export settings |
| `<config>/Solis Darkroom/presets/*.json` | User presets |

Use **Catalog ▸ Open catalog…** / **Save catalog as…** to keep catalogs anywhere.

## Source layout

Pure model modules carry the unit tests; UI modules only draw.

| Module | Role |
| --- | --- |
| `develop.rs` | Edit stack, crop maths, curve/HSL/split-toning/noise |
| `catalog.rs` | Catalog, photos, filters, sorting, persistence |
| `presets.rs` | Built-in presets, user preset store |
| `library.rs` | Extension tables, folder scanning, EXIF, RAW/raster loading, import worker |
| `preview.rs` | Proof keys, LRU cache, proof builder, preview worker |
| `export.rs` | Export settings, rendering, batch worker |
| `app.rs` | Application state: selection, navigation, copy/paste/sync, virtual copies |
| `help.rs` | Offline guide and limitations text |
| `ui.rs` | eframe entry, menus, shortcuts, status bar |
| `panels.rs` | Toolbar, filmstrip/grid, develop panel, canvas host |
| `canvas_view.rs` | Zoom/pan canvas, before/after/split, crop overlay |
| `dialogs.rs` | Export, Preferences, Save preset, Known limitations |
| `textures.rs` | GPU texture bank and histogram cache |
| `main.rs` | Native window bootstrap |
