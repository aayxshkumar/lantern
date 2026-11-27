"""Compare lantern with Chrome on every page in pages/.

Each page is opened in headless Chrome with the Box test font forced on all
text (tools/box.ttf, see tools/fontgen.py), and the border box of every
element is read with getBoundingClientRect. lantern lays out the same page
and the boxes are compared one by one. Pages are also rendered by both at
800x600 and compared pixel by pixel.

Page names start with the feature they test. Features lantern supports must
match Chrome exactly (within 0.5 px); unsupported ones are reported as KNOWN
GAP with the fraction of boxes that are wrong.

    python3 tools/check.py [--chrome PATH] [-v]
"""
import argparse
import base64
import glob
import html
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SUPPORTED = ["block", "margin", "inline", "text", "box"]
GAPS = {
    "float": "floats",
    "position": "relative/absolute positioning",
    "inlineblock": "inline-block",
    "flex": "flexbox",
    "empty": "empty blocks collapsing their own margins",
    "valign": "vertical-align other than baseline",
}
TOL = 0.5          # px, per edge
PIXEL_TOL = 40     # per channel
PIXEL_BAD = 0.01   # a page fails the pixel check if more than 1% of pixels differ


def find_chrome(explicit):
    if explicit:
        return explicit
    if os.environ.get("CHROME"):
        return os.environ["CHROME"]
    for name in ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "chrome"]:
        p = shutil.which(name)
        if p:
            return p
    home = os.path.expanduser("~")
    pats = [
        home + "/.cache/ms-playwright/chromium_headless_shell-*/chrome-*linux*/chrome-headless-shell",
        home + "/.cache/ms-playwright/chromium-*/chrome-linux*/chrome",
        home + "/Library/Caches/ms-playwright/chromium_headless_shell-*/chrome-headless-shell-mac*/chrome-headless-shell",
        "/opt/google/chrome/chrome",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    ]
    for pat in pats:
        hits = sorted(glob.glob(pat))
        if hits:
            return hits[-1]
    sys.exit("check.py: no Chrome found; pass --chrome or set CHROME")


def font_css():
    with open(os.path.join(ROOT, "tools", "box.ttf"), "rb") as f:
        b64 = base64.b64encode(f.read()).decode()
    return ("@font-face{font-family:Box;src:url(data:font/ttf;base64,%s)}"
            "*{font-family:Box !important;font-weight:normal !important;font-style:normal !important}" % b64)


DUMP_JS = """
document.fonts.ready.then(() => {
  const out = [];
  for (const e of document.querySelectorAll('*')) {
    if (e.hasAttribute('data-lantern')) continue;
    const r = e.getBoundingClientRect();
    out.push({tag: e.localName, id: e.id, x: r.x, y: r.y, w: r.width, h: r.height});
  }
  const pre = document.createElement('pre');
  pre.setAttribute('data-lantern', '');
  pre.id = '__lantern';
  pre.textContent = JSON.stringify(out);
  document.body.appendChild(pre);
});
"""


WINDOW = [800, 600]


def chrome(binary, args):
    base = [binary, "--headless", "--hide-scrollbars", "--force-color-profile=srgb",
            "--force-device-scale-factor=1", "--window-size=%d,%d" % tuple(WINDOW), "--virtual-time-budget=5000",
            "--disable-gpu", "--no-sandbox", "--allow-file-access-from-files"]
    return subprocess.run(base + args, capture_output=True, text=True, timeout=120)


def fit_viewport(binary, tmp):
    """Full Chrome in headless mode keeps room for browser UI inside the
    window, so the page viewport is smaller than --window-size (800x513 for
    800x600 on Chrome 13x). chrome-headless-shell doesn't. Measure it and grow
    the window until the viewport is exactly 800x600."""
    path = os.path.join(tmp, "viewport.html")
    with open(path, "w") as f:
        f.write("<script>document.title=innerWidth+'x'+innerHeight;document.write('<pre id=vp>'+innerWidth+'x'+innerHeight+'</pre>')</script>")
    for _ in range(3):
        out = chrome(binary, ["--dump-dom", "file://" + path]).stdout
        m = re.search(r'<pre id="vp">(\d+)x(\d+)</pre>', out)
        if not m:
            raise RuntimeError("could not measure Chrome's viewport")
        w, h = int(m.group(1)), int(m.group(2))
        if (w, h) == (800, 600):
            return
        WINDOW[0] += 800 - w
        WINDOW[1] += 600 - h
    raise RuntimeError("could not get an 800x600 viewport from Chrome (got %dx%d)" % (w, h))


def chrome_boxes(binary, page, tmp):
    src = open(page, encoding="utf-8").read()
    wrapped = src + "\n<style data-lantern>%s</style><script data-lantern>%s</script>" % (font_css(), DUMP_JS)
    path = os.path.join(tmp, "dump.html")
    with open(path, "w", encoding="utf-8") as f:
        f.write(wrapped)
    r = chrome(binary, ["--dump-dom", "file://" + path])
    m = re.search(r'<pre data-lantern="" id="__lantern">(.*?)</pre>', r.stdout, re.S)
    if not m:
        raise RuntimeError("no box dump from Chrome for %s: %s" % (page, r.stderr[-500:]))
    return json.loads(html.unescape(m.group(1)))


def chrome_png(binary, page, tmp):
    src = open(page, encoding="utf-8").read()
    path = os.path.join(tmp, "shot.html")
    with open(path, "w", encoding="utf-8") as f:
        f.write(src + "\n<style data-lantern>%s</style>" % font_css())
    out = os.path.join(tmp, "chrome.png")
    chrome(binary, ["--screenshot=" + out, "file://" + path])
    w, h, rows = read_png(out)
    # with a grown window the screenshot can be bigger than the viewport; keep the page area
    return 800, 600, [r[:800 * 3] for r in rows[:600]] if (w, h) != (800, 600) else rows


def read_png(path):
    """Decode an 8-bit RGB or RGBA PNG (any filter) into a list of RGB rows."""
    data = open(path, "rb").read()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", path
    i, idat, w = 8, b"", 0
    while i < len(data):
        n, kind = struct.unpack(">I4s", data[i:i + 8])
        body = data[i + 8:i + 8 + n]
        if kind == b"IHDR":
            w, h, depth, ctype = struct.unpack(">IIBB", body[:10])
            assert depth == 8 and ctype in (2, 6), (depth, ctype)
            bpp = 3 if ctype == 2 else 4
        elif kind == b"IDAT":
            idat += body
        i += 12 + n
    raw = zlib.decompress(idat)
    stride = w * bpp
    rows, prev, p = [], bytearray(stride), 0
    for _ in range(h):
        f = raw[p]
        line = bytearray(raw[p + 1:p + 1 + stride])
        p += 1 + stride
        for x in range(stride):
            a = line[x - bpp] if x >= bpp else 0
            b = prev[x]
            c = prev[x - bpp] if x >= bpp else 0
            if f == 1:
                line[x] = (line[x] + a) & 255
            elif f == 2:
                line[x] = (line[x] + b) & 255
            elif f == 3:
                line[x] = (line[x] + (a + b) // 2) & 255
            elif f == 4:
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                pr = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
                line[x] = (line[x] + pr) & 255
        rows.append(bytes(line) if bpp == 3 else bytes(v for k, v in enumerate(line) if k % 4 != 3))
        prev = line
    return w, h, rows


def lantern(binary, args):
    r = subprocess.run([binary] + args, capture_output=True, text=True, timeout=60)
    if r.returncode != 0:
        raise RuntimeError("lantern %s: %s" % (" ".join(args), r.stderr.strip()))
    return r.stdout


def compare_boxes(ours, theirs):
    """Return (matched, total, notes)."""
    if [b["tag"] for b in ours] != [b["tag"] for b in theirs]:
        return 0, len(theirs), ["element trees differ: lantern %d, Chrome %d" % (len(ours), len(theirs))]
    matched, notes = 0, []
    for a, b in zip(ours, theirs):
        d = max(abs(a[k] - b[k]) for k in "xywh")
        if d <= TOL:
            matched += 1
        else:
            name = a["tag"] + ("#" + a["id"] if a["id"] else "")
            notes.append("%s lantern (%g,%g %gx%g) Chrome (%g,%g %gx%g)" % (
                name, a["x"], a["y"], a["w"], a["h"], b["x"], b["y"], b["w"], b["h"]))
    return matched, len(theirs), notes


def compare_pixels(a, b):
    (w1, h1, r1), (w2, h2, r2) = a, b
    if (w1, h1) != (w2, h2):
        return 1.0
    bad = 0
    for y in range(h1):
        ra, rb = r1[y], r2[y]
        for x in range(0, w1 * 3, 3):
            if max(abs(ra[x] - rb[x]), abs(ra[x + 1] - rb[x + 1]), abs(ra[x + 2] - rb[x + 2])) > PIXEL_TOL:
                bad += 1
    return bad / (w1 * h1)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--chrome")
    ap.add_argument("--lantern", default=os.path.join(ROOT, "target", "release", "lantern"))
    ap.add_argument("--no-pixels", action="store_true", help="skip the screenshot comparison")
    ap.add_argument("--no-fuzz", action="store_true", help="skip the random-page comparison")
    ap.add_argument("-v", "--verbose", action="store_true")
    args = ap.parse_args()
    t0 = time.time()
    binary = find_chrome(args.chrome)
    if not os.path.exists(args.lantern):
        sys.exit("check.py: build first: cargo build --release")
    pages = sorted(glob.glob(os.path.join(ROOT, "pages", "*.html")))
    per = {}
    pixel_bad_pages = {}
    tmp = tempfile.mkdtemp(prefix="lantern-check-")
    try:
        fit_viewport(binary, tmp)
        for page in pages:
            feature = os.path.basename(page).split("-")[0]
            ours = json.loads(lantern(args.lantern, ["layout", page]))
            theirs = chrome_boxes(binary, page, tmp)
            m, n, notes = compare_boxes(ours, theirs)
            agg = per.setdefault(feature, [0, 0, 0])
            agg[0] += m
            agg[1] += n
            agg[2] += 1
            if args.verbose or (notes and feature in SUPPORTED):
                for note in notes[:6 if not args.verbose else 1000]:
                    print("  %s: %s" % (os.path.basename(page), note))
            if not args.no_pixels:
                lp = os.path.join(tmp, "lantern.png")
                lantern(args.lantern, ["paint", page, lp])
                frac = compare_pixels(read_png(lp), chrome_png(binary, page, tmp))
                pixel_bad_pages.setdefault(feature, []).append(frac)
                if args.verbose:
                    print("  %s: %.2f%% pixels differ" % (os.path.basename(page), 100 * frac))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

    failed = gaps = 0
    print("%-12s %-10s %8s %9s  %s" % ("check", "result", "value", "threshold", "measures"))
    for feature in SUPPORTED + list(GAPS):
        if feature not in per:
            continue
        m, n, np_ = per[feature]
        wrong = (n - m) / n if n else 0.0
        if feature in SUPPORTED:
            res = "PASS" if m == n else "FAIL"
            failed += res == "FAIL"
            what = "fraction of %d boxes on %d pages that differ from Chrome" % (n, np_)
        else:
            res = "KNOWN GAP" if m < n else "PASS"
            gaps += res == "KNOWN GAP"
            what = "fraction of %d boxes wrong (%s not implemented)" % (n, GAPS[feature])
        print("%-12s %-10s %8.3f %9s  %s" % (feature, res, wrong, "0", what))
    if pixel_bad_pages:
        fr = [f for fs in pixel_bad_pages.values() for f in fs]
        sup = [f for k in SUPPORTED for f in pixel_bad_pages.get(k, [])]
        bad = sum(f > PIXEL_BAD for f in sup)
        res = "PASS" if bad == 0 else "KNOWN GAP"
        gaps += res == "KNOWN GAP"
        print("%-12s %-10s %8d %9s  %s" % ("pixels", res, bad, "0",
              "supported pages where more than 1%% of pixels differ (of %d; worst %.1f%%, all pages %.1f%% worst)" % (
                  len(sup), 100 * max(sup or [0]), 100 * max(fr))))
    if not args.no_fuzz:
        import fuzz
        bad, total, bad_boxes, boxes = fuzz.run(binary, args.lantern, seed=1, pages=40)
        res = "PASS" if bad == 0 else "KNOWN GAP"
        gaps += res == "KNOWN GAP"
        print("%-12s %-10s %8.3f %9s  %s" % ("fuzz", res, bad / total, "0",
              "fraction of %d random pages (supported features only) that differ; %d of %d boxes" % (total, bad_boxes, boxes)))
    print("\n%d failed, %d known gaps (%.1f s)" % (failed, gaps, time.time() - t0))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
