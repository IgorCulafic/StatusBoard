//! Draws the panel into a picture in memory, for systems without Direct2D.
//! Shapes come from `tiny-skia`, letters from a font already on the system.

use crate::panel::Panel;
use crate::render::{self, Align, BG, Drawn, Font, Frame, Rect, Space, Surface};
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
pub fn draw(
    picture: &mut Pixmap,
    fonts: &Fonts,
    space: &Space,
    frame: &Frame,
    over: impl FnOnce(&dyn Surface),
) -> Drawn {
    let channel = |shift: u32| (BG >> shift) as u8;
    picture.fill(Color::from_rgba8(channel(16), channel(8), channel(0), 255));
    let soft = Soft { picture: RefCell::new(picture), scale: space.scale, fonts };
    let drawn = render::draw(&soft, space, frame);
    over(&soft);
    drawn
}

/// `--render`: one frame of the real panel for each size, saved as a PNG, with
/// no window. The size is added to the file name if there are several.
pub fn snapshot(path: &str, demo: bool, view: Option<&str>, sizes: &[(u32, u32)]) -> Result<(), String> {
    let mut cfg = crate::config::Config::load();
    cfg.demo |= demo;
    let data = crate::settled(&cfg);
    let fonts = Fonts::load()?;
    let mut panel = Panel::new();
    panel.view = render::View::from_name(view.unwrap_or(&cfg.view));
    // The workers drop in when first seen, so look again once they have landed.
    panel.frame(&data);
    std::thread::sleep(std::time::Duration::from_secs(1));
    for &(width, height) in sizes {
        let mut picture = Pixmap::new(width, height).ok_or("that is not a size for a picture")?;
        let space = Space::of(width, height, 1.0, cfg.text_size);
        draw(&mut picture, &fonts, &space, &panel.frame(&data), |_| {});
        let path = match sizes {
            [_] => path.to_string(),
            _ => format!("{}-{width}x{height}.png", path.trim_end_matches(".png")),
        };
        picture.save_png(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Agent, Computer, Job, Kind, Meters, Service, Session, Snapshot, State, THIS, Target};
    use crate::render::View;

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

    /// A panel with this many of everything, all of which can be clicked.
    fn busy(sessions: usize, jobs: usize, computers: usize) -> Snapshot {
        let on = |i: usize| if i % computers == 0 { THIS.to_string() } else { format!("c{}", i % computers) };
        let target = |kind: &str, i: usize| Target::Open(format!("{kind}{i}"));
        let states = [State::Waiting, State::Working, State::Done, State::Idle];
        let agents = [Agent::Claude, Agent::Gpt, Agent::Grok];
        let meters = Meters {
            cpu: 100.0,
            cpu_temp: Some(101.0),
            ram_used: 128 << 30,
            gpu: Some(100.0),
            vram_used: 23 << 30,
            vram_total: 24 << 30,
            gpu_temp: Some(88),
            gpu_watts: Some(450.0),
            history: (0..90).map(|i| [0.5 + 0.5 * (i as f32 / 9.0).sin(); 4]).collect(),
        };
        let mut s = Snapshot {
            sessions: (0..sessions)
                .map(|i| Session {
                    on: on(i),
                    target: target("s", i),
                    agent: agents[i % 3],
                    id: format!("s{i}"),
                    title: format!("Session {i} with a rather long title that goes on"),
                    folder: "a-folder".into(),
                    state: states[i % 4],
                    activity: "Running: cargo build --release --target x86_64".into(),
                    since_ms: crate::model::now_ms() - 5_000_000,
                    took_ms: Some(754_000),
                    agents: 0,
                })
                .collect(),
            jobs: (0..jobs)
                .map(|i| Job {
                    on: on(i),
                    target: target("j", i),
                    agent: Agent::Other,
                    kind: Kind::Work,
                    server: "",
                    title: format!("Video encode · holiday-{i}-final.mp4"),
                    detail: "for a session with a long name · 3 processes".into(),
                    state: State::Working,
                    since_ms: crate::model::now_ms() - 400_000,
                    progress: Some(0.4),
                    cpu: Some(100.0),
                    gpu: Some(100.0),
                })
                .collect(),
            services: (0..2)
                .map(|i| Service {
                    on: THIS.into(),
                    target: target("v", i),
                    agent: Agent::Qwen,
                    name: "llama.cpp".into(),
                    busy: i == 0,
                    detail: "Qwen3-30B-Q4_K_M".into(),
                })
                .collect(),
            computers: (0..computers)
                .map(|i| Computer {
                    id: on(i),
                    name: format!("COMPUTER-{i}"),
                    away: (i == 2).then_some(0),
                    meters: meters.clone(),
                })
                .collect(),
            ..Snapshot::default()
        };
        s.sort();
        s
    }

    /// With `LAYOUTS=<folder>` it also saves what it drew.
    #[test]
    fn nothing_overlaps_or_leaves_the_panel() {
        let save = std::env::var("LAYOUTS").ok();
        let fonts = Fonts::load().expect("this system has fonts");
        let sizes = [
            (1920, 440), (1280, 293), (1480, 320), (1920, 200), (1280, 150), (2560, 290), (320, 1040), (400, 1040),
            (520, 1040), (360, 700), (1080, 1920), (440, 1920), (1920, 1080), (1280, 720), (1024, 768), (800, 900),
            (2560, 1080), (3840, 1100),
        ];
        for (sessions, jobs, computers) in [(0, 0, 1), (3, 2, 1), (14, 11, 1), (5, 4, 2), (14, 11, 3), (14, 11, 9)] {
            let data = busy(sessions, jobs, computers);
            for (width, height) in sizes {
                for view in [View::Auto, View::All, View::One("c1".into())] {
                    let mut panel = Panel::new();
                    panel.view = view.clone();
                    let space = Space::of(width, height, 1.0, 1.0);
                    let mut picture = Pixmap::new(width, height).unwrap();
                    let drawn = draw(&mut picture, &fonts, &space, &panel.frame(&data), |_| {});
                    let case = format!("{width}x{height} {sessions}-{jobs}-{computers} {view:?}");
                    if let Some(folder) = &save {
                        let name = case.replace([' ', '"', '(', ')'], "-");
                        picture.save_png(format!("{folder}/{name}.png")).unwrap();
                    }
                    for (i, hit) in drawn.hits.iter().enumerate() {
                        let (x, y, w, h) = hit.area;
                        let inside = x >= 0.0 && y >= 0.0 && x + w <= space.width && y + h <= space.height;
                        assert!(inside && w > 30.0 && h > 15.0, "{case}: {:?} at {:?}", hit.target, hit.area);
                        for other in &drawn.hits[..i] {
                            let (ox, oy, ow, oh) = other.area;
                            // A hair's breadth is rounding.
                            let apart = x + 0.5 >= ox + ow || ox + 0.5 >= x + w || y + 0.5 >= oy + oh || oy + 0.5 >= y + h;
                            assert!(apart, "{case}: {:?} {:?} over {:?} {:?}", hit.target, hit.area, other.target, other.area);
                        }
                    }
                    for list in &drawn.lists {
                        let a = list.area;
                        assert!(a.w > 200.0 && a.y + a.h <= space.height, "{case}: {list:?}");
                    }
                }
            }
        }
    }
}
