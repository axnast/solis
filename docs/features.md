# Feature matrix

Every cell below is a statement about the **current commit**. A ✅ means the feature exists and is
covered by at least one test; a ⚠️ means it exists but is partial (see
[limitations.md](limitations.md)); a ❌ means it does not exist. Nothing is marked ✅ because it is
"planned".

The right-hand columns are the Adobe applications Solis is an alternative to. They are listed for
orientation only — **no parity percentage is claimed anywhere in this project.**

## Application status

| Application | Replaces | State | Tests | Binary |
|---|---|---:|---:|---:|
| **Solis Canvas** | Photoshop | ✅ Working | 28 | 12.81 MB |
| **Solis Vector** | Illustrator | ✅ Working | 76 | 10.83 MB |
| **Solis Darkroom** | Lightroom Classic | ✅ Working | 106 | 10.64 MB |
| Solis Motion | Premiere Pro | ⏳ Not started | — | — |
| Solis Motion Graphics | After Effects | ⏳ Not started | — | — |
| Solis Press | InDesign | ⏳ Not started | — | — |
| Solis Bridge | Bridge | ⏳ Not started | — | — |
| Solis Encode | Media Encoder | ⏳ Not started | — | — |
| Solis Wave | Audition | ⏳ Not started | — | — |
| Solis Animate | Animate | ⏳ Not started | — | — |
| Solis PDF | Acrobat Pro | ⏳ Not started | — | — |
| Solis XD | XD | ⏳ Not started | — | — |
| Solis Puppet | Character Animator | ⏳ Not started | — | — |
| Solis Site | Dreamweaver | ⏳ Not started | — | — |

"Not started" means there is no `apps/<name>` directory. The **engines** those apps need (timeline,
compositor, audio mixer, PDF engine, plugin sandbox) do exist and are tested — that is the work that
makes them cheap to add, but it is not the same as the app existing.

## Cross-app features

| Capability | Canvas | Vector | Darkroom |
|---|:--:|:--:|:--:|
| Native JSON project | ✅ | ✅ | ✅ (catalog) |
| Undo / redo | ✅ | ✅ | ❌ |
| Byte-budgeted history | ✅ | ✅ | ❌ |
| Autosave recovery journal | ✅ | ✅ | ✅ (catalog) |
| Offline embedded help | ✅ | ✅ | ✅ |
| Known-limitations window | ✅ | ✅ | ✅ |
| Brand mark + About | ✅ | ✅ | ✅ |
| Drag-and-drop open | ✅ | ✅ | ✅ |
| Demand-driven repaint (0 % idle CPU) | ✅ | ✅ | ✅ |
| Histogram | ✅ | ✅ (proof) | ✅ |
| Curve editor | ✅ | ❌ | ✅ |
| Background jobs with progress | ✅ | ⚠️ | ✅ |
| Plugin sandbox host | ✅ | ❌ | ❌ |

## Raster editing — Canvas vs Photoshop

| Capability | State | Notes |
|---|:--:|---|
| Layered document, groups, nesting | ✅ | |
| Layer opacity, 19 blend modes | ✅ | pass-through groups |
| Layer masks | ✅ | raster masks |
| Clipping masks | ✅ | |
| Adjustment layers | ✅ | 17-field stack |
| Selections (add/subtract/intersect, feather) | ✅ | raster masks |
| 21 tools | ✅ | move, rectangular/elliptical marquee, lasso, polygonal lasso, magic wand, crop, brush, eraser, clone, healing, gradient, fill, eyedropper, text, rect/ellipse/line shapes, pen, hand, zoom |
| Procedural brushes | ✅ | size/hardness/spacing/flow |
| Gradients | ✅ | linear/radial/conic, multi-stop |
| Shapes | ✅ | rect/ellipse/line/polygon |
| Text layers | ⚠️ | live in-app, flattened on PSD export |
| 15 filters | ✅ | gaussian/box blur, sharpen, unsharp mask, emboss, find edges, add noise, pixelate, posterize, threshold, median, invert, grayscale, sepia, vignette |
| PSD import / export | ⚠️ | 8-bit RGBA, no layer styles or smart objects |
| RAW develop | ✅ | shares `solis-image` RAW path |
| Smart objects | ❌ | |
| Layer styles (shadow/bevel/glow) | ❌ | |
| 3D, video layers | ❌ | |
| GPU filters | ❌ | CPU, tiled |
| Plugin manager | ✅ | wasmi ABI v1 |

## Vector — Vector vs Illustrator

| Capability | State | Notes |
|---|:--:|---|
| Bézier path document model | ✅ | |
| 7 live shapes | ✅ | rect (with corner radius), ellipse, polygon, star, line, spiral, arc |
| Nested transforms, artboards, groups | ✅ | |
| Guides | ✅ | |
| Pathfinder booleans | ⚠️ | unite/minus/intersect/exclude/divide on flattened polygons |
| Outline stroke, expand brush, expand dashes | ✅ | |
| 8 vector brushes | ✅ | ribbon, scatter, calligraphic families |
| Pen / curvature / pencil / paintbrush | ✅ | |
| Knife, anchor editing, direct select | ✅ | |
| Text on path | ✅ | bakes outlines |
| SVG export | ✅ | gradients, dashes, caps, joins |
| Vector PDF export | ✅ | `PdfBuilder::path`, gradients flattened |
| Raster export at any scale | ✅ | |
| **SVG / AI / EPS import** | ❌ | disclosed everywhere |
| Pattern / symbol brushes | ❌ | |
| Mesh gradients, envelope warp, 3D | ❌ | |
| Live effects / appearance panel | ❌ | |

## RAW photo — Darkroom vs Lightroom Classic

| Capability | State | Notes |
|---|:--:|---|
| Persistent catalog | ✅ | atomic JSON, auto-save |
| Recursive import + dedupe | ✅ | background worker |
| Filters, search, sort | ✅ | rating/flag/label/RAW/missing/virtual copy |
| Ratings, flags, labels, keywords | ✅ | |
| Multi-select, virtual copies | ✅ | |
| Non-destructive develop stack | ✅ | basic, curve, split-tone, HSL, detail, crop |
| 8-band HSL | ✅ | |
| Sharpening, noise reduction | ⚠️ | detail/masking stored but inert |
| Vignette, grain | ✅ | |
| Crop + straighten, 8 aspect presets | ✅ | straighten clamps edges |
| Presets (9 built-in + user) | ✅ | partial merge |
| Copy / paste / sync settings | ✅ | |
| Before/after, split view | ✅ | |
| Bounded proof cache + worker | ✅ | settings-hash invalidation, LRU byte budget |
| Batch export with cancel | ✅ | JPEG/PNG/TIFF, resize, naming |
| Local adjustments, AI masks | ❌ | |
| HDR merge, panorama, stacking | ❌ | |
| Faces, maps, collections | ❌ | |
| Print / Book / Slideshow / Web | ❌ | |
| XMP sidecar write-back | ❌ | |
| ICC / soft proof / 16-bit | ❌ | |

## Engine coverage

| Engine | Lines | Tests | Used by |
|---|---:|---:|---|
| `solis-core` | 777 | 11 | all |
| `solis-color` | 748 | 12 | Canvas, Vector, Darkroom |
| `solis-geom` | 911 | 13 | Canvas, Vector |
| `solis-image` | 3,259 | 42 | Canvas, Darkroom |
| `solis-text` | 772 | 7 | Canvas, Vector |
| `solis-ui` | 2,212 | 24 | Canvas, Vector, Darkroom |
| `solis-media` | 1,571 | 22 | — (no app yet) |
| `solis-audio` | 1,398 | 16 | — (no app yet) |
| `solis-pdf` | 817 | 6 | Vector (export) |
| `solis-plugin` | 650 | 6 | Canvas |
