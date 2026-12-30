//! Draws the panel with Direct2D and DirectWrite.

use crate::render::{self, Align, BG, DESIGN_HEIGHT, Font, Frame, Hit, Rect, Surface, TEXT};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D_SIZE_U, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory,
    IDWriteTextFormat,
};
use windows::core::{Result, w};
use windows_numerics::Vector2;

fn color(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a: alpha,
    }
}

fn area(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }
}

pub struct Renderer {
    d2d: ID2D1Factory,
    target: Option<(ID2D1HwndRenderTarget, ID2D1SolidColorBrush)>,
    /// One per `Font`, in the order of `Font::ALL`.
    fonts: Vec<IDWriteTextFormat>,
}

struct Screen<'a> {
    rt: &'a ID2D1HwndRenderTarget,
    brush: &'a ID2D1SolidColorBrush,
    fonts: &'a [IDWriteTextFormat],
}

impl Screen<'_> {
    fn paint(&self, rgb: u32, alpha: f32) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color(rgb, alpha)) };
        self.brush
    }
}

impl Surface for Screen<'_> {
    fn fill(&self, r: Rect, radius: f32, rgb: u32, alpha: f32) {
        let rr = D2D1_ROUNDED_RECT { rect: area(r), radiusX: radius, radiusY: radius };
        unsafe { self.rt.FillRoundedRectangle(&rr, self.paint(rgb, alpha)) };
    }

    fn outline(&self, r: Rect, radius: f32, rgb: u32, alpha: f32, width: f32) {
        let rr = D2D1_ROUNDED_RECT { rect: area(r), radiusX: radius, radiusY: radius };
        unsafe { self.rt.DrawRoundedRectangle(&rr, self.paint(rgb, alpha), width, None) };
    }

    fn block(&self, r: Rect, rgb: u32, alpha: f32) {
        unsafe {
            self.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            self.rt.FillRectangle(&area(r), self.paint(rgb, alpha));
            self.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    fn dot(&self, x: f32, y: f32, radius: f32, rgb: u32, alpha: f32) {
        let e = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: radius, radiusY: radius };
        unsafe { self.rt.FillEllipse(&e, self.paint(rgb, alpha)) };
    }

    fn ring(&self, x: f32, y: f32, radius: f32, rgb: u32, alpha: f32, width: f32) {
        let e = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: radius, radiusY: radius };
        unsafe { self.rt.DrawEllipse(&e, self.paint(rgb, alpha), width, None) };
    }

    fn line(&self, a: (f32, f32), b: (f32, f32), rgb: u32, alpha: f32, width: f32) {
        let (p0, p1) = (Vector2 { X: a.0, Y: a.1 }, Vector2 { X: b.0, Y: b.1 });
        unsafe { self.rt.DrawLine(p0, p1, self.paint(rgb, alpha), width, None) };
    }

    fn text(&self, s: &str, font: Font, r: Rect, rgb: u32, align: Align) {
        let wide: Vec<u16> = s.encode_utf16().collect();
        let font = &self.fonts[font as usize];
        let align = match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        unsafe {
            let _ = font.SetTextAlignment(align);
            self.rt.DrawText(
                &wide,
                font,
                &area(r),
                self.paint(rgb, 1.0),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

impl Renderer {
    pub fn new() -> Result<Renderer> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let font = |font: Font| -> Result<IDWriteTextFormat> {
                let (size, weight) = font.style();
                let f = dw.CreateTextFormat(
                    w!("Segoe UI"),
                    None,
                    DWRITE_FONT_WEIGHT(weight.into()),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-us"),
                )?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                let trimming =
                    DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                let ellipsis = dw.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&trimming, &ellipsis)?;
                Ok(f)
            };
            let fonts = Font::ALL.into_iter().map(font).collect::<Result<Vec<_>>>()?;
            Ok(Renderer { d2d, target: None, fonts })
        }
    }

    /// Forget the render target, e.g. after the window changed size or screen.
    pub fn reset(&mut self) {
        self.target = None;
    }

    fn create_target(&mut self, hwnd: HWND, width: u32, height: u32) -> Result<()> {
        let dpi = 96.0 * height as f32 / DESIGN_HEIGHT;
        let props = D2D1_RENDER_TARGET_PROPERTIES { dpiX: dpi, dpiY: dpi, ..Default::default() };
        let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width, height },
            ..Default::default()
        };
        unsafe {
            let rt = self.d2d.CreateHwndRenderTarget(&props, &hprops)?;
            let brush = rt.CreateSolidColorBrush(&color(TEXT, 1.0), None)?;
            self.target = Some((rt, brush));
        }
        Ok(())
    }

    /// Paint a frame and say what in it can be clicked.
    pub fn draw(&mut self, hwnd: HWND, width: u32, height: u32, frame: &Frame) -> Vec<Hit> {
        if width == 0 || height == 0 {
            return Vec::new();
        }
        if self.target.is_none() && self.create_target(hwnd, width, height).is_err() {
            return Vec::new();
        }
        let Some((rt, brush)) = &self.target else { return Vec::new() };
        let screen = Screen { rt, brush, fonts: &self.fonts };
        let design_width = width as f32 * DESIGN_HEIGHT / height as f32;
        let (hits, failed) = unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&color(BG, 1.0)));
            let hits = render::draw(&screen, design_width, frame);
            (hits, rt.EndDraw(None, None).is_err())
        };
        if failed {
            self.target = None;
        }
        hits
    }
}
