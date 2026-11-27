//! Block and inline layout.
//!
//! Supported: normal-flow block boxes with width/height/margin/padding/border,
//! auto margins, box-sizing, margin collapsing between siblings and between a
//! parent and its first/last child, anonymous blocks around inline runs, and
//! inline formatting with white-space collapsing, greedy line breaking,
//! <br>, nested inline boxes with horizontal margin/border/padding, baseline
//! alignment of mixed font sizes, line-height and text-align.
//!
//! Not supported yet (the check measures each): floats, positioning,
//! inline-block, flexbox, empty blocks whose margins collapse through,
//! vertical-align other than baseline, tables.

use crate::dom::{Dom, Kind};
use crate::style::{Align, Display, Len, Style, WhiteSpace};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn union(self, o: Rect) -> Rect {
        let x0 = self.x.min(o.x);
        let y0 = self.y.min(o.y);
        let x1 = (self.x + self.w).max(o.x + o.w);
        let y1 = (self.y + self.h).max(o.y + o.h);
        Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
    }
}

#[derive(Debug, Clone)]
pub struct TextRun {
    pub node: usize,
    pub x: f32,
    pub baseline: f32,
    pub text: String,
}

/// Output of layout, all in page coordinates.
#[derive(Debug, Default)]
pub struct Layout {
    /// Border box of every element that generates a box (inline elements: the
    /// union of their fragments). None for display:none and text nodes.
    pub rects: Vec<Option<Rect>>,
    /// Block-level boxes in tree order, for painting.
    pub blocks: Vec<usize>,
    /// Fragments of inline elements, in order, for painting.
    pub inline_frags: Vec<(usize, Rect)>,
    pub texts: Vec<TextRun>,
}

pub const VIEWPORT_W: f32 = 800.0;
pub const VIEWPORT_H: f32 = 600.0;

/// Chrome lays out in LayoutUnits of 1/64 px.
fn snap(v: f32) -> f32 {
    (v * 64.0).round() / 64.0
}

#[derive(Debug, Clone, Copy, Default)]
struct Strut {
    pos: f32,
    neg: f32,
}

impl Strut {
    fn of(m: f32) -> Strut {
        let mut s = Strut::default();
        s.add(m);
        s
    }
    fn add(&mut self, m: f32) {
        if m >= 0.0 {
            self.pos = self.pos.max(m);
        } else {
            self.neg = self.neg.min(m);
        }
    }
    fn merge(&mut self, o: Strut) {
        self.pos = self.pos.max(o.pos);
        self.neg = self.neg.min(o.neg);
    }
    fn value(self) -> f32 {
        self.pos + self.neg
    }
}

/// A laid-out piece, positioned relative to its parent's border-box origin.
#[derive(Debug)]
enum Frag {
    Block { node: usize, x: f32, y: f32, w: f32, h: f32, children: Vec<Frag> },
    /// Line content of one block container (or anonymous block).
    Lines { x: f32, y: f32, inlines: Vec<(usize, Rect)>, texts: Vec<TextRun> },
}

impl Frag {
    fn set_pos(&mut self, nx: f32, ny: f32) {
        match self {
            Frag::Block { x, y, .. } | Frag::Lines { x, y, .. } => {
                *x = nx;
                *y = ny;
            }
        }
    }
}

struct BlockOut {
    frag: Frag,
    margin_left: f32,
    height: f32,
    top: Strut,
    bottom: Strut,
}

struct Ctx<'a> {
    dom: &'a Dom,
    styles: &'a [Style],
}

pub fn layout(dom: &Dom, styles: &[Style]) -> Layout {
    let ctx = Ctx { dom, styles };
    let root = ctx.layout_block(0, VIEWPORT_W, Some(VIEWPORT_H), true);
    let mut frag = root.frag;
    // the root's margins don't collapse with anything outside it
    frag.set_pos(root.margin_left, root.top.value());
    let mut out = Layout { rects: vec![None; dom.nodes.len()], ..Default::default() };
    flatten(&frag, 0.0, 0.0, &mut out);
    out
}

fn flatten(f: &Frag, ox: f32, oy: f32, out: &mut Layout) {
    match f {
        Frag::Block { node, x, y, w, h, children } => {
            let (ax, ay) = (ox + x, oy + y);
            out.rects[*node] = Some(Rect { x: ax, y: ay, w: *w, h: *h });
            out.blocks.push(*node);
            for c in children {
                flatten(c, ax, ay, out);
            }
        }
        Frag::Lines { x, y, inlines, texts } => {
            let (ax, ay) = (ox + x, oy + y);
            for (node, r) in inlines {
                let r = Rect { x: r.x + ax, y: r.y + ay, ..*r };
                out.rects[*node] = Some(match out.rects[*node] {
                    Some(prev) if prev.w > 0.0 || prev.h > 0.0 => if r.w > 0.0 || r.h > 0.0 { prev.union(r) } else { prev },
                    _ => r,
                });
                out.inline_frags.push((*node, r));
            }
            for t in texts {
                out.texts.push(TextRun { x: t.x + ax, baseline: t.baseline + ay, ..t.clone() });
            }
        }
    }
}

impl<'a> Ctx<'a> {
    fn style(&self, n: usize) -> &Style {
        &self.styles[n]
    }

    fn is_collapsible_ws(&self, n: usize) -> bool {
        match &self.dom.nodes[n].kind {
            Kind::Text(t) => self.style(n).white_space != WhiteSpace::Pre && t.chars().all(|c| c.is_ascii_whitespace()),
            _ => false,
        }
    }

    fn layout_block(&self, node: usize, cw: f32, cb_h: Option<f32>, is_root: bool) -> BlockOut {
        let s = self.style(node);
        let pad: Vec<f32> = s.padding.iter().map(|p| snap(p.or_zero(cw))).collect();
        let b = s.border;
        let (pt, pr, pb, pl) = (pad[0], pad[1], pad[2], pad[3]);
        let (bt, br, bb, bl) = (b[0], b[1], b[2], b[3]);
        let mut ml = s.margin[3].resolve(cw).map(snap);
        let mr = s.margin[1].resolve(cw).map(snap);
        let mt = snap(s.margin[0].or_zero(cw));
        let mbot = snap(s.margin[2].or_zero(cw));
        let edges = pl + pr + bl + br;
        let content_w = match s.width.resolve(cw) {
            None => {
                let w = cw - ml.unwrap_or(0.0) - mr.unwrap_or(0.0) - edges;
                ml = Some(ml.unwrap_or(0.0));
                w
            }
            Some(w) => {
                let w = snap(if s.border_box { (w - edges).max(0.0) } else { w });
                let rest = cw - w - edges - ml.unwrap_or(0.0) - mr.unwrap_or(0.0);
                match (ml, mr) {
                    (None, None) => {
                        let half = if rest > 0.0 { snap(rest / 2.0) } else { 0.0 };
                        ml = Some(half);
                    }
                    (None, Some(_)) => ml = Some(rest),
                    _ => {}
                }
                w
            }
        }
        .max(0.0);
        let ml = ml.unwrap_or(0.0);

        let spec_h = match s.height {
            Len::Pct(_) if cb_h.is_none() => None,
            h => h.resolve(cb_h.unwrap_or(0.0)).map(|h| snap(if s.border_box { (h - pt - pb - bt - bb).max(0.0) } else { h })),
        };

        let in_flow: Vec<usize> = self.dom.nodes[node]
            .children
            .iter()
            .copied()
            .filter(|&c| self.style(c).display != Display::None)
            .collect();
        let has_block_child = in_flow.iter().any(|&c| self.dom.tag(c).is_some() && self.style(c).display.is_block_level());

        let top_collapses = !is_root && bt == 0.0 && pt == 0.0;
        let mut top = Strut::of(mt);
        let mut children = Vec::new();
        let content_x = bl + pl;
        let content_y = bt + pt;
        let mut cursor = 0.0f32;
        let mut prev = Strut::default();
        let mut first = true;

        if has_block_child {
            let mut run: Vec<usize> = Vec::new();
            let mut i = 0;
            while i <= in_flow.len() {
                let c = in_flow.get(i).copied();
                let is_block = c.map_or(false, |c| self.dom.tag(c).is_some() && self.style(c).display.is_block_level());
                if c.is_none() || is_block {
                    // flush the inline run as an anonymous block
                    if run.iter().any(|&r| !self.is_collapsible_ws(r)) {
                        let (lines, h) = self.layout_inline(&run, node, content_w);
                        if h > 0.0 {
                            let y = if first && top_collapses { cursor } else { cursor + prev.value() };
                            let mut f = lines;
                            f.set_pos(content_x, content_y + y);
                            children.push(f);
                            cursor = y + h;
                            prev = Strut::default();
                            first = false;
                        }
                    }
                    run.clear();
                }
                match c {
                    None => break,
                    Some(c) if is_block => {
                        let child_cb_h = spec_h;
                        let r = self.layout_block(c, content_w, child_cb_h, false);
                        let y = if first && top_collapses {
                            top.merge(r.top);
                            cursor
                        } else {
                            let mut m = prev;
                            m.merge(r.top);
                            cursor + m.value()
                        };
                        let mut f = r.frag;
                        f.set_pos(content_x + r.margin_left, content_y + y);
                        children.push(f);
                        cursor = y + r.height;
                        prev = r.bottom;
                        first = false;
                    }
                    Some(c) => run.push(c),
                }
                i += 1;
            }
        } else if in_flow.iter().any(|&c| !self.is_collapsible_ws(c)) {
            let (lines, h) = self.layout_inline(&in_flow, node, content_w);
            if h > 0.0 {
                let mut f = lines;
                f.set_pos(content_x, content_y);
                children.push(f);
                cursor = h;
                first = false;
            }
        }
        let _ = first;

        let bottom_collapses = !is_root && bb == 0.0 && pb == 0.0 && spec_h.is_none();
        let (content_h, bottom) = if bottom_collapses {
            let mut m = prev;
            m.add(mbot);
            (cursor, m)
        } else {
            (cursor + prev.value(), Strut::of(mbot))
        };
        let content_h = spec_h.unwrap_or(content_h).max(0.0);
        let w = content_w + edges;
        let h = content_h + pt + pb + bt + bb;
        BlockOut {
            frag: Frag::Block { node, x: 0.0, y: 0.0, w, h, children },
            margin_left: ml,
            height: h,
            top,
            bottom,
        }
    }

    /// Lay out inline-level nodes into lines. Returns a Lines fragment
    /// (positioned by the caller) and its height.
    fn layout_inline(&self, nodes: &[usize], container: usize, avail: f32) -> (Frag, f32) {
        let mut atoms = Vec::new();
        let mut last_space = true;
        for &n in nodes {
            self.collect(n, avail, &mut atoms, &mut last_space);
        }
        let lines = break_lines(&atoms, avail);

        let cs = self.style(container);
        let mut y = 0.0f32;
        let mut inlines: Vec<(usize, Rect)> = Vec::new();
        let mut texts = Vec::new();
        let mut open: Vec<usize> = Vec::new(); // inline elements open at the start of the line
        for line in &lines {
            let line_open_at_start = open.clone();
            let has_content = line.iter().any(|a| match a {
                Atom::Word { .. } => true,
                Atom::Break(_) => true,
                Atom::Open { w, .. } | Atom::Close { w, .. } => *w > 0.0,
                Atom::Space { .. } => false,
            });
            // horizontal positions
            let mut x = 0.0f32;
            let mut xs = Vec::with_capacity(line.len());
            for a in line {
                xs.push(x);
                x += a.width();
            }
            let line_w = x;
            let shift = match cs.text_align {
                Align::Left => 0.0,
                Align::Center => snap(((avail - line_w) / 2.0).max(0.0)),
                Align::Right => (avail - line_w).max(0.0),
            };
            // vertical metrics: the container's strut plus every inline box on the line
            let mut active = line_open_at_start.clone();
            for a in line {
                if let Atom::Open { node, .. } = a {
                    active.push(*node);
                }
            }
            let (mut top, mut bottom) = leading_extent(cs);
            for &e in &active {
                let (t, b) = leading_extent(self.style(e));
                top = top.max(t);
                bottom = bottom.max(b);
            }
            let line_h = if has_content { top + bottom } else { 0.0 };
            let baseline = y + top;

            // fragments of inline elements on this line
            let mut starts: Vec<(usize, f32)> = line_open_at_start.iter().map(|&e| (e, shift)).collect();
            for (a, &ax) in line.iter().zip(&xs) {
                match a {
                    Atom::Open { node, ml, .. } => {
                        starts.push((*node, shift + ax + ml));
                        open.push(*node);
                    }
                    Atom::Close { node, mr, w, .. } => {
                        if let Some(pos) = starts.iter().rposition(|(e, _)| e == node) {
                            let (_, sx) = starts.remove(pos);
                            inlines.push((*node, self.inline_rect(*node, sx, shift + ax + w - mr, baseline)));
                        }
                        if let Some(pos) = open.iter().rposition(|e| e == node) {
                            open.remove(pos);
                        }
                    }
                    Atom::Break(Some(node)) => {
                        inlines.push((*node, self.inline_rect(*node, shift + ax, shift + ax, baseline)));
                    }
                    Atom::Word { node, text, .. } => {
                        texts.push(TextRun { node: *node, x: shift + ax, baseline, text: text.clone() });
                    }
                    _ => {}
                }
            }
            // elements still open continue on the next line
            for (e, sx) in starts {
                inlines.push((e, self.inline_rect(e, sx, shift + line_w, baseline)));
            }
            y += line_h;
        }
        (Frag::Lines { x: 0.0, y: 0.0, inlines, texts }, y)
    }

    fn inline_rect(&self, e: usize, x0: f32, x1: f32, baseline: f32) -> Rect {
        let s = self.style(e);
        let (a, d) = s.ascent_descent();
        let pt = s.padding[0].or_zero(0.0);
        let pb = s.padding[2].or_zero(0.0);
        Rect { x: x0, y: baseline - a - s.border[0] - pt, w: (x1 - x0).max(0.0), h: a + d + pt + pb + s.border[0] + s.border[2] }
    }

    fn collect(&self, n: usize, avail: f32, atoms: &mut Vec<Atom>, last_space: &mut bool) {
        let s = self.style(n);
        if s.display == Display::None {
            return;
        }
        match &self.dom.nodes[n].kind {
            Kind::Text(t) => {
                let fs = s.font_size;
                let mut word = String::new();
                let push_word = |word: &mut String, atoms: &mut Vec<Atom>| {
                    if !word.is_empty() {
                        let w = word.chars().count() as f32 * fs;
                        atoms.push(Atom::Word { node: n, text: std::mem::take(word), w });
                    }
                };
                for ch in t.chars() {
                    match s.white_space {
                        WhiteSpace::Pre => {
                            if ch == '\n' {
                                push_word(&mut word, atoms);
                                atoms.push(Atom::Break(None));
                            } else if ch == ' ' || ch == '\t' {
                                push_word(&mut word, atoms);
                                atoms.push(Atom::Space { w: fs, wrap: false });
                            } else {
                                word.push(ch);
                            }
                        }
                        _ => {
                            if ch.is_ascii_whitespace() {
                                push_word(&mut word, atoms);
                                if !*last_space {
                                    atoms.push(Atom::Space { w: fs, wrap: s.white_space == WhiteSpace::Normal });
                                }
                                *last_space = true;
                            } else {
                                word.push(ch);
                                *last_space = false;
                            }
                        }
                    }
                }
                push_word(&mut word, atoms);
            }
            Kind::Element { tag, .. } => {
                if tag == "br" {
                    atoms.push(Atom::Break(Some(n)));
                    *last_space = true;
                    return;
                }
                let ml = snap(s.margin[3].or_zero(avail));
                let mr = snap(s.margin[1].or_zero(avail));
                let pl = snap(s.padding[3].or_zero(avail));
                let pr = snap(s.padding[1].or_zero(avail));
                atoms.push(Atom::Open { node: n, w: ml + s.border[3] + pl, ml });
                for &c in &self.dom.nodes[n].children {
                    self.collect(c, avail, atoms, last_space);
                }
                atoms.push(Atom::Close { node: n, w: pr + s.border[1] + mr, mr });
            }
        }
    }
}

/// Space above and below the baseline that an inline box with this style
/// needs: ascent/descent plus half the leading, split as Chrome does
/// (the ascent side gets the floor of half the leading).
fn leading_extent(s: &Style) -> (f32, f32) {
    let (a, d) = s.ascent_descent();
    let lh = snap(s.line_height_px());
    let space = lh - (a + d);
    let top_lead = (space / 2.0).floor();
    (a + top_lead, d + (space - top_lead))
}

#[derive(Debug, Clone)]
enum Atom {
    Word { node: usize, text: String, w: f32 },
    Space { w: f32, wrap: bool },
    Open { node: usize, w: f32, ml: f32 },
    Close { node: usize, w: f32, mr: f32 },
    /// a forced break: <br> (with its node) or a newline in pre text
    Break(Option<usize>),
}

impl Atom {
    fn width(&self) -> f32 {
        match self {
            Atom::Word { w, .. } | Atom::Space { w, .. } | Atom::Open { w, .. } | Atom::Close { w, .. } => *w,
            Atom::Break(_) => 0.0,
        }
    }
}

/// Greedy line breaking at wrappable spaces. Trailing spaces on a line are
/// dropped (they hang), as are spaces at the start of a wrapped line.
fn break_lines(atoms: &[Atom], avail: f32) -> Vec<Vec<Atom>> {
    let mut lines: Vec<Vec<Atom>> = vec![Vec::new()];
    let mut line_w = 0.0f32; // width of the current line without trailing spaces
    let mut unit: Vec<Atom> = Vec::new();
    let mut unit_w = 0.0f32;
    let commit = |lines: &mut Vec<Vec<Atom>>, line_w: &mut f32, unit: &mut Vec<Atom>, unit_w: &mut f32| {
        if unit.is_empty() {
            return;
        }
        let cur = lines.last().unwrap();
        let cur_has_content = cur.iter().any(|a| matches!(a, Atom::Word { .. }));
        let trailing: f32 = cur.iter().rev().take_while(|a| matches!(a, Atom::Space { .. })).map(|a| a.width()).sum();
        let unit_has_word = unit.iter().any(|a| matches!(a, Atom::Word { .. }));
        if cur_has_content && unit_has_word && *line_w + trailing + *unit_w > avail + 0.01 {
            let cur = lines.last_mut().unwrap();
            while matches!(cur.last(), Some(Atom::Space { .. })) {
                cur.pop();
            }
            lines.push(Vec::new());
            *line_w = 0.0;
        } else {
            *line_w += trailing;
        }
        lines.last_mut().unwrap().append(unit);
        *line_w += *unit_w;
        *unit_w = 0.0;
    };
    for a in atoms {
        match a {
            Atom::Space { wrap: true, .. } => {
                commit(&mut lines, &mut line_w, &mut unit, &mut unit_w);
                lines.last_mut().unwrap().push(a.clone());
            }
            Atom::Break(_) => {
                commit(&mut lines, &mut line_w, &mut unit, &mut unit_w);
                let cur = lines.last_mut().unwrap();
                while matches!(cur.last(), Some(Atom::Space { wrap: true, .. })) {
                    cur.pop();
                }
                cur.push(a.clone());
                lines.push(Vec::new());
                line_w = 0.0;
            }
            _ => {
                unit_w += a.width();
                unit.push(a.clone());
            }
        }
    }
    commit(&mut lines, &mut line_w, &mut unit, &mut unit_w);
    let last = lines.last_mut().unwrap();
    while matches!(last.last(), Some(Atom::Space { wrap: true, .. })) {
        last.pop();
    }
    // a trailing <br> doesn't make an extra empty line
    if lines.len() > 1 && lines.last().unwrap().is_empty() {
        lines.pop();
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{html, style};

    fn rects(src: &str) -> (Dom, Layout) {
        let dom = html::parse(src);
        let css: String = (0..dom.nodes.len()).filter(|&i| dom.tag(i) == Some("style")).map(|i| dom.text_content(i)).collect();
        let styles = style::compute(&dom, &css);
        let l = layout(&dom, &styles);
        (dom, l)
    }

    fn r(dom: &Dom, l: &Layout, id: &str) -> (f32, f32, f32, f32) {
        let n = (0..dom.nodes.len()).find(|&i| dom.attr(i, "id") == Some(id)).unwrap();
        let r = l.rects[n].unwrap();
        (r.x, r.y, r.w, r.h)
    }

    // expected values below were measured in Chrome with the Box font
    #[test]
    fn body_margin_and_text() {
        let (d, l) = rects("<div id=a style='font-size:16px'><span id=s1>ab cd</span></div><div id=c style='font-size:10px;line-height:2'><span id=s3>x</span> y</div><p id=p>hi</p>");
        assert_eq!(r(&d, &l, "a"), (8.0, 8.0, 784.0, 16.0));
        assert_eq!(r(&d, &l, "s1"), (8.0, 8.0, 80.0, 16.0));
        assert_eq!(r(&d, &l, "c"), (8.0, 24.0, 784.0, 20.0));
        assert_eq!(r(&d, &l, "s3"), (8.0, 29.0, 10.0, 10.0));
        assert_eq!(r(&d, &l, "p"), (8.0, 60.0, 784.0, 16.0));
    }

    #[test]
    fn sibling_margins_collapse() {
        let (d, l) = rects("<div id=a style='margin-bottom:30px'>x</div><div id=b style='margin-top:-10px'>y</div>");
        assert_eq!(r(&d, &l, "b").1, 8.0 + 16.0 + 20.0);
    }

    #[test]
    fn wraps_and_aligns() {
        let (d, l) = rects("<div id=a style='width:100px;text-align:right'>aaa bbb ccc</div>");
        assert_eq!(r(&d, &l, "a"), (8.0, 8.0, 100.0, 48.0));
        let t = &l.texts;
        assert_eq!((t[0].x, t[1].x, t[2].x), (8.0 + 52.0, 8.0 + 52.0, 8.0 + 52.0));
    }

    #[test]
    fn auto_margins_center() {
        let (d, l) = rects("<div id=a style='width:200px;margin:0 auto;padding:0 10px;border:5px solid'>x</div>");
        assert_eq!(r(&d, &l, "a"), (8.0 + (784.0 - 230.0) / 2.0, 8.0, 230.0, 26.0));
    }
}
