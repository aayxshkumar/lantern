"""Plant known bugs one at a time and report what catches each.

Each mutant is a single text replacement in src/. For each one this builds
lantern, runs the unit tests and the Chrome comparison on pages/ (no pixels,
no fuzz), restores the file, and reports which of the two caught it. A
mutant that nothing catches is a hole in the tests.

    python3 tools/mutants.py [--chrome PATH]
"""
import argparse
import os
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

MUTANTS = [
    ("strut-sums", "src/layout.rs", "self.pos = self.pos.max(m);", "self.pos += m;",
     "collapsed margins add up instead of taking the larger"),
    ("no-parent-collapse", "src/layout.rs", "let top_collapses = !is_root && bt == 0.0 && pt == 0.0;", "let top_collapses = false;",
     "a parent's top margin never collapses with its first child"),
    ("bottom-collapse-ignores-height", "src/layout.rs", "&& pb == 0.0 && spec_h.is_none();", "&& pb == 0.0;",
     "a block with a fixed height still lets its last child's margin escape"),
    ("trailing-space-kept", "src/layout.rs",
     "            while matches!(cur.last(), Some(Atom::Space { .. })) {\n                cur.pop();\n            }\n            lines.push(Vec::new());",
     "            lines.push(Vec::new());",
     "a space at the end of a wrapped line still takes width"),
    ("leading-not-floored", "src/layout.rs", "let top_lead = (space / 2.0).floor();", "let top_lead = space / 2.0;",
     "half-leading is split evenly instead of flooring the top half"),
    ("metrics-unrounded", "src/style.rs", "((self.font_size * 0.8).round(), (self.font_size * 0.2).round())",
     "(self.font_size * 0.8, self.font_size * 0.2)", "font ascent and descent aren't rounded to pixels"),
    ("auto-margin-left-wins", "src/layout.rs", "ml = Some(half);", "ml = Some(rest);",
     "margin: 0 auto pushes the box all the way right"),
    ("border-box-ignored", "src/layout.rs", "let w = snap(if s.border_box { (w - edges).max(0.0) } else { w });", "let w = snap(w);",
     "box-sizing: border-box is ignored"),
    ("id-specificity-lost", "src/css.rs", "s.0 += c.id.is_some() as u32;", "s.2 += c.id.is_some() as u32;",
     "an #id counts like a type selector"),
    ("inline-style-weak", "src/style.rs", "let level = if d.important { 5 } else { 2 };", "let level = if d.important { 5 } else { 0 };",
     "style attributes lose to author rules"),
    ("br-keeps-space", "src/layout.rs", "atoms.push(Atom::Break(Some(n)));\n                    *last_space = true;",
     "atoms.push(Atom::Break(Some(n)));", "a space right after <br> isn't collapsed"),
    ("em-uses-parent", "src/style.rs", "    let fs = s.font_size;\n", "    let fs = parent.font_size;\n",
     "em lengths use the parent's font size instead of the element's"),
    ("border-not-floored", "src/style.rs", "{ width.floor() }", "{ width }",
     "fractional border widths aren't floored"),
    ("center-is-right", "src/layout.rs", "Align::Center => snap(((avail - line_w) / 2.0).max(0.0)),", "Align::Center => (avail - line_w).max(0.0),",
     "text-align: center behaves like right"),
]


def run(cmd, timeout=900):
    return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, timeout=timeout)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--chrome")
    args = ap.parse_args()
    t0 = time.time()
    build_dir = tempfile.mkdtemp(prefix="lantern-mutants-")
    env_target = ["--target-dir", build_dir]
    caught = 0
    rows = []
    try:
        for name, path, old, new, what in MUTANTS:
            full = os.path.join(ROOT, path)
            orig = open(full).read()
            if orig.count(old) != 1:
                rows.append((name, "BROKEN", "pattern matches %d times" % orig.count(old)))
                continue
            try:
                open(full, "w").write(orig.replace(old, new))
                b = run(["cargo", "build", "--release", "-q"] + env_target)
                if b.returncode != 0:
                    rows.append((name, "BROKEN", "does not compile"))
                    continue
                t = run(["cargo", "test", "--release", "-q"] + env_target)
                chk = ["python3", "tools/check.py", "--no-pixels", "--no-fuzz",
                       "--lantern", os.path.join(build_dir, "release", "lantern")]
                if args.chrome:
                    chk += ["--chrome", args.chrome]
                c = run(chk)
                by = [x for x, r in (("tests", t), ("check", c)) if r.returncode != 0]
            finally:
                open(full, "w").write(orig)
            caught += bool(by)
            rows.append((name, "caught" if by else "SURVIVED", ", ".join(by) or what))
    finally:
        shutil.rmtree(build_dir, ignore_errors=True)
    for name, res, info in rows:
        print("%-32s %-9s %s" % (name, res, info))
    survived = [n for n, r, _ in rows if r != "caught"]
    print("\n%d/%d caught%s (%.0f s)" % (caught, len(MUTANTS), "; survived: " + ", ".join(survived) if survived else "", time.time() - t0))
    return 0


if __name__ == "__main__":
    sys.exit(main())
