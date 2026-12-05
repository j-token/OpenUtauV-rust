//! The piano roll painted on the CPU for the video export, as `VideoRenderer` renders the
//! `PianoRoll` into a `RenderTargetBitmap`: the same `DrawList` the window paints, with tiny-skia
//! in place of gpui.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AssetSource, Corners, Rgba};
use resvg::usvg::fontdb;
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Point, SpreadMode,
    Stroke, Transform,
};

use crate::theme::{line_height, ASCENT_RATIO};
use crate::views::paint::{DrawList, DrawOp, Rect};

pub enum ImageSource {
    /// Already decoded, in the BGRA order `RenderImage` takes.
    Bgra(Arc<gpui::RenderImage>),
    Encoded(Arc<gpui::Image>),
    File(PathBuf),
}

impl ImageSource {
    fn key(&self) -> String {
        match self {
            ImageSource::Bgra(image) => format!("bgra:{:p}", Arc::as_ptr(image)),
            ImageSource::Encoded(image) => format!("image:{:p}", Arc::as_ptr(image)),
            ImageSource::File(path) => format!("file:{}", path.display()),
        }
    }
}

/// An `Image` control: stretched over `rect`, or covering it with `cover`, cut to `clip`.
pub struct FrameImage {
    pub source: ImageSource,
    pub rect: Rect,
    pub clip: Option<Rect>,
    pub opacity: f32,
    pub cover: bool,
}

/// One frame of the piano roll in window coordinates: the drawing behind the images, the images
/// (background, portrait, avatar) and the drawing over them.
pub struct Frame {
    pub background: Rgba,
    pub below: DrawList,
    pub images: Vec<FrameImage>,
    pub above: DrawList,
}

pub struct Rasterizer {
    pixmap: Pixmap,
    scale: f32,
    fonts: Fonts,
    masks: HashMap<[u32; 4], Mask>,
    icons: HashMap<(String, u32, u32, [u32; 4]), Option<Pixmap>>,
    images: HashMap<String, Option<Arc<Pixmap>>>,
}

impl Rasterizer {
    /// Frames of `width` x `height` pixels, drawn at `scale` pixels per window pixel.
    pub fn new(width: u32, height: u32, scale: f32, family: &str) -> Option<Self> {
        Some(Rasterizer {
            pixmap: Pixmap::new(width, height)?,
            scale,
            fonts: Fonts::new(family),
            masks: HashMap::new(),
            icons: HashMap::new(),
            images: HashMap::new(),
        })
    }

    pub fn render(&mut self, frame: &Frame) -> &Pixmap {
        self.pixmap.fill(color(frame.background).unwrap_or(Color::BLACK));
        self.paint_list(&frame.below);
        for image in &frame.images {
            self.paint_image(image);
        }
        self.paint_list(&frame.above);
        &self.pixmap
    }

    /// The frame as `-pix_fmt bgra` takes it. The background is opaque, so the premultiplied
    /// pixels are the straight ones.
    pub fn bgra(&self, out: &mut Vec<u8>) {
        out.clear();
        out.extend_from_slice(self.pixmap.data());
        for pixel in out.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
    }

    fn transform(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }

    fn paint_list(&mut self, list: &DrawList) {
        for layer in &list.layers {
            let clip = layer.clip.map(|clip| self.ensure_mask(clip));
            for op in &layer.ops {
                self.paint_op(op, clip);
            }
        }
    }

    fn ensure_mask(&mut self, clip: Rect) -> [u32; 4] {
        let key = [clip.x.to_bits(), clip.y.to_bits(), clip.w.to_bits(), clip.h.to_bits()];
        if !self.masks.contains_key(&key) {
            let mut mask = Mask::new(self.pixmap.width(), self.pixmap.height()).expect("the frame has a size");
            if let Some(path) = rect_path(clip) {
                mask.fill_path(&path, FillRule::Winding, false, self.transform());
            }
            self.masks.insert(key, mask);
        }
        key
    }

    fn paint_op(&mut self, op: &DrawOp, clip: Option<[u32; 4]>) {
        let transform = self.transform();
        let mask = clip.and_then(|key| self.masks.get(&key));
        match op {
            DrawOp::Quad { rect, color: fill, radius, border } => {
                let Some(outer) = rounded_rect_path(*rect, *radius) else {
                    return;
                };
                if let Some(paint) = solid(*fill) {
                    self.pixmap.fill_path(&outer, &paint, FillRule::Winding, transform, mask);
                }
                if let Some((width, border_color)) = border.filter(|(width, _)| *width > 0.0) {
                    let inner_rect = Rect::new(rect.x + width, rect.y + width, rect.w - 2.0 * width, rect.h - 2.0 * width);
                    let inset = |r: f32| (r - width).max(0.0);
                    let inner_radius = Corners {
                        top_left: inset(radius.top_left),
                        top_right: inset(radius.top_right),
                        bottom_right: inset(radius.bottom_right),
                        bottom_left: inset(radius.bottom_left),
                    };
                    let mut builder = PathBuilder::new();
                    push_rounded_rect(&mut builder, *rect, *radius);
                    if inner_rect.w > 0.0 && inner_rect.h > 0.0 {
                        push_rounded_rect(&mut builder, inner_rect, inner_radius);
                    }
                    if let (Some(ring), Some(paint)) = (builder.finish(), solid(border_color)) {
                        self.pixmap.fill_path(&ring, &paint, FillRule::EvenOdd, transform, mask);
                    }
                }
            }
            DrawOp::Polygon { points, color } => {
                if let (Some(path), Some(paint)) = (polygon_path(points, true), solid(*color)) {
                    self.pixmap.fill_path(&path, &paint, FillRule::Winding, transform, mask);
                }
            }
            DrawOp::Polyline { points, width, color } => {
                if let (Some(path), Some(paint)) = (polygon_path(points, false), solid(*color)) {
                    let stroke = Stroke { width: *width, ..Stroke::default() };
                    self.pixmap.stroke_path(&path, &paint, &stroke, transform, mask);
                }
            }
            DrawOp::HGradient { rect, left, right } => {
                let shader = gradient((rect.x, rect.y), (rect.x + rect.w, rect.y), *left, *right);
                if let (Some(shader), Some(path)) = (shader, rect_path(*rect)) {
                    let paint = Paint { shader, anti_alias: true, ..Paint::default() };
                    self.pixmap.fill_path(&path, &paint, FillRule::Winding, transform, mask);
                }
            }
            DrawOp::VGradientPolygon { points, top, bottom } => {
                let (min_y, max_y) = points.iter().fold((f32::MAX, f32::MIN), |(lo, hi), (_, y)| (lo.min(*y), hi.max(*y)));
                let shader = gradient((0.0, min_y), (0.0, max_y), *top, *bottom);
                if let (Some(shader), Some(path)) = (shader, polygon_path(points, true)) {
                    let paint = Paint { shader, anti_alias: true, ..Paint::default() };
                    self.pixmap.fill_path(&path, &paint, FillRule::Winding, transform, mask);
                }
            }
            DrawOp::Shadow { rect, color: shadow, blur, spread } => {
                // A stack of growing rectangles, each with a share of the alpha, for the blur.
                let steps = blur.ceil().max(1.0) as usize;
                let share = Rgba { a: shadow.a / steps as f32, ..*shadow };
                for step in 0..steps {
                    let grow = spread + blur * (step as f32 + 0.5) / steps as f32;
                    let grown = Rect::new(rect.x - grow, rect.y - grow, rect.w + 2.0 * grow, rect.h + 2.0 * grow);
                    if let (Some(path), Some(paint)) = (rect_path(grown), solid(share)) {
                        self.pixmap.fill_path(&path, &paint, FillRule::Winding, transform, mask);
                    }
                }
            }
            DrawOp::Text { x, y, text, size, color, bold } => {
                let Some(paint) = solid(*color) else {
                    return;
                };
                for (index, line) in text.split('\n').enumerate() {
                    let top = y + index as f32 * line_height(*size);
                    let baseline = (top + size * ASCENT_RATIO).round();
                    self.fonts.draw(&mut self.pixmap, line.trim_end_matches('\r'), (*x, baseline), *size, *bold, &paint, transform, mask);
                }
            }
            DrawOp::Svg { rect, path, color } => {
                let (width, height) = ((rect.w * self.scale).ceil() as u32, (rect.h * self.scale).ceil() as u32);
                let key = (path.to_string(), width, height, rgba_bits(*color));
                let icon = self.icons.entry(key).or_insert_with(|| icon_pixmap(path, width, height, *color));
                if let Some(icon) = icon {
                    let at = Transform::from_translate(rect.x * self.scale, rect.y * self.scale);
                    self.pixmap.draw_pixmap(0, 0, icon.as_ref(), &PixmapPaint::default(), at, mask);
                }
            }
        }
    }

    fn paint_image(&mut self, image: &FrameImage) {
        let key = image.source.key();
        let decoded = self.images.entry(key).or_insert_with(|| decode(&image.source).map(Arc::new)).clone();
        let Some(pixmap) = decoded else {
            return;
        };
        let (iw, ih) = (pixmap.width() as f32, pixmap.height() as f32);
        let rect = image.rect;
        let (sx, sy, tx, ty) = if image.cover {
            let s = (rect.w / iw).max(rect.h / ih);
            (s, s, rect.x + (rect.w - iw * s) / 2.0, rect.y + (rect.h - ih * s) / 2.0)
        } else {
            (rect.w / iw, rect.h / ih, rect.x, rect.y)
        };
        let clip = image.clip.or(image.cover.then_some(rect)).map(|clip| self.ensure_mask(clip));
        let mask = clip.and_then(|key| self.masks.get(&key));
        let transform = self.transform().pre_translate(tx, ty).pre_scale(sx, sy);
        let paint = PixmapPaint { opacity: image.opacity.clamp(0.0, 1.0), quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
        self.pixmap.draw_pixmap(0, 0, Pixmap::as_ref(&pixmap), &paint, transform, mask);
    }
}

fn color(rgba: Rgba) -> Option<Color> {
    Color::from_rgba(rgba.r.clamp(0.0, 1.0), rgba.g.clamp(0.0, 1.0), rgba.b.clamp(0.0, 1.0), rgba.a.clamp(0.0, 1.0))
}

fn rgba_bits(rgba: Rgba) -> [u32; 4] {
    [rgba.r.to_bits(), rgba.g.to_bits(), rgba.b.to_bits(), rgba.a.to_bits()]
}

fn solid(rgba: Rgba) -> Option<Paint<'static>> {
    if rgba.a <= 0.0 {
        return None;
    }
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color(color(rgba)?);
    Some(paint)
}

fn gradient(from: (f32, f32), to: (f32, f32), start: Rgba, end: Rgba) -> Option<tiny_skia::Shader<'static>> {
    let stops = vec![GradientStop::new(0.0, color(start)?), GradientStop::new(1.0, color(end)?)];
    LinearGradient::new(Point::from_xy(from.0, from.1), Point::from_xy(to.0, to.1), stops, SpreadMode::Pad, Transform::identity())
}

fn rect_path(rect: Rect) -> Option<Path> {
    tiny_skia::Rect::from_xywh(rect.x, rect.y, rect.w, rect.h).map(PathBuilder::from_rect)
}

fn polygon_path(points: &[(f32, f32)], close: bool) -> Option<Path> {
    let mut builder = PathBuilder::new();
    for (i, (x, y)) in points.iter().enumerate() {
        if i == 0 {
            builder.move_to(*x, *y);
        } else {
            builder.line_to(*x, *y);
        }
    }
    if close {
        builder.close();
    }
    builder.finish()
}

fn rounded_rect_path(rect: Rect, radius: Corners<f32>) -> Option<Path> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return None;
    }
    let mut builder = PathBuilder::new();
    push_rounded_rect(&mut builder, rect, radius);
    builder.finish()
}

/// Corners are quarter ellipses drawn with the usual cubic approximation, each radius at most
/// half the shorter side.
fn push_rounded_rect(builder: &mut PathBuilder, rect: Rect, radius: Corners<f32>) {
    const KAPPA: f32 = 0.552_284_8;
    let limit = rect.w.min(rect.h) / 2.0;
    let r = |value: f32| value.clamp(0.0, limit.max(0.0));
    let (tl, tr, br, bl) = (r(radius.top_left), r(radius.top_right), r(radius.bottom_right), r(radius.bottom_left));
    let (left, top, right, bottom) = (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h);
    builder.move_to(left + tl, top);
    builder.line_to(right - tr, top);
    if tr > 0.0 {
        builder.cubic_to(right - tr + tr * KAPPA, top, right, top + tr - tr * KAPPA, right, top + tr);
    }
    builder.line_to(right, bottom - br);
    if br > 0.0 {
        builder.cubic_to(right, bottom - br + br * KAPPA, right - br + br * KAPPA, bottom, right - br, bottom);
    }
    builder.line_to(left + bl, bottom);
    if bl > 0.0 {
        builder.cubic_to(left + bl - bl * KAPPA, bottom, left, bottom - bl + bl * KAPPA, left, bottom - bl);
    }
    builder.line_to(left, top + tl);
    if tl > 0.0 {
        builder.cubic_to(left, top + tl - tl * KAPPA, left + tl - tl * KAPPA, top, left + tl, top);
    }
    builder.close();
}

/// `paint_svg`: the icon's coverage filled with `color`.
fn icon_pixmap(path: &str, width: u32, height: u32, rgba: Rgba) -> Option<Pixmap> {
    let data = crate::icons::Assets.load(path).ok()??;
    let tree = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = Pixmap::new(width, height)?;
    let size = tree.size();
    let fit = Transform::from_scale(width as f32 / size.width(), height as f32 / size.height());
    resvg::render(&tree, fit, &mut pixmap.as_mut());
    let tint = color(rgba)?.premultiply();
    for pixel in pixmap.pixels_mut() {
        let coverage = pixel.alpha() as f32 / 255.0;
        let channel = |value: f32| (value * coverage * 255.0).round() as u8;
        *pixel = tiny_skia::PremultipliedColorU8::from_rgba(channel(tint.red()), channel(tint.green()), channel(tint.blue()), channel(tint.alpha()))?;
    }
    Some(pixmap)
}

fn decode(source: &ImageSource) -> Option<Pixmap> {
    let (width, height, mut rgba) = match source {
        ImageSource::Bgra(image) => {
            let size = image.size(0);
            let mut bytes = image.as_bytes(0)?.to_vec();
            for pixel in bytes.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
            (size.width.0 as u32, size.height.0 as u32, bytes)
        }
        ImageSource::Encoded(image) => {
            let decoded = image::load_from_memory(image.bytes()).ok()?.into_rgba8();
            (decoded.width(), decoded.height(), decoded.into_raw())
        }
        ImageSource::File(path) => {
            let decoded = image::open(path).ok()?.into_rgba8();
            (decoded.width(), decoded.height(), decoded.into_raw())
        }
    };
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = pixel[3] as u16;
        for channel in &mut pixel[..3] {
            *channel = ((*channel as u16 * alpha + 127) / 255) as u8;
        }
    }
    Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(width, height)?)
}

/// The UI font and the fonts that stand in for the characters it lacks, as DirectWrite's
/// fallback does for gpui.
struct Fonts {
    db: fontdb::Database,
    families: Vec<String>,
    faces: Vec<Option<FontFace>>,
    loaded: HashMap<(String, bool), Option<usize>>,
    glyphs: HashMap<(bool, char), Option<(usize, u16, f32)>>,
    outlines: HashMap<(usize, u16), Option<Path>>,
}

struct FontFace {
    data: Vec<u8>,
    index: u32,
    units_per_em: f32,
}

/// The fonts gpui falls back to on Windows for the scripts lyrics are written in.
const FALLBACK_FAMILIES: [&str; 7] =
    ["Segoe UI", "Meiryo UI", "Yu Gothic UI", "Microsoft YaHei UI", "Malgun Gothic", "Segoe UI Symbol", "Arial Unicode MS"];

impl Fonts {
    fn new(family: &str) -> Self {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut families = vec![family.to_string()];
        families.extend(FALLBACK_FAMILIES.iter().map(|f| f.to_string()).filter(|f| f != family));
        Fonts { db, families, faces: Vec::new(), loaded: HashMap::new(), glyphs: HashMap::new(), outlines: HashMap::new() }
    }

    fn face(&mut self, family: &str, bold: bool) -> Option<usize> {
        if let Some(index) = self.loaded.get(&(family.to_string(), bold)) {
            return *index;
        }
        let weight = if bold { fontdb::Weight::BOLD } else { fontdb::Weight::NORMAL };
        let query = fontdb::Query {
            families: &[fontdb::Family::Name(family)],
            weight,
            stretch: fontdb::Stretch::Normal,
            style: fontdb::Style::Normal,
        };
        let face = self.db.query(&query).and_then(|id| self.db.with_face_data(id, |data, index| (data.to_vec(), index))).and_then(|(data, index)| {
            let units_per_em = ttf_parser::Face::parse(&data, index).ok()?.units_per_em() as f32;
            Some(FontFace { data, index, units_per_em })
        });
        let slot = face.map(|face| {
            self.faces.push(Some(face));
            self.faces.len() - 1
        });
        self.loaded.insert((family.to_string(), bold), slot);
        slot
    }

    /// The face, glyph and advance per em of `c`.
    fn glyph(&mut self, c: char, bold: bool) -> Option<(usize, u16, f32)> {
        if let Some(found) = self.glyphs.get(&(bold, c)) {
            return *found;
        }
        let mut found = None;
        for family in self.families.clone() {
            let Some(slot) = self.face(&family, bold) else {
                continue;
            };
            let Some(face) = self.faces[slot].as_ref() else {
                continue;
            };
            let Ok(parsed) = ttf_parser::Face::parse(&face.data, face.index) else {
                continue;
            };
            if let Some(id) = parsed.glyph_index(c) {
                let advance = parsed.glyph_hor_advance(id).unwrap_or(0) as f32 / face.units_per_em;
                found = Some((slot, id.0, advance));
                break;
            }
        }
        self.glyphs.insert((bold, c), found);
        found
    }

    fn outline(&mut self, slot: usize, glyph: u16) -> Option<Path> {
        if let Some(path) = self.outlines.get(&(slot, glyph)) {
            return path.clone();
        }
        let path = self.faces[slot].as_ref().and_then(|face| {
            let parsed = ttf_parser::Face::parse(&face.data, face.index).ok()?;
            let mut builder = Outline(PathBuilder::new());
            parsed.outline_glyph(ttf_parser::GlyphId(glyph), &mut builder)?;
            builder.0.finish()
        });
        self.outlines.insert((slot, glyph), path.clone());
        path
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(&mut self, pixmap: &mut Pixmap, text: &str, (x, baseline): (f32, f32), size: f32, bold: bool, paint: &Paint, transform: Transform, mask: Option<&Mask>) {
        let mut pen = x;
        for c in text.chars() {
            let Some((slot, glyph, advance)) = self.glyph(c, bold) else {
                continue;
            };
            if let Some(path) = self.outline(slot, glyph) {
                let units_per_em = self.faces[slot].as_ref().map_or(1000.0, |face| face.units_per_em);
                let em = size / units_per_em;
                let at = transform.pre_concat(Transform::from_row(em, 0.0, 0.0, -em, pen, baseline));
                pixmap.fill_path(&path, paint, FillRule::Winding, at, mask);
            }
            pen += advance * size;
        }
    }
}

struct Outline(PathBuilder);

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }

    fn close(&mut self) {
        self.0.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::paint::Layer;

    fn pixel(raster: &Rasterizer, x: u32, y: u32) -> [u8; 4] {
        let p = raster.pixmap.pixel(x, y).unwrap();
        [p.red(), p.green(), p.blue(), p.alpha()]
    }

    #[test]
    fn a_frame_scales_its_drawing_and_keeps_to_the_clip() {
        let mut layer = Layer::clipped(Rect::new(0.0, 0.0, 50.0, 40.0));
        layer.rect(Rect::new(10.0, 10.0, 80.0, 10.0), gpui::rgb(0xFF0000));
        let frame = Frame {
            background: gpui::rgb(0x202020),
            below: DrawList { layers: vec![layer] },
            images: Vec::new(),
            above: DrawList::default(),
        };
        let mut raster = Rasterizer::new(200, 80, 2.0, "Segoe UI").unwrap();
        raster.render(&frame);
        assert_eq!(pixel(&raster, 30, 30), [255, 0, 0, 255]);
        // Past the clip at 50, and above the rectangle.
        assert_eq!(pixel(&raster, 120, 30), [0x20, 0x20, 0x20, 255]);
        assert_eq!(pixel(&raster, 30, 10), [0x20, 0x20, 0x20, 255]);
        let mut bgra = Vec::new();
        raster.bgra(&mut bgra);
        assert_eq!(bgra.len(), 200 * 80 * 4);
        let at = (30 * 200 + 30) * 4;
        assert_eq!(&bgra[at..at + 4], &[0, 0, 255, 255]);
    }
}
