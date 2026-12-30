//! Draws the panel into a picture in memory, for systems without Direct2D.
//! Shapes come from `tiny-skia`, letters from a font already on the system.

use crate::panel::Panel;
use crate::render::{self, Align, BG, DESIGN_HEIGHT, Font, Frame, Hit, Rect, Surface};
use std::cell::RefCell;
use std::collections::HashMap;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// The first of these that is installed, else any sans-serif.
const FAMILIES: [&str; 10] = [
    "Segoe UI", "Inter", "Helvetica Neue", "Helvetica", "Ubuntu", "Noto Sans", "DejaVu Sans", "Liberation Sans",
    "Arial", "FreeSans",
];

type Glyph = (fontdue::Metrics, Vec<u8>);

pub struct Fonts {
    faces: Vec<fontdue::Font>,
    /// Which face each `Font` uses, in the order of `Font::ALL`.
    used: [usize; 7],
    /// Letters already drawn, by face, letter and size in pixels.
    cache: RefCell<HashMap<(usize, u16, u32), Glyph>>,
}

impl Fonts {
    pub fn load() -> Result<Fonts, String> {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut families: Vec<fontdb::Family> = FAMILIES.iter().map(|f| fontdb::Family::Name(f)).collect();
        families.push(fontdb::Family::SansSerif);
        let any = db.faces().next().map(|f| f.id);

        let mut faces = Vec::new();
        let mut ids = Vec::new();
        let mut used = [0; 7];
        for font in Font::ALL {
            let weight = fontdb::Weight(font.style().1);
            let query = fontdb::Query { families: &families, weight, ..fontdb::Query::default() };
            let id = db.query(&query).or(any).ok_or("no fonts are installed")?;
            used[font as usize] = match ids.iter().position(|&i| i == id) {
                Some(at) => at,
                None => {
                    let face = db.with_face_data(id, |data, index| {
                        let settings = fontdue::FontSettings { collection_index: index, ..Default::default() };
                        fontdue::Font::from_bytes(data, settings)
                    });
                    faces.push(face.ok_or("a font could not be read")??);
                    ids.push(id);
                    ids.len() - 1
                }
            };
        }
        Ok(Fonts { faces, used, cache: RefCell::new(HashMap::new()) })
    }
}

struct Soft<'a> {
    picture: RefCell<&'a mut Pixmap>,
    /// Pixels to a design unit.
    scale: f32,
    fonts: &'a Fonts,
}

fn paint(rgb: u32, alpha: f32) -> Paint<'static> {
    let channel = |shift: u32| (rgb >> shift) as u8;
    let mut p = Paint::default();
    p.set_color_rgba8(channel(16), channel(8), channel(0), (alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
    p.anti_alias = true;
    p
}

/// A rectangle with its corners rounded off by `radius`.
fn rounded(r: Rect, radius: f32) -> Option<tiny_skia::Path> {
    let radius = radius.min(r.w / 2.0).min(r.h / 2.0);
    if radius <= 0.0 {
        return tiny_skia::Rect::from_xywh(r.x, r.y, r.w, r.h).map(PathBuilder::from_rect);
    }
    let (left, top, right, bottom) = (r.x, r.y, r.x + r.w, r.y + r.h);
    // How far the handles of a cubic reach to look like a quarter circle.
    let k = radius * (1.0 - 0.5523);
    let mut p = PathBuilder::new();
    p.move_to(left + radius, top);
    p.line_to(right - radius, top);
    p.cubic_to(right - k, top, right, top + k, right, top + radius);
    p.line_to(right, bottom - radius);
    p.cubic_to(right, bottom - k, right - k, bottom, right - radius, bottom);
    p.line_to(left + radius, bottom);
    p.cubic_to(left + k, bottom, left, bottom - k, left, bottom - radius);
    p.line_to(left, top + radius);
    p.cubic_to(left, top + k, left + k, top, left + radius, top);
    p.close();
    p.finish()
}

impl Soft<'_> {
    fn transform(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }

    fn filled(&self, path: Option<tiny_skia::Path>, paint: Paint) {
        if let Some(path) = path {
            self.picture.borrow_mut().fill_path(&path, &paint, FillRule::Winding, self.transform(), None);
        }
    }

    fn stroked(&self, path: Option<tiny_skia::Path>, paint: Paint, width: f32) {
        if let Some(path) = path {
            let stroke = Stroke { width, ..Stroke::default() };
            self.picture.borrow_mut().stroke_path(&path, &paint, &stroke, self.transform(), None);
        }
    }
}

impl Surface for Soft<'_> {
    fn fill(&self, r: Rect, radius: f32, rgb: u32, alpha: f32) {
        self.filled(rounded(r, radius), paint(rgb, alpha));
    }

    fn outline(&self, r: Rect, radius: f32, rgb: u32, alpha: f32, width: f32) {
        self.stroked(rounded(r, radius), paint(rgb, alpha), width);
    }

    fn block(&self, r: Rect, rgb: u32, alpha: f32) {
        let mut hard = paint(rgb, alpha);
        hard.anti_alias = false;
        self.filled(rounded(r, 0.0), hard);
    }

    fn dot(&self, x: f32, y: f32, radius: f32, rgb: u32, alpha: f32) {
        self.filled(PathBuilder::from_circle(x, y, radius), paint(rgb, alpha));
    }

    fn ring(&self, x: f32, y: f32, radius: f32, rgb: u32, alpha: f32, width: f32) {
        self.stroked(PathBuilder::from_circle(x, y, radius), paint(rgb, alpha), width);
    }

    fn line(&self, a: (f32, f32), b: (f32, f32), rgb: u32, alpha: f32, width: f32) {
        let mut p = PathBuilder::new();
        p.move_to(a.0, a.1);
        p.line_to(b.0, b.1);
        self.stroked(p.finish(), paint(rgb, alpha), width);
    }

    fn text(&self, s: &str, font: Font, r: Rect, rgb: u32, align: Align) {
        let face = self.fonts.used[font as usize];
        let letters = &self.fonts.faces[face];
        let px = font.style().0 * self.scale;
        let advance = |c: char| letters.metrics(c, px).advance_width;

        // Cut to fit, leaving room for the "…".
        let room = r.w * self.scale;
        let mut shown: Vec<char> = s.chars().filter(|c| !c.is_control()).collect();
        let mut width: f32 = shown.iter().map(|&c| advance(c)).sum();
        if width > room {
            let more = advance('…');
            while width + more > room {
                let Some(c) = shown.pop() else { break };
                width -= advance(c);
            }
            shown.push('…');
            width += more;
        }

        let (ascent, descent) =
            letters.horizontal_line_metrics(px).map_or((px * 0.8, -px * 0.2), |m| (m.ascent, m.descent));
        let baseline = (r.y * self.scale + (r.h * self.scale - (ascent - descent)) / 2.0 + ascent).round();
        let mut pen = r.x * self.scale
            + match align {
                Align::Left => 0.0,
                Align::Center => (room - width) / 2.0,
                Align::Right => room - width,
            };

        let mut picture = self.picture.borrow_mut();
        let (wide, high) = (picture.width() as i32, picture.height() as i32);
        // Nothing is drawn outside the box.
        let columns = ((r.x * self.scale) as i32).max(0)..((r.x + r.w) * self.scale).ceil().min(wide as f32) as i32;
        let rows = ((r.y * self.scale) as i32).max(0)..((r.y + r.h) * self.scale).ceil().min(high as f32) as i32;
        let pixels = picture.data_mut();
        let mut cache = self.fonts.cache.borrow_mut();
        for c in shown {
            let index = letters.lookup_glyph_index(c);
            let (m, coverage) =
                cache.entry((face, index, px.to_bits())).or_insert_with(|| letters.rasterize_indexed(index, px));
            let left = pen.round() as i32 + m.xmin;
            let top = baseline as i32 - m.ymin - m.height as i32;
            for (i, &a) in coverage.iter().enumerate() {
                let x = left + (i % m.width.max(1)) as i32;
                let y = top + (i / m.width.max(1)) as i32;
                if a == 0 || !columns.contains(&x) || !rows.contains(&y) {
                    continue;
                }
                let at = (y * wide + x) as usize * 4;
                for (channel, shift) in [(0, 16), (1, 8), (2, 0)] {
                    let new = (rgb >> shift) & 0xFF;
                    let old = u32::from(pixels[at + channel]);
                    pixels[at + channel] = ((new * u32::from(a) + old * (255 - u32::from(a))) / 255) as u8;
                }
            }
            pen += m.advance_width;
        }
    }
}

/// Paint a frame to fill the picture, then anything `over` adds on top.
pub fn draw(picture: &mut Pixmap, fonts: &Fonts, frame: &Frame, over: impl FnOnce(&dyn Surface, f32)) -> Vec<Hit> {
    let channel = |shift: u32| (BG >> shift) as u8;
    picture.fill(Color::from_rgba8(channel(16), channel(8), channel(0), 255));
    let scale = picture.height() as f32 / DESIGN_HEIGHT;
    let width = picture.width() as f32 / scale;
    let soft = Soft { picture: RefCell::new(picture), scale, fonts };
    let hits = render::draw(&soft, width, frame);
    over(&soft, width);
    hits
}

/// `--render`: one frame of the real panel saved as a PNG, with no window.
pub fn snapshot(path: &str, demo: bool) -> Result<(), String> {
    let mut cfg = crate::config::Config::load();
    cfg.demo |= demo;
    let data = crate::settled(&cfg);
    let fonts = Fonts::load()?;
    let mut picture = Pixmap::new(1920, 440).ok_or("no memory for the picture")?;
    let mut panel = Panel::new();
    // The workers drop in when first seen, so look again once they have landed.
    panel.frame(&data);
    std::thread::sleep(std::time::Duration::from_secs(1));
    draw(&mut picture, &fonts, &panel.frame(&data), |_, _| {});
    picture.save_png(path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_text_that_stays_in_its_box() {
        let fonts = Fonts::load().expect("this system has fonts");
        let mut picture = Pixmap::new(400, 440).unwrap();
        let soft = Soft { picture: RefCell::new(&mut picture), scale: 1.0, fonts: &fonts };
        let area = Rect { x: 20.0, y: 20.0, w: 100.0, h: 40.0 };
        soft.text("A title far too long for the box it is given", Font::Title, area, 0xFFFFFF, Align::Left);
        let lit: Vec<(usize, usize)> =
            picture.pixels().iter().enumerate().filter(|(_, p)| p.red() > 0).map(|(i, _)| (i % 400, i / 400)).collect();
        assert!(lit.len() > 100);
        assert!(lit.iter().all(|&(x, y)| (20..120).contains(&x) && (20..60).contains(&y)));
    }
}
