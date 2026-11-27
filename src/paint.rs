//! Painting into an RGB canvas: backgrounds, solid borders, and text as the
//! Box font's squares, with analytic anti-aliasing at fractional edges.

use crate::css::Color;
use crate::dom::Dom;
use crate::layout::{Layout, Rect, VIEWPORT_H, VIEWPORT_W};
use crate::style::Style;

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Canvas {
    pub fn new(w: usize, h: usize, bg: Color) -> Canvas {
        let mut px = Vec::with_capacity(w * h * 3);
        for _ in 0..w * h {
            px.extend_from_slice(&[bg.r, bg.g, bg.b]);
        }
        Canvas { w, h, px }
    }

    pub fn fill(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: Color) {
        if c.a == 0 || x1 <= x0 || y1 <= y0 {
            return;
        }
        let cover = |p: usize, a: f32, b: f32| -> f32 { ((p as f32 + 1.0).min(b) - (p as f32).max(a)).clamp(0.0, 1.0) };
        let px0 = x0.max(0.0).floor() as usize;
        let py0 = y0.max(0.0).floor() as usize;
        let px1 = (x1.ceil().max(0.0) as usize).min(self.w);
        let py1 = (y1.ceil().max(0.0) as usize).min(self.h);
        for py in py0..py1 {
            let cy = cover(py, y0, y1);
            for pxi in px0..px1 {
                let a = cover(pxi, x0, x1) * cy * (c.a as f32 / 255.0);
                if a <= 0.0 {
                    continue;
                }
                let i = (py * self.w + pxi) * 3;
                for (k, v) in [c.r, c.g, c.b].into_iter().enumerate() {
                    let old = self.px[i + k] as f32;
                    self.px[i + k] = (old + (v as f32 - old) * a).round() as u8;
                }
            }
        }
    }

    fn rect(&mut self, r: Rect, c: Color) {
        self.fill(r.x, r.y, r.x + r.w, r.y + r.h, c);
    }

    fn borders(&mut self, r: Rect, s: &Style) {
        let [t, rt, b, l] = s.border;
        let c = s.border_color;
        self.fill(r.x, r.y, r.x + r.w, r.y + t, c[0]);
        self.fill(r.x, r.y + r.h - b, r.x + r.w, r.y + r.h, c[2]);
        self.fill(r.x, r.y + t, r.x + l, r.y + r.h - b, c[3]);
        self.fill(r.x + r.w - rt, r.y + t, r.x + r.w, r.y + r.h - b, c[1]);
    }
}

pub fn paint(dom: &Dom, styles: &[Style], layout: &Layout) -> Canvas {
    // the root background covers the whole canvas; if <html> has none, <body>'s is used instead
    let body = dom.find(0, "body");
    let mut propagated_from = None;
    let mut bg = styles[0].background;
    if bg.a == 0 {
        if let Some(b) = body {
            bg = styles[b].background;
            propagated_from = Some(b);
        }
    } else {
        propagated_from = Some(0);
    }
    let white = Color { r: 255, g: 255, b: 255, a: 255 };
    let mut canvas = Canvas::new(VIEWPORT_W as usize, VIEWPORT_H as usize, white);
    canvas.fill(0.0, 0.0, VIEWPORT_W, VIEWPORT_H, bg);

    for &n in &layout.blocks {
        let Some(r) = layout.rects[n] else { continue };
        if Some(n) != propagated_from {
            canvas.rect(r, styles[n].background);
        }
        canvas.borders(r, &styles[n]);
    }
    for &(n, r) in &layout.inline_frags {
        canvas.rect(r, styles[n].background);
        canvas.borders(r, &styles[n]);
    }
    for t in &layout.texts {
        let s = &styles[t.node];
        let fs = s.font_size;
        let mut x = t.x;
        for ch in t.text.chars() {
            if ch != ' ' && ch != '\u{a0}' {
                canvas.fill(x, t.baseline - 0.8 * fs, x + fs, t.baseline + 0.2 * fs, s.color);
            }
            x += fs;
        }
    }
    canvas
}
