//! PDF document builder: text, lines, rectangles, circles and images on multiple pages.
//!
//! Uses only the 14 standard PDF Type 1 fonts (no font embedding required), which keeps
//! generated files tiny and fully portable. For arbitrary system fonts, text can be
//! converted to vector outlines with `solis-text` and drawn as paths.

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfFont {
    Helvetica,
    HelveticaBold,
    TimesRoman,
    Courier,
}

impl PdfFont {
    fn resource_name(self) -> &'static str {
        match self {
            PdfFont::Helvetica => "F1",
            PdfFont::HelveticaBold => "F2",
            PdfFont::TimesRoman => "F3",
            PdfFont::Courier => "F4",
        }
    }
    fn base_font(self) -> &'static str {
        match self {
            PdfFont::Helvetica => "Helvetica",
            PdfFont::HelveticaBold => "Helvetica-Bold",
            PdfFont::TimesRoman => "Times-Roman",
            PdfFont::Courier => "Courier",
        }
    }
}

/// One segment of a PDF path: a line or a cubic Bézier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathSeg {
    pub start: (f32, f32),
    pub c1: (f32, f32),
    pub c2: (f32, f32),
    pub end: (f32, f32),
    pub kind: PathSegKind,
    /// Close the subpath after this segment (`h` operator).
    pub closed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathSegKind {
    Line,
    Cubic,
}

impl PathSeg {
    pub fn line(start: (f32, f32), end: (f32, f32)) -> Self {
        Self {
            start,
            c1: start,
            c2: end,
            end,
            kind: PathSegKind::Line,
            closed: false,
        }
    }
    pub fn cubic(start: (f32, f32), c1: (f32, f32), c2: (f32, f32), end: (f32, f32)) -> Self {
        Self {
            start,
            c1,
            c2,
            end,
            kind: PathSegKind::Cubic,
            closed: false,
        }
    }
}

/// An image placed on a page (raw RGB8 pixels, Flate-compressed).
#[derive(Debug, Clone)]
pub struct PdfImage {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

impl PdfImage {
    /// Build from an RGBA surface (alpha is composited over white).
    pub fn from_surface(s: &solis_image::Surface) -> Self {
        let mut rgb = Vec::with_capacity((s.width * s.height * 3) as usize);
        for px in s.data.as_chunks::<4>().0 {
            let a = px[3] as f32 / 255.0;
            rgb.push((px[0] as f32 * a + 255.0 * (1.0 - a)) as u8);
            rgb.push((px[1] as f32 * a + 255.0 * (1.0 - a)) as u8);
            rgb.push((px[2] as f32 * a + 255.0 * (1.0 - a)) as u8);
        }
        Self {
            width: s.width,
            height: s.height,
            rgb,
        }
    }
}

struct PageSpec {
    width: f32,
    height: f32,
    ops: Vec<Operation>,
    images: Vec<(String, PdfImage)>,
}

/// Multi-page PDF builder. Coordinates are in points with origin at the bottom-left.
pub struct PdfBuilder {
    pages: Vec<PageSpec>,
    title: Option<String>,
    author: Option<String>,
}

impl PdfBuilder {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            pages: vec![PageSpec {
                width,
                height,
                ops: Vec::new(),
                images: Vec::new(),
            }],
            title: None,
            author: None,
        }
    }

    pub fn set_title(&mut self, t: impl Into<String>) {
        self.title = Some(t.into());
    }

    pub fn set_author(&mut self, a: impl Into<String>) {
        self.author = Some(a.into());
    }

    /// Start a new page.
    pub fn new_page(&mut self, width: f32, height: f32) {
        self.pages.push(PageSpec {
            width,
            height,
            ops: Vec::new(),
            images: Vec::new(),
        });
    }

    fn current(&mut self) -> &mut PageSpec {
        self.pages.last_mut().expect("builder always has a page")
    }

    /// Draw text with a standard font. `size` is the font size in points.
    pub fn text(&mut self, x: f32, y: f32, size: f32, font: PdfFont, text: &str) {
        let page = self.current();
        page.ops.push(Operation::new("BT", vec![]));
        page.ops.push(Operation::new(
            "Tf",
            vec![
                Object::Name(font.resource_name().as_bytes().to_vec()),
                size.into(),
            ],
        ));
        page.ops
            .push(Operation::new("Td", vec![x.into(), y.into()]));
        page.ops
            .push(Operation::new("Tj", vec![Object::string_literal(text)]));
        page.ops.push(Operation::new("ET", vec![]));
    }

    /// Draw text rotated by `angle_deg` counter-clockwise around (x, y).
    pub fn text_rotated(
        &mut self,
        x: f32,
        y: f32,
        size: f32,
        font: PdfFont,
        angle_deg: f32,
        text: &str,
    ) {
        let page = self.current();
        let (s, c) = angle_deg.to_radians().sin_cos();
        page.ops.push(Operation::new("q", vec![]));
        page.ops.push(Operation::new(
            "cm",
            vec![
                c.into(),
                s.into(),
                (-s).into(),
                c.into(),
                x.into(),
                y.into(),
            ],
        ));
        page.ops.push(Operation::new("BT", vec![]));
        page.ops.push(Operation::new(
            "Tf",
            vec![
                Object::Name(font.resource_name().as_bytes().to_vec()),
                size.into(),
            ],
        ));
        page.ops
            .push(Operation::new("Td", vec![0.into(), 0.into()]));
        page.ops
            .push(Operation::new("Tj", vec![Object::string_literal(text)]));
        page.ops.push(Operation::new("ET", vec![]));
        page.ops.push(Operation::new("Q", vec![]));
    }

    /// Set fill color for subsequent drawing operations (0..1 components).
    pub fn set_fill(&mut self, r: f32, g: f32, b: f32) {
        self.current()
            .ops
            .push(Operation::new("rg", vec![r.into(), g.into(), b.into()]));
    }

    /// Set stroke color (0..1 components).
    pub fn set_stroke(&mut self, r: f32, g: f32, b: f32) {
        self.current()
            .ops
            .push(Operation::new("RG", vec![r.into(), g.into(), b.into()]));
    }

    pub fn set_line_width(&mut self, w: f32) {
        self.current().ops.push(Operation::new("w", vec![w.into()]));
    }

    /// Filled axis-aligned rectangle.
    pub fn rect_fill(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let page = self.current();
        page.ops.push(Operation::new(
            "re",
            vec![x.into(), y.into(), w.into(), h.into()],
        ));
        page.ops.push(Operation::new("f", vec![]));
    }

    /// Stroked rectangle.
    pub fn rect_stroke(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let page = self.current();
        page.ops.push(Operation::new(
            "re",
            vec![x.into(), y.into(), w.into(), h.into()],
        ));
        page.ops.push(Operation::new("S", vec![]));
    }

    /// Straight line from (x1,y1) to (x2,y2).
    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32) {
        let page = self.current();
        page.ops
            .push(Operation::new("m", vec![x1.into(), y1.into()]));
        page.ops
            .push(Operation::new("l", vec![x2.into(), y2.into()]));
        page.ops.push(Operation::new("S", vec![]));
    }

    /// Cubic Bezier path (stroke or fill).
    pub fn bezier(
        &mut self,
        p0: (f32, f32),
        c1: (f32, f32),
        c2: (f32, f32),
        p1: (f32, f32),
        fill: bool,
    ) {
        let page = self.current();
        page.ops
            .push(Operation::new("m", vec![p0.0.into(), p0.1.into()]));
        page.ops.push(Operation::new(
            "c",
            vec![
                c1.0.into(),
                c1.1.into(),
                c2.0.into(),
                c2.1.into(),
                p1.0.into(),
                p1.1.into(),
            ],
        ));
        page.ops
            .push(Operation::new(if fill { "f" } else { "S" }, vec![]));
    }

    /// Append a compound path made of move/line/cubic/close segments, given in
    /// PDF user space (origin bottom-left, y up). `fill` chooses fill vs. stroke.
    ///
    /// The path is emitted with the nonzero winding rule (`f`) or even-odd (`f*`)
    /// depending on `even_odd`.
    pub fn path(&mut self, subpaths: &[Vec<PathSeg>], fill: bool, even_odd: bool) {
        if subpaths.is_empty() {
            return;
        }
        let page = self.current();
        for sp in subpaths {
            let Some(first) = sp.first() else { continue };
            let (x, y) = first.start;
            page.ops.push(Operation::new("m", vec![x.into(), y.into()]));
            for seg in sp {
                match seg.kind {
                    PathSegKind::Line => {
                        let (ex, ey) = seg.end;
                        page.ops
                            .push(Operation::new("l", vec![ex.into(), ey.into()]));
                    }
                    PathSegKind::Cubic => {
                        let (c1x, c1y) = seg.c1;
                        let (c2x, c2y) = seg.c2;
                        let (ex, ey) = seg.end;
                        page.ops.push(Operation::new(
                            "c",
                            vec![
                                c1x.into(),
                                c1y.into(),
                                c2x.into(),
                                c2y.into(),
                                ex.into(),
                                ey.into(),
                            ],
                        ));
                    }
                }
            }
            if sp.last().map(|s| s.closed).unwrap_or(false) {
                page.ops.push(Operation::new("h", vec![]));
            }
        }
        let op = match (fill, even_odd) {
            (true, true) => "f*",
            (true, false) => "f",
            (false, _) => "S",
        };
        page.ops.push(Operation::new(op, vec![]));
    }

    /// Approximate a circle with four Bezier segments.
    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, fill: bool) {
        let k = 0.5522848 * r;
        let page = self.current();
        page.ops
            .push(Operation::new("m", vec![(cx + r).into(), cy.into()]));
        page.ops.push(Operation::new(
            "c",
            vec![
                (cx + r).into(),
                (cy + k).into(),
                (cx + k).into(),
                (cy + r).into(),
                cx.into(),
                (cy + r).into(),
            ],
        ));
        page.ops.push(Operation::new(
            "c",
            vec![
                (cx - k).into(),
                (cy + r).into(),
                (cx - r).into(),
                (cy + k).into(),
                (cx - r).into(),
                cy.into(),
            ],
        ));
        page.ops.push(Operation::new(
            "c",
            vec![
                (cx - r).into(),
                (cy - k).into(),
                (cx - k).into(),
                (cy - r).into(),
                cx.into(),
                (cy - r).into(),
            ],
        ));
        page.ops.push(Operation::new(
            "c",
            vec![
                (cx + k).into(),
                (cy - r).into(),
                (cx + r).into(),
                (cy - k).into(),
                (cx + r).into(),
                cy.into(),
            ],
        ));
        page.ops
            .push(Operation::new(if fill { "f" } else { "S" }, vec![]));
    }

    /// Place an RGB image with its bottom-left corner at (x, y) in a w×h box.
    pub fn image(&mut self, img: PdfImage, x: f32, y: f32, w: f32, h: f32) {
        let page = self.current();
        let name = format!("Im{}", page.images.len() + 1);
        page.images.push((name.clone(), img));
        page.ops.push(Operation::new("q", vec![]));
        page.ops.push(Operation::new(
            "cm",
            vec![w.into(), 0.into(), 0.into(), h.into(), x.into(), y.into()],
        ));
        page.ops
            .push(Operation::new("Do", vec![Object::Name(name.into_bytes())]));
        page.ops.push(Operation::new("Q", vec![]));
    }

    /// Serialize the document to PDF bytes.
    pub fn finish(self) -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();

        let font_ids: Vec<(PdfFont, lopdf::ObjectId)> = [
            PdfFont::Helvetica,
            PdfFont::HelveticaBold,
            PdfFont::TimesRoman,
            PdfFont::Courier,
        ]
        .into_iter()
        .map(|f| {
            let id = doc.add_object(dictionary! {
                "Type" => "Font",
                "Subtype" => "Type1",
                "BaseFont" => f.base_font(),
                "Encoding" => "WinAnsiEncoding",
            });
            (f, id)
        })
        .collect();

        let mut page_ids: Vec<Object> = Vec::new();
        for page in &self.pages {
            let mut xobjects = lopdf::Dictionary::new();
            for (name, img) in &page.images {
                let mut stream = Stream::new(
                    dictionary! {
                        "Type" => "XObject",
                        "Subtype" => "Image",
                        "Width" => img.width as i64,
                        "Height" => img.height as i64,
                        "ColorSpace" => "DeviceRGB",
                        "BitsPerComponent" => 8,
                    },
                    img.rgb.clone(),
                );
                let _ = stream.compress();
                let id = doc.add_object(stream);
                xobjects.set(name.clone(), id);
            }
            let mut font_dict = lopdf::Dictionary::new();
            for (f, id) in &font_ids {
                font_dict.set(f.resource_name(), *id);
            }
            let mut resources = dictionary! { "Font" => font_dict };
            if !xobjects.is_empty() {
                resources.set("XObject", Object::Dictionary(xobjects));
            }
            let resources_id = doc.add_object(resources);
            let content = Content {
                operations: page.ops.clone(),
            };
            let content_id = doc.add_object(Stream::new(
                dictionary! {},
                content.encode().unwrap_or_default(),
            ));
            let page_id = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), (page.width as f64).into(), (page.height as f64).into()],
                "Resources" => resources_id,
                "Contents" => content_id,
            });
            page_ids.push(page_id.into());
        }

        let count = page_ids.len() as i64;
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => page_ids,
                "Count" => count,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);

        let mut info = dictionary! {
            "Producer" => Object::string_literal("Solis PDF Engine"),
            "Creator" => Object::string_literal("Solis"),
        };
        if let Some(t) = &self.title {
            info.set("Title", Object::string_literal(t.as_str()));
        }
        if let Some(a) = &self.author {
            info.set("Author", Object::string_literal(a.as_str()));
        }
        let info_id = doc.add_object(info);
        doc.trailer.set("Info", info_id);

        let mut out = Vec::new();
        if doc.save_to(&mut out).is_err() {
            return Vec::new();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_creates_valid_pdf_bytes() {
        let mut b = PdfBuilder::new(595.0, 842.0);
        b.set_fill(0.1, 0.2, 0.3);
        b.rect_fill(10.0, 10.0, 100.0, 50.0);
        b.text(20.0, 400.0, 12.0, PdfFont::Helvetica, "Hello Solis");
        let bytes = b.finish();
        assert!(bytes.starts_with(b"%PDF-"));
        let doc = lopdf::Document::load_mem(&bytes).unwrap();
        assert_eq!(doc.get_pages().len(), 1);
        let text = doc.extract_text(&[1]).unwrap();
        assert!(text.contains("Hello Solis"), "text={text}");
    }

    #[test]
    fn image_embeds_and_reloads() {
        let s = solis_image::Surface::filled(4, 4, solis_color::Rgba8::new(255, 0, 0, 255));
        let mut b = PdfBuilder::new(100.0, 100.0);
        b.image(PdfImage::from_surface(&s), 0.0, 0.0, 50.0, 50.0);
        let bytes = b.finish();
        assert!(lopdf::Document::load_mem(&bytes).is_ok());
    }
}
