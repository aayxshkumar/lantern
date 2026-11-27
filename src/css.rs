//! CSS parsing: rules, selectors and declarations.
//!
//! Selectors: type, universal, #id, .class, compound selectors, and the
//! descendant and child combinators, in comma lists. At-rules are skipped
//! whole. Values are kept as lists of simple tokens and interpreted in style.rs.

#[derive(Debug, Clone, PartialEq)]
pub struct Compound {
    pub tag: Option<String>,
    pub id: Option<String>,
    pub classes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Combinator {
    Descendant,
    Child,
}

/// A complex selector, stored right to left: parts[0] is the subject.
#[derive(Debug, Clone, PartialEq)]
pub struct Selector {
    pub parts: Vec<(Compound, Option<Combinator>)>,
}

impl Selector {
    /// (ids, classes, types) as in CSS specificity.
    pub fn specificity(&self) -> (u32, u32, u32) {
        let mut s = (0, 0, 0);
        for (c, _) in &self.parts {
            s.0 += c.id.is_some() as u32;
            s.1 += c.classes.len() as u32;
            s.2 += c.tag.is_some() as u32;
        }
        s
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Keyword(String),
    Length(f32, Unit),
    Number(f32),
    Color(Color),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unit {
    Px,
    Em,
    Rem,
    Percent,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Color = Color { r: 0, g: 0, b: 0, a: 255 };
    pub const TRANSPARENT: Color = Color { r: 0, g: 0, b: 0, a: 0 };
}

#[derive(Debug, Clone, PartialEq)]
pub struct Declaration {
    pub name: String,
    pub values: Vec<Value>,
    pub important: bool,
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub selectors: Vec<Selector>,
    pub decls: Vec<Declaration>,
}

fn strip_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        match rest[i + 2..].find("*/") {
            Some(e) => rest = &rest[i + 2 + e + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

pub fn parse_stylesheet(src: &str) -> Vec<Rule> {
    let src = strip_comments(src);
    let mut rules = Vec::new();
    let mut rest = src.as_str();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if rest.starts_with('@') {
            // skip the at-rule: either up to ';' or a whole balanced block
            let semi = rest.find(';');
            let brace = rest.find('{');
            match (semi, brace) {
                (Some(s), Some(b)) if s < b => rest = &rest[s + 1..],
                (_, Some(b)) => rest = skip_block(&rest[b..]),
                (Some(s), None) => rest = &rest[s + 1..],
                (None, None) => break,
            }
            continue;
        }
        let Some(open) = rest.find('{') else { break };
        let prelude = &rest[..open];
        let close = rest[open..].find('}').map(|c| open + c).unwrap_or(rest.len());
        let body = &rest[open + 1..close];
        rest = if close < rest.len() { &rest[close + 1..] } else { "" };
        let selectors: Option<Vec<Selector>> = prelude.split(',').map(parse_selector).collect();
        if let Some(selectors) = selectors {
            // an invalid selector drops the whole rule, as in CSS
            rules.push(Rule { selectors, decls: parse_declarations(body) });
        }
    }
    rules
}

fn skip_block(s: &str) -> &str {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &s[i + 1..];
                }
            }
            _ => {}
        }
    }
    ""
}

pub fn parse_selector(s: &str) -> Option<Selector> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    // split into compounds and combinators, left to right
    let mut items: Vec<(String, Option<Combinator>)> = Vec::new();
    let mut cur = String::new();
    let mut pending: Option<Combinator> = None;
    for c in s.chars() {
        if c == '>' || c.is_whitespace() {
            if !cur.is_empty() {
                items.push((std::mem::take(&mut cur), None));
                pending = Some(Combinator::Descendant);
            }
            if c == '>' {
                if items.is_empty() {
                    return None;
                }
                pending = Some(Combinator::Child);
            }
            continue;
        }
        if let Some(p) = pending.take() {
            if let Some(last) = items.last_mut() {
                last.1 = Some(p);
            }
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        items.push((cur, None));
    } else if pending == Some(Combinator::Child) {
        return None; // trailing '>'
    }
    let mut parts = Vec::new();
    // reverse: subject first; each part's combinator links it to the next part (its ancestor side)
    let n = items.len();
    for i in (0..n).rev() {
        let comb = if i > 0 { items[i - 1].1 } else { None };
        parts.push((parse_compound(&items[i].0)?, comb));
    }
    Some(Selector { parts })
}

fn parse_compound(s: &str) -> Option<Compound> {
    let mut c = Compound { tag: None, id: None, classes: Vec::new() };
    let mut chars = s.char_indices().peekable();
    let ident_end = |from: usize| -> usize {
        s[from..].find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')).map(|e| from + e).unwrap_or(s.len())
    };
    while let Some((i, ch)) = chars.next() {
        let (kind, start) = match ch {
            '*' => {
                continue;
            }
            '#' | '.' => (ch, i + 1),
            c0 if c0.is_ascii_alphabetic() && i == 0 => ('t', i),
            _ => return None, // attribute selectors, pseudo-classes etc. are not supported
        };
        let end = ident_end(start);
        if end == start {
            return None;
        }
        let name = s[start..end].to_string();
        match kind {
            '#' => c.id = Some(name),
            '.' => c.classes.push(name),
            _ => c.tag = Some(name.to_ascii_lowercase()),
        }
        while chars.peek().map_or(false, |(j, _)| *j < end) {
            chars.next();
        }
    }
    Some(c)
}

pub fn parse_declarations(body: &str) -> Vec<Declaration> {
    let mut out = Vec::new();
    for part in body.split(';') {
        let Some(colon) = part.find(':') else { continue };
        let name = part[..colon].trim().to_ascii_lowercase();
        let mut value = part[colon + 1..].trim().to_string();
        let mut important = false;
        if let Some(i) = value.to_ascii_lowercase().find("!important") {
            important = true;
            value.truncate(i);
        }
        if name.is_empty() {
            continue;
        }
        if let Some(values) = parse_values(value.trim()) {
            out.push(Declaration { name, values, important });
        }
    }
    out
}

fn parse_values(s: &str) -> Option<Vec<Value>> {
    let mut out = Vec::new();
    let mut rest = s;
    while !rest.trim_start().is_empty() {
        rest = rest.trim_start();
        if let Some(r) = rest.strip_prefix(',') {
            rest = r;
            continue;
        }
        if rest.starts_with("rgb(") || rest.starts_with("rgba(") {
            let close = rest.find(')')?;
            let inner = &rest[rest.find('(')? + 1..close];
            let nums: Vec<f32> = inner.split(|c| c == ',' || c == ' ' || c == '/').filter(|x| !x.is_empty()).map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
            if nums.len() < 3 {
                return None;
            }
            let a = nums.get(3).map(|a| (a.clamp(0.0, 1.0) * 255.0).round() as u8).unwrap_or(255);
            out.push(Value::Color(Color { r: nums[0].clamp(0.0, 255.0) as u8, g: nums[1].clamp(0.0, 255.0) as u8, b: nums[2].clamp(0.0, 255.0) as u8, a }));
            rest = &rest[close + 1..];
            continue;
        }
        let end = rest.find(|c: char| c.is_whitespace() || c == ',').unwrap_or(rest.len());
        let tok = &rest[..end];
        rest = &rest[end..];
        out.push(parse_token(tok)?);
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn parse_token(tok: &str) -> Option<Value> {
    if let Some(hex) = tok.strip_prefix('#') {
        return parse_hex(hex).map(Value::Color);
    }
    let lower = tok.to_ascii_lowercase();
    if let Some(c) = named_color(&lower) {
        return Some(Value::Color(c));
    }
    let num_end = lower.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+')).unwrap_or(lower.len());
    if num_end > 0 {
        let n: f32 = lower[..num_end].parse().ok()?;
        return match &lower[num_end..] {
            "" => Some(Value::Number(n)),
            "px" => Some(Value::Length(n, Unit::Px)),
            "em" => Some(Value::Length(n, Unit::Em)),
            "rem" => Some(Value::Length(n, Unit::Rem)),
            "%" => Some(Value::Length(n, Unit::Percent)),
            _ => None, // other units are not supported
        };
    }
    if lower.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Some(Value::Keyword(lower));
    }
    None
}

fn parse_hex(h: &str) -> Option<Color> {
    let v = |s: &str| u8::from_str_radix(s, 16).ok();
    match h.len() {
        3 => Some(Color { r: v(&h[0..1].repeat(2))?, g: v(&h[1..2].repeat(2))?, b: v(&h[2..3].repeat(2))?, a: 255 }),
        6 => Some(Color { r: v(&h[0..2])?, g: v(&h[2..4])?, b: v(&h[4..6])?, a: 255 }),
        _ => None,
    }
}

fn named_color(n: &str) -> Option<Color> {
    let (r, g, b) = match n {
        "black" => (0, 0, 0),
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "lime" => (0, 255, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "orange" => (255, 165, 0),
        "purple" => (128, 0, 128),
        "gray" | "grey" => (128, 128, 128),
        "silver" => (192, 192, 192),
        "navy" => (0, 0, 128),
        "teal" => (0, 128, 128),
        "maroon" => (128, 0, 0),
        "olive" => (128, 128, 0),
        "aqua" | "cyan" => (0, 255, 255),
        "fuchsia" | "magenta" => (255, 0, 255),
        "pink" => (255, 192, 203),
        "transparent" => return Some(Color::TRANSPARENT),
        _ => return None,
    };
    Some(Color { r, g, b, a: 255 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors_and_specificity() {
        let s = parse_selector("div > p.note  #x span").unwrap();
        assert_eq!(s.parts.len(), 4);
        assert_eq!(s.parts[0].0.tag.as_deref(), Some("span"));
        assert_eq!(s.parts[0].1, Some(Combinator::Descendant));
        assert_eq!(s.parts[1].0.id.as_deref(), Some("x"));
        assert_eq!(s.parts[2].0.classes, vec!["note"]);
        assert_eq!(s.parts[2].1, Some(Combinator::Child));
        assert_eq!(s.specificity(), (1, 1, 3));
        assert!(parse_selector("a:hover").is_none());
        assert!(parse_selector("p >").is_none());
    }

    #[test]
    fn rules_skip_at_rules_and_comments() {
        let r = parse_stylesheet("@media print { p { color: red } } /* x */ p, .a { margin: 0 auto; color: #f00 !important } @import 'x';");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].selectors.len(), 2);
        assert_eq!(r[0].decls[0].values, vec![Value::Number(0.0), Value::Keyword("auto".into())]);
        assert!(r[0].decls[1].important);
        assert_eq!(r[0].decls[1].values, vec![Value::Color(Color { r: 255, g: 0, b: 0, a: 255 })]);
    }

    #[test]
    fn values() {
        let d = parse_declarations("width: 50%; padding: 1.5em 2px; background: rgb(10, 20, 30); line-height: 1.2; bad: 3vw");
        assert_eq!(d.len(), 4);
        assert_eq!(d[0].values, vec![Value::Length(50.0, Unit::Percent)]);
        assert_eq!(d[1].values, vec![Value::Length(1.5, Unit::Em), Value::Length(2.0, Unit::Px)]);
        assert_eq!(d[2].values, vec![Value::Color(Color { r: 10, g: 20, b: 30, a: 255 })]);
    }
}
