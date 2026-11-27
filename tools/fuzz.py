"""Random pages that use only features lantern claims to support.

    python3 tools/fuzz.py --seed 1 --pages 40 [--keep DIR]

Writes the pages to a temp dir and runs the same box comparison as check.py.
Every mismatch is a lantern bug (or a missing rule), since nothing here uses
floats, positioning, inline-block, flex, vertical-align or empty blocks.
"""
import argparse
import os
import random
import shutil
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check  # noqa: E402

WORDS = "a an the of box line text wrap word long longer longest x yy zzz quick brown fox".split()


def length(r, pct=True, auto=False, neg=False):
    c = r.random()
    if auto and c < 0.15:
        return "auto"
    if pct and c < 0.3:
        return "%d%%" % r.randint(0, 60)
    if c < 0.4:
        return "%.1fem" % r.uniform(0, 2)
    lo = -20 if neg else 0
    return "%dpx" % r.randint(lo, 40)


def block_style(r):
    d = []
    if r.random() < 0.4:
        d.append("width: " + length(r, auto=True))
    if r.random() < 0.15:
        d.append("height: %dpx" % r.randint(0, 80))
    for side in ["top", "right", "bottom", "left"]:
        if r.random() < 0.3:
            d.append("margin-%s: %s" % (side, length(r, auto=side in ("left", "right"), neg=True)))
        if r.random() < 0.25:
            d.append("padding-%s: %s" % (side, length(r)))
        if r.random() < 0.2:
            d.append("border-%s: %dpx solid #%06x" % (side, r.randint(1, 8), r.randint(0, 0xFFFFFF)))
    if r.random() < 0.2:
        d.append("box-sizing: border-box")
    if r.random() < 0.3:
        d.append("font-size: %dpx" % r.choice([8, 10, 12, 13, 16, 18, 20, 24, 30]))
    if r.random() < 0.25:
        d.append("line-height: " + r.choice(["normal", "1", "1.25", "1.5", "2", "20px", "30px", "150%"]))
    if r.random() < 0.25:
        d.append("text-align: " + r.choice(["left", "center", "right"]))
    if r.random() < 0.1:
        d.append("white-space: " + r.choice(["nowrap", "pre"]))
    d.append("background: #%06x" % r.randint(0, 0xFFFFFF))
    return "; ".join(d)


def inline_style(r):
    d = []
    if r.random() < 0.3:
        d.append("font-size: %dpx" % r.choice([8, 10, 12, 16, 20, 28]))
    if r.random() < 0.3:
        d.append("padding: 0 %dpx" % r.randint(0, 10))
    if r.random() < 0.2:
        d.append("margin: 0 %dpx" % r.randint(0, 10))
    if r.random() < 0.2:
        d.append("border: %dpx solid #000" % r.randint(1, 4))
    if r.random() < 0.15:
        d.append("line-height: " + r.choice(["1", "2", "24px"]))
    d.append("background: #%06x" % r.randint(0, 0xFFFFFF))
    return "; ".join(d)


def text(r):
    return " ".join(r.choice(WORDS) for _ in range(r.randint(1, 12)))


def inline_content(r, depth):
    parts = []
    for _ in range(r.randint(1, 4)):
        c = r.random()
        if c < 0.5 or depth > 2:
            parts.append(text(r))
        elif c < 0.85:
            tag = r.choice(["span", "b", "i", "em"])
            parts.append("<%s style=\"%s\">%s</%s>" % (tag, inline_style(r), inline_content(r, depth + 1), tag))
        else:
            parts.append("<br>")
    return r.choice([" ", "", "\n"]).join(parts)


def block(r, depth):
    tag = r.choice(["div", "div", "p", "section"])
    if depth >= 3 or r.random() < 0.45:
        inner = inline_content(r, 0)
        if not inner.strip():
            inner = "x"
    else:
        inner = "".join(block(r, depth + 1) for _ in range(r.randint(1, 3)))
        if r.random() < 0.3:
            inner += text(r)  # mixed content: makes an anonymous block
    return "<%s style=\"%s\">%s</%s>\n" % (tag, block_style(r), inner, tag)


def page(r):
    return "<!doctype html>\n" + "".join(block(r, 0) for _ in range(r.randint(1, 4)))


def run(binary, lantern, seed, pages, keep=None, verbose=False):
    r = random.Random(seed)
    tmp = tempfile.mkdtemp(prefix="lantern-fuzz-")
    bad_pages = boxes = bad_boxes = 0
    try:
        check.fit_viewport(binary, tmp)
        for i in range(pages):
            path = os.path.join(tmp, "fuzz-%d-%03d.html" % (seed, i))
            with open(path, "w") as f:
                f.write(page(r))
            ours = check.json.loads(check.lantern(lantern, ["layout", path]))
            theirs = check.chrome_boxes(binary, path, tmp)
            m, n, notes = check.compare_boxes(ours, theirs)
            boxes += n
            bad_boxes += n - m
            if notes:
                bad_pages += 1
                if keep:
                    os.makedirs(keep, exist_ok=True)
                    shutil.copy(path, keep)
                if verbose:
                    for note in notes[:3]:
                        print("  %s: %s" % (os.path.basename(path), note))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    return bad_pages, pages, bad_boxes, boxes


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--pages", type=int, default=40)
    ap.add_argument("--chrome")
    ap.add_argument("--lantern", default=os.path.join(check.ROOT, "target", "release", "lantern"))
    ap.add_argument("--keep", help="copy failing pages here")
    ap.add_argument("-v", "--verbose", action="store_true")
    args = ap.parse_args()
    bad, total, bad_boxes, boxes = run(check.find_chrome(args.chrome), args.lantern, args.seed, args.pages, args.keep, args.verbose)
    print("fuzz seed %d: %d of %d pages differ from Chrome, %d of %d boxes" % (args.seed, bad, total, bad_boxes, boxes))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
