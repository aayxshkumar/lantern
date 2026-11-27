//! The cascade and computed values.

use crate::css::{self, Color, Combinator, Compound, Declaration, Selector, Unit, Value};
use crate::dom::{Dom, Kind};
use std::collections::HashMap;

pub const UA_CSS: &str = r#"
html, address, blockquote, body, center, dd, div, dl, dt, fieldset, figure, figcaption, footer, form,
h1, h2, h3, h4, h5, h6, header, hr, main, nav, ol, p, pre, section, article, aside, ul { display: block }
li { display: list-item }
head, script, style, title, meta, link, base, template { display: none }
body { margin: 8px }
p, blockquote, figure, dl, ul, ol, pre { margin-top: 1em; margin-bottom: 1em }
blockquote, figure { margin-left: 40px; margin-right: 40px }
ul ul, ol ul, ul ol, ol ol { margin-top: 0; margin-bottom: 0 }
dd { margin-left: 40px }
h1 { font-size: 2em; margin-top: 0.67em; margin-bottom: 0.67em }
h2 { font-size: 1.5em; margin-top: 0.83em; margin-bottom: 0.83em }
h3 { font-size: 1.17em; margin-top: 1em; margin-bottom: 1em }
h4 { margin-top: 1.33em; margin-bottom: 1.33em }
h5 { font-size: 0.83em; margin-top: 1.67em; margin-bottom: 1.67em }
h6 { font-size: 0.67em; margin-top: 2.33em; margin-bottom: 2.33em }
ul, ol { padding-left: 40px }
pre { white-space: pre }
center { text-align: center }
hr { border-style: inset; border-width: 1px; border-color: gray; margin-top: 0.5em; margin-bottom: 0.5em; margin-left: auto; margin-right: auto }
a { color: #0000ee }
"#;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Display {
    Block,
    ListItem,
    Inline,
    InlineBlock,
    Flex,
    None,
}

impl Display {
    pub fn is_block_level(self) -> bool {
        matches!(self, Display::Block | Display::ListItem | Display::Flex)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Len {
    Auto,
    Px(f32),
    Pct(f32),
}

impl Len {
    pub fn resolve(self, base: f32) -> Option<f32> {
        match self {
            Len::Auto => None,
            Len::Px(v) => Some(v),
            Len::Pct(p) => Some(base * p / 100.0),
        }
    }
    pub fn or_zero(self, base: f32) -> f32 {
        self.resolve(base).unwrap_or(0.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineHeight {
    Normal,
    Number(f32),
    Px(f32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WhiteSpace {
    Normal,
    Pre,
    NoWrap,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Float {
    None,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Position {
    Static,
    Relative,
    Absolute,
    Fixed,
}

#[derive(Debug, Clone)]
pub struct Style {
    pub display: Display,
    pub float: Float,
    pub position: Position,
    pub width: Len,
    pub height: Len,
    /// top, right, bottom, left
    pub margin: [Len; 4],
    pub padding: [Len; 4],
    pub border: [f32; 4],
    pub border_color: [Color; 4],
    pub border_box: bool,
    pub color: Color,
    pub background: Color,
    pub font_size: f32,
    pub line_height: LineHeight,
    pub text_align: Align,
    pub white_space: WhiteSpace,
}

impl Style {
    pub fn initial() -> Style {
        Style {
            display: Display::Inline,
            float: Float::None,
            position: Position::Static,
            width: Len::Auto,
            height: Len::Auto,
            margin: [Len::Px(0.0); 4],
            padding: [Len::Px(0.0); 4],
            border: [0.0; 4],
            border_color: [Color::BLACK; 4],
            border_box: false,
            color: Color::BLACK,
            background: Color::TRANSPARENT,
            font_size: 16.0,
            line_height: LineHeight::Normal,
            text_align: Align::Left,
            white_space: WhiteSpace::Normal,
        }
    }

    /// Ascent and descent of the Box font at this size, rounded the way
    /// Chrome rounds font metrics (each to whole pixels).
    pub fn ascent_descent(&self) -> (f32, f32) {
        ((self.font_size * 0.8).round(), (self.font_size * 0.2).round())
    }

    pub fn line_height_px(&self) -> f32 {
        let (a, d) = self.ascent_descent();
        match self.line_height {
            LineHeight::Normal => a + d,
            LineHeight::Number(n) => n * self.font_size,
            LineHeight::Px(p) => p,
        }
    }
}

/// Computed style for every node (text nodes get their parent's).
pub fn compute(dom: &Dom, author_css: &str) -> Vec<Style> {
    let ua = css::parse_stylesheet(UA_CSS);
    let author = css::parse_stylesheet(author_css);
    let mut styles: Vec<Style> = vec![Style::initial(); dom.nodes.len()];
    let mut root_font = 16.0;
    // nodes are created parent-before-child, so index order is a valid top-down order
    for id in 0..dom.nodes.len() {
        let parent = dom.nodes[id].parent.map(|p| styles[p].clone());
        let s = match &dom.nodes[id].kind {
            Kind::Text(_) => {
                let mut s = parent.clone().unwrap_or_else(Style::initial);
                s.display = Display::Inline;
                s
            }
            Kind::Element { .. } => {
                let mut matched: Vec<((u8, (u32, u32, u32), usize), &Declaration)> = Vec::new();
                let mut order = 0;
                for (origin, sheet) in [(0u8, &ua), (1u8, &author)] {
                    for rule in sheet.iter() {
                        let best = rule.selectors.iter().filter(|s| matches(dom, id, s)).map(|s| s.specificity()).max();
                        if let Some(spec) = best {
                            for d in &rule.decls {
                                let level = if d.important { origin + 3 } else { origin };
                                matched.push(((level, spec, order), d));
                                order += 1;
                            }
                        }
                    }
                }
                let inline = dom.attr(id, "style").map(css::parse_declarations).unwrap_or_default();
                for d in &inline {
                    let level = if d.important { 5 } else { 2 };
                    matched.push(((level, (u32::MAX, 0, 0), order), d));
                    order += 1;
                }
                matched.sort_by(|a, b| a.0.cmp(&b.0));
                let mut specified: HashMap<String, Vec<Value>> = HashMap::new();
                for (_, d) in matched {
                    expand(d, &mut specified);
                }
                let p = parent.clone().unwrap_or_else(Style::initial);
                let s = apply(&specified, &p, root_font);
                if id == 0 {
                    root_font = s.font_size;
                }
                s
            }
        };
        styles[id] = s;
    }
    // A float or absolutely positioned box is blockified (CSS 2.1 9.7), even
    // though layout does not place it out of flow yet.
    for s in styles.iter_mut() {
        if (s.float != Float::None || matches!(s.position, Position::Absolute | Position::Fixed)) && s.display != Display::None {
            if matches!(s.display, Display::Inline | Display::InlineBlock) {
                s.display = Display::Block;
            }
        }
    }
    styles
}

pub fn matches(dom: &Dom, el: usize, sel: &Selector) -> bool {
    match_from(dom, el, sel, 0)
}

fn match_from(dom: &Dom, el: usize, sel: &Selector, i: usize) -> bool {
    if !compound_matches(dom, el, &sel.parts[i].0) {
        return false;
    }
    if i + 1 == sel.parts.len() {
        return true;
    }
    let mut cur = dom.nodes[el].parent;
    match sel.parts[i].1 {
        Some(Combinator::Child) => cur.map_or(false, |p| match_from(dom, p, sel, i + 1)),
        Some(Combinator::Descendant) => {
            while let Some(p) = cur {
                if match_from(dom, p, sel, i + 1) {
                    return true;
                }
                cur = dom.nodes[p].parent;
            }
            false
        }
        None => true,
    }
}

fn compound_matches(dom: &Dom, el: usize, c: &Compound) -> bool {
    let Some(tag) = dom.tag(el) else { return false };
    if let Some(t) = &c.tag {
        if t != tag {
            return false;
        }
    }
    if let Some(id) = &c.id {
        if dom.attr(el, "id") != Some(id.as_str()) {
            return false;
        }
    }
    c.classes.iter().all(|cl| dom.classes(el).any(|x| x == cl))
}

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

/// Expand shorthands into longhands and record the winning value.
fn expand(d: &Declaration, out: &mut HashMap<String, Vec<Value>>) {
    let v = &d.values;
    let four = |v: &Vec<Value>| -> Option<[Value; 4]> {
        match v.len() {
            1 => Some([v[0].clone(), v[0].clone(), v[0].clone(), v[0].clone()]),
            2 => Some([v[0].clone(), v[1].clone(), v[0].clone(), v[1].clone()]),
            3 => Some([v[0].clone(), v[1].clone(), v[2].clone(), v[1].clone()]),
            4 => Some([v[0].clone(), v[1].clone(), v[2].clone(), v[3].clone()]),
            _ => None,
        }
    };
    match d.name.as_str() {
        "margin" | "padding" => {
            if let Some(vals) = four(v) {
                for (side, val) in SIDES.iter().zip(vals) {
                    out.insert(format!("{}-{}", d.name, side), vec![val]);
                }
            }
        }
        "border-width" | "border-style" | "border-color" => {
            let what = &d.name[7..];
            if let Some(vals) = four(v) {
                for (side, val) in SIDES.iter().zip(vals) {
                    out.insert(format!("border-{}-{}", side, what), vec![val]);
                }
            }
        }
        "border" | "border-top" | "border-right" | "border-bottom" | "border-left" => {
            let sides: Vec<&str> = if d.name == "border" { SIDES.to_vec() } else { vec![&d.name[7..]] };
            let (mut w, mut s, mut c) = (Value::Keyword("medium".into()), Value::Keyword("none".into()), None);
            for x in v {
                match x {
                    Value::Length(..) | Value::Number(_) => w = x.clone(),
                    Value::Color(_) => c = Some(x.clone()),
                    Value::Keyword(k) if matches!(k.as_str(), "thin" | "medium" | "thick") => w = x.clone(),
                    Value::Keyword(_) => s = x.clone(),
                }
            }
            for side in sides {
                out.insert(format!("border-{}-width", side), vec![w.clone()]);
                out.insert(format!("border-{}-style", side), vec![s.clone()]);
                match &c {
                    Some(c) => out.insert(format!("border-{}-color", side), vec![c.clone()]),
                    None => out.remove(&format!("border-{}-color", side)),
                };
            }
        }
        "background" => {
            let c = v.iter().find(|x| matches!(x, Value::Color(_))).cloned().unwrap_or(Value::Color(Color::TRANSPARENT));
            out.insert("background-color".into(), vec![c]);
        }
        _ => {
            out.insert(d.name.clone(), v.clone());
        }
    }
}

fn length(v: &Value, font_size: f32, root_font: f32) -> Option<Len> {
    match v {
        Value::Length(n, Unit::Px) => Some(Len::Px(*n)),
        Value::Length(n, Unit::Em) => Some(Len::Px(n * font_size)),
        Value::Length(n, Unit::Rem) => Some(Len::Px(n * root_font)),
        Value::Length(n, Unit::Percent) => Some(Len::Pct(*n)),
        Value::Number(n) if *n == 0.0 => Some(Len::Px(0.0)),
        Value::Keyword(k) if k == "auto" => Some(Len::Auto),
        _ => None,
    }
}

fn apply(sp: &HashMap<String, Vec<Value>>, parent: &Style, root_font: f32) -> Style {
    let mut s = Style::initial();
    // inherited properties start from the parent
    s.color = parent.color;
    s.font_size = parent.font_size;
    s.line_height = parent.line_height;
    s.text_align = parent.text_align;
    s.white_space = parent.white_space;

    let get = |name: &str| sp.get(name).and_then(|v| v.first());
    let inherit = |name: &str| matches!(get(name), Some(Value::Keyword(k)) if k == "inherit");

    // font-size first: em units elsewhere depend on it
    if let Some(v) = get("font-size") {
        s.font_size = match v {
            Value::Length(n, Unit::Px) => *n,
            Value::Length(n, Unit::Em) => n * parent.font_size,
            Value::Length(n, Unit::Rem) => n * root_font,
            Value::Length(n, Unit::Percent) => n * parent.font_size / 100.0,
            Value::Keyword(k) => match k.as_str() {
                "small" => 13.0,
                "medium" => 16.0,
                "large" => 18.0,
                "x-large" => 24.0,
                "larger" => parent.font_size * 1.2,
                "smaller" => parent.font_size / 1.2,
                _ => parent.font_size,
            },
            _ => parent.font_size,
        };
    }
    let fs = s.font_size;

    if let Some(Value::Keyword(k)) = get("display") {
        s.display = match k.as_str() {
            "block" => Display::Block,
            "list-item" => Display::ListItem,
            "inline" => Display::Inline,
            "inline-block" => Display::InlineBlock,
            "flex" => Display::Flex,
            "none" => Display::None,
            _ => Display::Inline,
        };
    }
    if let Some(Value::Keyword(k)) = get("float") {
        s.float = match k.as_str() {
            "left" => Float::Left,
            "right" => Float::Right,
            _ => Float::None,
        };
    }
    if let Some(Value::Keyword(k)) = get("position") {
        s.position = match k.as_str() {
            "relative" => Position::Relative,
            "absolute" => Position::Absolute,
            "fixed" => Position::Fixed,
            _ => Position::Static,
        };
    }
    if let Some(v) = get("width") {
        s.width = length(v, fs, root_font).unwrap_or(Len::Auto);
    }
    if let Some(v) = get("height") {
        s.height = length(v, fs, root_font).unwrap_or(Len::Auto);
    }
    for (i, side) in SIDES.iter().enumerate() {
        if let Some(v) = get(&format!("margin-{}", side)) {
            s.margin[i] = length(v, fs, root_font).unwrap_or(Len::Px(0.0));
        }
        if let Some(v) = get(&format!("padding-{}", side)) {
            s.padding[i] = match length(v, fs, root_font) {
                Some(Len::Auto) | None => Len::Px(0.0),
                Some(l) => l,
            };
        }
        let style = match get(&format!("border-{}-style", side)) {
            Some(Value::Keyword(k)) => k.as_str() != "none" && k.as_str() != "hidden",
            _ => false,
        };
        let width = match get(&format!("border-{}-width", side)) {
            Some(Value::Keyword(k)) if k == "thin" => 1.0,
            Some(Value::Keyword(k)) if k == "thick" => 5.0,
            Some(v) => match length(v, fs, root_font) {
                Some(Len::Px(p)) => p,
                _ => 3.0,
            },
            None => 3.0,
        };
        // Chrome floors border widths to whole device pixels (at least 1 when nonzero)
        s.border[i] = if style { if width > 0.0 && width < 1.0 { 1.0 } else { width.floor() } } else { 0.0 };
        s.border_color[i] = match get(&format!("border-{}-color", side)) {
            Some(Value::Color(c)) => *c,
            _ => s.color,
        };
    }
    if let Some(Value::Keyword(k)) = get("box-sizing") {
        s.border_box = k == "border-box";
    }
    if inherit("color") {
        s.color = parent.color;
    } else if let Some(Value::Color(c)) = get("color") {
        s.color = *c;
    }
    // border colors default to currentcolor, which may have just changed
    for i in 0..4 {
        if !matches!(get(&format!("border-{}-color", SIDES[i])), Some(Value::Color(_))) {
            s.border_color[i] = s.color;
        }
    }
    if let Some(Value::Color(c)) = get("background-color") {
        s.background = *c;
    }
    if let Some(v) = get("line-height") {
        s.line_height = match v {
            Value::Keyword(k) if k == "normal" => LineHeight::Normal,
            Value::Number(n) => LineHeight::Number(*n),
            Value::Length(n, Unit::Px) => LineHeight::Px(*n),
            Value::Length(n, Unit::Em) => LineHeight::Px(n * fs),
            Value::Length(n, Unit::Rem) => LineHeight::Px(n * root_font),
            Value::Length(n, Unit::Percent) => LineHeight::Px(n * fs / 100.0),
            _ => parent.line_height,
        };
    }
    if let Some(Value::Keyword(k)) = get("text-align") {
        s.text_align = match k.as_str() {
            "center" => Align::Center,
            "right" => Align::Right,
            "inherit" => parent.text_align,
            _ => Align::Left,
        };
    }
    if let Some(Value::Keyword(k)) = get("white-space") {
        s.white_space = match k.as_str() {
            "pre" => WhiteSpace::Pre,
            "nowrap" => WhiteSpace::NoWrap,
            _ => WhiteSpace::Normal,
        };
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html;

    fn style_of(src: &str, css: &str, tag: &str) -> Style {
        let dom = html::parse(src);
        let styles = compute(&dom, css);
        styles[dom.find(0, tag).unwrap()].clone()
    }

    #[test]
    fn cascade_order() {
        let s = style_of("<p id=x class=a>t</p>", "#x { color: red } .a { color: blue } p { color: green }", "p");
        assert_eq!(s.color, Color { r: 255, g: 0, b: 0, a: 255 });
        let s = style_of("<p id=x class=a style='color: lime'>t</p>", "#x { color: red }", "p");
        assert_eq!(s.color, Color { r: 0, g: 255, b: 0, a: 255 });
        let s = style_of("<p id=x style='color: lime'>t</p>", "p { color: red !important }", "p");
        assert_eq!(s.color, Color { r: 255, g: 0, b: 0, a: 255 });
    }

    #[test]
    fn em_and_inheritance() {
        let s = style_of("<div style='font-size: 20px'><h1>t</h1></div>", "", "h1");
        assert_eq!(s.font_size, 40.0);
        assert_eq!(s.margin[0], Len::Px(40.0 * 0.67));
        let s = style_of("<div style='line-height: 1.5; color: red'><span>t</span></div>", "", "span");
        assert_eq!(s.line_height, LineHeight::Number(1.5));
        assert_eq!(s.color, Color { r: 255, g: 0, b: 0, a: 255 });
    }

    #[test]
    fn borders() {
        let s = style_of("<div>t</div>", "div { border: 2.7px solid; color: blue; border-left-color: red; border-bottom: none }", "div");
        assert_eq!(s.border, [2.0, 2.0, 0.0, 2.0]);
        assert_eq!(s.border_color[0], Color { r: 0, g: 0, b: 255, a: 255 });
        assert_eq!(s.border_color[3], Color { r: 255, g: 0, b: 0, a: 255 });
        let s = style_of("<div>t</div>", "div { border-width: 4px }", "div");
        assert_eq!(s.border, [0.0; 4]);
    }

    #[test]
    fn child_and_descendant() {
        let css = "div > span { color: red } section span { color: blue }";
        let s = style_of("<section><div><b><span>t</span></b></div></section>", css, "span");
        assert_eq!(s.color, Color { r: 0, g: 0, b: 255, a: 255 });
    }
}
