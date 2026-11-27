//! HTML parsing: a tokenizer and a simplified tree builder.
//!
//! It handles what the test pages use: doctype, comments, attributes in every
//! quoting style, void elements, raw text in <script>/<style>, character
//! references, implied </p> and </li>, and building html/head/body the way
//! browsers do. It does not implement the full HTML5 insertion modes (tables,
//! formatting-element reconstruction, foster parenting).

use crate::dom::{Dom, Kind};

const VOID: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"];
const HEAD_ONLY: &[&str] = &["base", "link", "meta", "script", "style", "title"];
/// Start tags that close an open <p>.
const CLOSES_P: &[&str] = &[
    "address", "article", "aside", "blockquote", "div", "dl", "fieldset", "footer", "form", "h1", "h2", "h3", "h4",
    "h5", "h6", "header", "hr", "main", "nav", "ol", "p", "pre", "section", "table", "ul",
];

#[derive(Debug, PartialEq)]
enum Tok {
    Start { name: String, attrs: Vec<(String, String)>, self_closing: bool },
    End(String),
    Text(String),
}

pub fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[1..].find(|c: char| c == ';' || c.is_whitespace() || c == '&').map(|e| e + 1);
        let decoded = end.filter(|&e| rest.as_bytes().get(e) == Some(&b';')).and_then(|e| {
            let name = &rest[1..e];
            let ch = if let Some(num) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                u32::from_str_radix(num, 16).ok().and_then(char::from_u32)
            } else if let Some(num) = name.strip_prefix('#') {
                num.parse::<u32>().ok().and_then(char::from_u32)
            } else {
                match name {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some('\u{a0}'),
                    _ => None,
                }
            };
            ch.map(|c| (c, e + 1))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn tokenize(src: &str) -> Vec<Tok> {
    let b = src.as_bytes();
    let mut toks = Vec::new();
    let mut i = 0;
    let mut text_start = 0;
    let flush = |toks: &mut Vec<Tok>, from: usize, to: usize| {
        if to > from {
            toks.push(Tok::Text(decode_entities(&src[from..to])));
        }
    };
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        if src[i..].starts_with("<!--") {
            flush(&mut toks, text_start, i);
            i = src[i + 4..].find("-->").map(|e| i + 4 + e + 3).unwrap_or(b.len());
            text_start = i;
            continue;
        }
        if src[i..].starts_with("<!") || src[i..].starts_with("<?") {
            flush(&mut toks, text_start, i);
            i = src[i..].find('>').map(|e| i + e + 1).unwrap_or(b.len());
            text_start = i;
            continue;
        }
        let is_end = b.get(i + 1) == Some(&b'/');
        let name_start = if is_end { i + 2 } else { i + 1 };
        if !b.get(name_start).map_or(false, |c| c.is_ascii_alphabetic()) {
            i += 1; // a stray '<' is text
            continue;
        }
        flush(&mut toks, text_start, i);
        let mut j = name_start;
        while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' && b[j] != b'/' {
            j += 1;
        }
        let name = src[name_start..j].to_ascii_lowercase();
        let mut attrs = Vec::new();
        let mut self_closing = false;
        loop {
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            if j >= b.len() {
                break;
            }
            if b[j] == b'>' {
                j += 1;
                break;
            }
            if b[j] == b'/' {
                self_closing = true;
                j += 1;
                continue;
            }
            let ks = j;
            while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' && b[j] != b'=' && b[j] != b'/' {
                j += 1;
            }
            let key = src[ks..j].to_ascii_lowercase();
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            let mut val = String::new();
            if j < b.len() && b[j] == b'=' {
                j += 1;
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < b.len() && (b[j] == b'"' || b[j] == b'\'') {
                    let q = b[j];
                    let vs = j + 1;
                    j = vs;
                    while j < b.len() && b[j] != q {
                        j += 1;
                    }
                    val = decode_entities(&src[vs..j]);
                    j = (j + 1).min(b.len());
                } else {
                    let vs = j;
                    while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' {
                        j += 1;
                    }
                    val = decode_entities(&src[vs..j]);
                }
            }
            if !key.is_empty() && !attrs.iter().any(|(k, _)| *k == key) {
                attrs.push((key, val));
            }
        }
        i = j;
        text_start = i;
        if is_end {
            toks.push(Tok::End(name));
        } else {
            let raw = name == "script" || name == "style" || name == "title" || name == "textarea";
            toks.push(Tok::Start { name: name.clone(), attrs, self_closing });
            if raw {
                let close = format!("</{}", name);
                let lower = src[i..].to_ascii_lowercase();
                let e = lower.find(&close).map(|e| i + e).unwrap_or(b.len());
                if e > i {
                    let t = &src[i..e];
                    toks.push(Tok::Text(if name == "title" || name == "textarea" { decode_entities(t) } else { t.to_string() }));
                }
                toks.push(Tok::End(name));
                i = src[e..].find('>').map(|x| e + x + 1).unwrap_or(b.len());
                text_start = i;
            }
        }
    }
    flush(&mut toks, text_start, b.len());
    toks
}

/// Parse a document. Node 0 is <html>, which always has <head> and <body>.
pub fn parse(src: &str) -> Dom {
    let mut dom = Dom::default();
    let html = dom.add(Kind::Element { tag: "html".into(), attrs: vec![] }, None);
    let head = dom.add(Kind::Element { tag: "head".into(), attrs: vec![] }, Some(html));
    let mut body: Option<usize> = None;
    let mut stack: Vec<usize> = Vec::new(); // open elements inside body

    let merge_attrs = |dom: &mut Dom, id: usize, extra: Vec<(String, String)>| {
        if let Kind::Element { attrs, .. } = &mut dom.nodes[id].kind {
            for (k, v) in extra {
                if !attrs.iter().any(|(a, _)| *a == k) {
                    attrs.push((k, v));
                }
            }
        }
    };

    let mut toks = tokenize(src).into_iter().peekable();
    while let Some(tok) = toks.next() {
        match tok {
            Tok::Start { name, attrs, self_closing } => {
                if name == "html" {
                    merge_attrs(&mut dom, html, attrs);
                    continue;
                }
                if name == "head" {
                    merge_attrs(&mut dom, head, attrs);
                    continue;
                }
                if body.is_none() && HEAD_ONLY.contains(&name.as_str()) {
                    let el = dom.add(Kind::Element { tag: name.clone(), attrs }, Some(head));
                    if !VOID.contains(&name.as_str()) {
                        if let Some(Tok::Text(_)) = toks.peek() {
                            if let Some(Tok::Text(t)) = toks.next() {
                                dom.add(Kind::Text(t), Some(el));
                            }
                        }
                        if let Some(Tok::End(_)) = toks.peek() {
                            toks.next();
                        }
                    }
                    continue;
                }
                let b = *body.get_or_insert_with(|| dom.add(Kind::Element { tag: "body".into(), attrs: vec![] }, Some(html)));
                if name == "body" {
                    merge_attrs(&mut dom, b, attrs);
                    continue;
                }
                if CLOSES_P.contains(&name.as_str()) {
                    close_if_open(&dom, &mut stack, "p", &["div", "li", "td", "blockquote", "section", "article", "ul", "ol"]);
                }
                if name == "li" {
                    close_if_open(&dom, &mut stack, "li", &["ul", "ol"]);
                }
                let parent = stack.last().copied().unwrap_or(b);
                let el = dom.add(Kind::Element { tag: name.clone(), attrs }, Some(parent));
                if !VOID.contains(&name.as_str()) && !self_closing {
                    stack.push(el);
                }
            }
            Tok::End(name) => {
                if name == "body" || name == "html" || name == "head" {
                    continue;
                }
                if let Some(pos) = stack.iter().rposition(|&e| dom.tag(e) == Some(name.as_str())) {
                    stack.truncate(pos);
                } else if name == "p" {
                    // </p> with no open <p> makes an empty one, as browsers do
                    let b = *body.get_or_insert_with(|| dom.add(Kind::Element { tag: "body".into(), attrs: vec![] }, Some(html)));
                    let parent = stack.last().copied().unwrap_or(b);
                    dom.add(Kind::Element { tag: "p".into(), attrs: vec![] }, Some(parent));
                }
            }
            Tok::Text(t) => {
                if body.is_none() && t.chars().all(|c| c.is_ascii_whitespace()) {
                    continue;
                }
                let b = *body.get_or_insert_with(|| dom.add(Kind::Element { tag: "body".into(), attrs: vec![] }, Some(html)));
                let parent = stack.last().copied().unwrap_or(b);
                if let Some(&last) = dom.nodes[parent].children.last() {
                    if let Kind::Text(prev) = &mut dom.nodes[last].kind {
                        prev.push_str(&t);
                        continue;
                    }
                }
                dom.add(Kind::Text(t), Some(parent));
            }
        }
    }
    if body.is_none() {
        dom.add(Kind::Element { tag: "body".into(), attrs: vec![] }, Some(html));
    }
    dom
}

/// Pop up to and including an open `tag`, unless a `boundary` element is
/// opened more recently (an <li> inside a nested <ul> does not close the outer one).
fn close_if_open(dom: &Dom, stack: &mut Vec<usize>, tag: &str, boundary: &[&str]) {
    for pos in (0..stack.len()).rev() {
        let t = dom.tag(stack[pos]).unwrap_or("");
        if t == tag {
            stack.truncate(pos);
            return;
        }
        if boundary.contains(&t) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline(dom: &Dom, id: usize, out: &mut String) {
        match &dom.nodes[id].kind {
            Kind::Text(t) => out.push_str(&format!("\"{}\"", t.trim())),
            Kind::Element { tag, .. } => {
                out.push_str(tag);
                if !dom.nodes[id].children.is_empty() {
                    out.push('(');
                    for (i, &c) in dom.nodes[id].children.iter().enumerate() {
                        if i > 0 {
                            out.push(' ');
                        }
                        outline(dom, c, out);
                    }
                    out.push(')');
                }
            }
        }
    }

    fn tree(src: &str) -> String {
        let dom = parse(src);
        let mut s = String::new();
        outline(&dom, 0, &mut s);
        s
    }

    #[test]
    fn builds_head_and_body() {
        assert_eq!(tree("<!doctype html><title>x</title><p>hi"), "html(head(title(\"x\")) body(p(\"hi\")))");
    }

    #[test]
    fn implied_end_tags() {
        assert_eq!(tree("<p>a<p>b<div>c</div>"), "html(head body(p(\"a\") p(\"b\") div(\"c\")))");
        assert_eq!(tree("<ul><li>a<li>b<ul><li>c</ul></ul>"), "html(head body(ul(li(\"a\") li(\"b\" ul(li(\"c\"))))))");
    }

    #[test]
    fn attributes_and_entities() {
        let dom = parse("<div id=x class='a b' data-q=\"1 &amp; 2\" hidden>&lt;&#65;&#x42;&nbsp;</div>");
        let div = dom.find(0, "div").unwrap();
        assert_eq!(dom.attr(div, "id"), Some("x"));
        assert_eq!(dom.classes(div).collect::<Vec<_>>(), vec!["a", "b"]);
        assert_eq!(dom.attr(div, "data-q"), Some("1 & 2"));
        assert_eq!(dom.attr(div, "hidden"), Some(""));
        assert_eq!(dom.text_content(div), "<AB\u{a0}");
    }

    #[test]
    fn raw_text_and_comments() {
        let dom = parse("<style>p > a { color: red }</style><!-- <p>no --><p>yes</p>");
        let style = dom.find(0, "style").unwrap();
        assert_eq!(dom.text_content(style), "p > a { color: red }");
        assert_eq!(tree("<!-- <p>no --><p>yes</p>"), "html(head body(p(\"yes\")))");
    }

    #[test]
    fn void_and_stray_end_tags() {
        assert_eq!(tree("<div>a<br>b</span>c</div>"), "html(head body(div(\"a\" br \"bc\")))");
    }
}
