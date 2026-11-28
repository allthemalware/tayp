//! Drawing in the style of the VHS-Phys schematic: phosphor lines with a glow on a dark screen,
//! monospace capitals, scanlines and a vignette. Everything is laid out in logical pixels and
//! drawn at the window's scale.

use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, StrokeDash, Transform};

/// The schematic's palette (`python/vhsgui/schematic/layout.json`).
pub const BG: (u8, u8, u8) = (0x01, 0x08, 0x04);
const FAINT: (u8, u8, u8) = (0x0e, 0x4a, 0x22);
const DIM: (u8, u8, u8) = (0x1c, 0x9a, 0x45);
const NORM: (u8, u8, u8) = (0x39, 0xff, 0x6e);
const HOT: (u8, u8, u8) = (0xd8, 0xff, 0xe3);
const WARN: (u8, u8, u8) = (0xff, 0xb3, 0x47);
/// Glow strokes under each line: (width, opacity).
const GLOW: [(f32, f32); 3] = [(9.0, 0.05), (5.0, 0.13), (2.6, 0.32)];
/// Line widths: hair, thin, bold.
const WIDTHS: [f32; 3] = [1.0, 1.6, 2.6];
/// Scanline period (logical px) and darkening, vignette strength.
const SCANLINE_PERIOD: f32 = 3.0;
const SCANLINE_ALPHA: f32 = 0.16;
const VIGNETTE: f32 = 0.35;
/// Text: size and letter spacing, logical px.
pub const FONT_SIZE: f32 = 12.0;
const TRACKING: f32 = 0.6;

static FONT_BYTES: &[u8] = include_bytes!("../../assets/DejaVuSansMono.ttf");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Faint,
    Dim,
    Norm,
    Hot,
    Warn,
}

impl Tier {
    fn rgb(self) -> (u8, u8, u8) {
        match self {
            Tier::Faint => FAINT,
            Tier::Dim => DIM,
            Tier::Norm => NORM,
            Tier::Hot => HOT,
            Tier::Warn => WARN,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    Hair,
    Thin,
    Bold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Centre,
    Right,
}

pub struct Canvas {
    pub pix: Pixmap,
    pub scale: f32,
    font: Font,
    glyphs: HashMap<(char, u32), (Metrics, Vec<u8>)>,
    /// Per-pixel brightness of the scanlines and the vignette, 0..=256.
    shade: Vec<u16>,
}

fn paint(tier: Tier, alpha: f32) -> Paint<'static> {
    let (r, g, b) = tier.rgb();
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
    p.anti_alias = true;
    p
}

impl Canvas {
    /// A canvas of `width` x `height` logical pixels at `scale`.
    pub fn new(width: f32, height: f32, scale: f32) -> Self {
        let (w, h) = ((width * scale).round().max(1.0) as u32, (height * scale).round().max(1.0) as u32);
        let font = Font::from_bytes(FONT_BYTES, FontSettings::default()).expect("the embedded font loads");
        let mut shade = vec![256u16; (w * h) as usize];
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        let rmax = (cx * cx + cy * cy).sqrt();
        let period = (SCANLINE_PERIOD * scale).max(2.0);
        for y in 0..h {
            let line = if (y as f32 % period) < scale.max(1.0) { 1.0 - SCANLINE_ALPHA } else { 1.0 };
            for x in 0..w {
                let r = (((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt() / rmax).min(1.0);
                // dark only towards the corners, as the schematic's radial gradient
                let v = if r < 0.78 { 1.0 } else { 1.0 - VIGNETTE * ((r - 0.78) / 0.22) };
                shade[(y * w + x) as usize] = (line * v * 256.0).round() as u16;
            }
        }
        Self { pix: Pixmap::new(w, h).expect("a non-empty canvas"), scale, font, glyphs: HashMap::new(), shade }
    }

    fn t(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }

    pub fn clear(&mut self) {
        self.pix.fill(Color::from_rgba8(BG.0, BG.1, BG.2, 255));
    }

    /// A line with the phosphor's glow under it.
    pub fn stroke(&mut self, path: &Path, tier: Tier, width: Width, glow: bool, dash: Option<(f32, f32)>) {
        let w = WIDTHS[width as usize];
        let t = self.t();
        let dash = dash.and_then(|(on, off)| StrokeDash::new(vec![on, off], 0.0));
        if glow {
            for (gw, ga) in GLOW {
                let s = Stroke { width: gw * w / WIDTHS[1], line_cap: LineCap::Round, line_join: LineJoin::Round, dash: dash.clone(), ..Default::default() };
                self.pix.stroke_path(path, &paint(tier, ga), &s, t, None);
            }
        }
        let s = Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, dash, ..Default::default() };
        self.pix.stroke_path(path, &paint(tier, 1.0), &s, t, None);
    }

    pub fn fill(&mut self, path: &Path, tier: Tier, alpha: f32) {
        let t = self.t();
        self.pix.fill_path(path, &paint(tier, alpha), FillRule::Winding, t, None);
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, tier: Tier, alpha: f32) {
        if let Some(r) = Rect::from_xywh(x, y, w.max(0.01), h.max(0.01)) {
            let t = self.t();
            self.pix.fill_rect(r, &paint(tier, alpha), t, None);
        }
    }

    /// A straight line.
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, tier: Tier, width: Width, glow: bool) {
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(p) = pb.finish() {
            self.stroke(&p, tier, width, glow, None);
        }
    }

    pub fn circle(&mut self, x: f32, y: f32, r: f32, tier: Tier, width: Width, glow: bool) {
        if let Some(p) = PathBuilder::from_circle(x, y, r.max(0.1)) {
            self.stroke(&p, tier, width, glow, None);
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, tier: Tier, width: Width, glow: bool) {
        if let Some(r) = Rect::from_xywh(x, y, w, h) {
            let p = PathBuilder::from_rect(r);
            self.stroke(&p, tier, width, glow, None);
        }
    }

    fn glyph(&mut self, c: char, px: f32) -> &(Metrics, Vec<u8>) {
        let key = (c, (px * 10.0).round() as u32);
        let font = &self.font;
        self.glyphs.entry(key).or_insert_with(|| font.rasterize(c, px))
    }

    /// Width of `s` at `size` (logical px).
    pub fn text_width(&mut self, s: &str, size: f32) -> f32 {
        let px = size * self.scale;
        let mut w = 0.0;
        for c in s.chars() {
            w += self.glyph(c, px).0.advance_width / self.scale + TRACKING;
        }
        (w - TRACKING).max(0.0)
    }

    /// Draw `s` with its baseline at `y` (logical px); returns its width.
    pub fn text(&mut self, s: &str, x: f32, y: f32, size: f32, tier: Tier, align: Align) -> f32 {
        let width = self.text_width(s, size);
        let x0 = match align {
            Align::Left => x,
            Align::Centre => x - width / 2.0,
            Align::Right => x - width,
        };
        let (r, g, b) = tier.rgb();
        let scale = self.scale;
        let px = size * scale;
        let (pw, ph) = (self.pix.width() as i32, self.pix.height() as i32);
        let mut pen = x0 * scale;
        let base = (y * scale).round() as i32;
        for c in s.chars() {
            let (m, bitmap) = {
                let (m, b) = self.glyph(c, px);
                (*m, b.clone())
            };
            let gx = (pen + m.xmin as f32).round() as i32;
            let gy = base - m.ymin - m.height as i32;
            let data = self.pix.data_mut();
            for j in 0..m.height as i32 {
                let yy = gy + j;
                if yy < 0 || yy >= ph {
                    continue;
                }
                for i in 0..m.width as i32 {
                    let xx = gx + i;
                    if xx < 0 || xx >= pw {
                        continue;
                    }
                    let a = bitmap[(j * m.width as i32 + i) as usize] as u32;
                    if a == 0 {
                        continue;
                    }
                    let o = ((yy * pw + xx) * 4) as usize;
                    for (k, c) in [r, g, b].iter().enumerate() {
                        let d = data[o + k] as u32;
                        data[o + k] = ((*c as u32 * a + d * (255 - a)) / 255) as u8;
                    }
                    data[o + 3] = 255;
                }
            }
            pen += m.advance_width + TRACKING * scale;
        }
        width
    }

    /// The finished frame for the window: 0RGB words with the scanlines and the vignette.
    pub fn present(&self, out: &mut [u32]) {
        let data = self.pix.data();
        for (i, o) in out.iter_mut().enumerate().take(self.shade.len()) {
            let s = self.shade[i] as u32;
            let (r, g, b) = (data[4 * i] as u32 * s >> 8, data[4 * i + 1] as u32 * s >> 8, data[4 * i + 2] as u32 * s >> 8);
            *o = (r << 16) | (g << 8) | b;
        }
    }
}
