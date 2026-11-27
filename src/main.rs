//! lantern: a small browser engine checked box for box against Chrome.
//!
//!     lantern layout page.html          print every element's border box
//!     lantern paint page.html out.png   render the 800x600 viewport

mod css;
mod dom;
mod html;
mod layout;
mod paint;
mod png;
mod style;

use std::process::ExitCode;

fn load(path: &str) -> Result<(dom::Dom, Vec<style::Style>, layout::Layout), String> {
    let src = std::fs::read_to_string(path).map_err(|e| format!("{}: {}", path, e))?;
    let dom = html::parse(&src);
    let mut author = String::new();
    for i in 0..dom.nodes.len() {
        if dom.tag(i) == Some("style") {
            author.push_str(&dom.text_content(i));
            author.push('\n');
        }
    }
    let styles = style::compute(&dom, &author);
    let l = layout::layout(&dom, &styles);
    Ok((dom, styles, l))
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Elements in document order (depth first), the same order as
/// document.querySelectorAll('*') in a browser.
fn elements(dom: &dom::Dom, n: usize, out: &mut Vec<usize>) {
    if dom.tag(n).is_some() {
        out.push(n);
        for &c in &dom.nodes[n].children {
            elements(dom, c, out);
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let result = match args.get(1).map(String::as_str) {
        Some("layout") if args.len() == 3 => load(&args[2]).map(|(dom, _, l)| {
            let mut els = Vec::new();
            elements(&dom, 0, &mut els);
            let mut out = String::from("[\n");
            for (i, &e) in els.iter().enumerate() {
                let r = l.rects[e].unwrap_or_default();
                out.push_str(&format!(
                    "{{\"tag\":{},\"id\":{},\"x\":{},\"y\":{},\"w\":{},\"h\":{}}}{}\n",
                    json_str(dom.tag(e).unwrap()),
                    json_str(dom.attr(e, "id").unwrap_or("")),
                    r.x, r.y, r.w, r.h,
                    if i + 1 < els.len() { "," } else { "" }
                ));
            }
            out.push(']');
            println!("{}", out);
        }),
        Some("paint") if args.len() == 4 => load(&args[2]).and_then(|(dom, styles, l)| {
            let c = paint::paint(&dom, &styles, &l);
            std::fs::write(&args[3], png::encode(c.w as u32, c.h as u32, &c.px)).map_err(|e| e.to_string())
        }),
        _ => Err("usage: lantern layout page.html | lantern paint page.html out.png".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lantern: {}", e);
            ExitCode::FAILURE
        }
    }
}
