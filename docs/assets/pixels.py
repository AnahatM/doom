#!/usr/bin/env python3
"""Makes the PNG and ICO files of the file icons from the drawings of draw.py, and puts copies where the editors need them.

    NODE_PATH=<folder with playwright-core> python3 docs/assets/pixels.py

Only who changes a drawing needs this, and Chrome with it. The results are in the repository.
"""
import json, os, shutil, struct, subprocess
from base64 import b64decode
import draw

ICONS = os.path.join(draw.HERE, "icons")
EDITORS = os.path.join(os.path.dirname(os.path.dirname(draw.HERE)), "editors")
SMALL, LARGE = (16, 20, 24), (32, 48, 64, 128, 256)
WINDOWS = (16, 20, 24, 32, 48, 64, 256)

# Reads a list of [svg, size] and answers with the PNGs in Base64.
CHROME = """
const { chromium } = require("playwright-core");
(async () => {
  const pictures = JSON.parse(require("fs").readFileSync(0, "utf8")), made = [];
  const browser = await chromium.launch({ channel: "chrome" }), page = await browser.newPage();
  for (const [svg, size] of pictures) {
    await page.setViewportSize({ width: size, height: size });
    await page.setContent(`<style>html,body{margin:0;background:transparent}svg{display:block;width:${size}px;height:${size}px}</style>${svg}`);
    made.push((await page.screenshot({ omitBackground: true })).toString("base64"));
  }
  await browser.close();
  console.log(JSON.stringify(made));
})();
"""

def ico(pictures):
    """An icon file: a header, one entry of 16 bytes for each picture, then the pictures as PNG. 0 stands for 256."""
    at, entries = 6 + 16 * len(pictures), b""
    for size, png in pictures:
        entries += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(png), at)
        at += len(png)
    return struct.pack("<HHH", 0, 1, len(pictures)) + entries + b"".join(png for _, png in pictures)

def write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as fh: fh.write(data)

def main():
    wanted = [(kind, size) for kind in draw.FILES for size in SMALL + LARGE]
    drawings = [(draw.small_icon(kind, size) if size in SMALL else draw.file_icon(kind), size) for kind, size in wanted]
    done = subprocess.run(["node", "-e", CHROME], input=json.dumps(drawings), capture_output=True, text=True, encoding="utf-8")
    if done.returncode: raise SystemExit(done.stderr)
    png = dict(zip(wanted, map(b64decode, json.loads(done.stdout))))
    draw.files()
    for kind in draw.FILES:
        for size in SMALL + LARGE: write(os.path.join(ICONS, f"{kind}-{size}.png"), png[kind, size])
        write(os.path.join(ICONS, f"{kind}.ico"), ico([(size, png[kind, size]) for size in WINDOWS]))
        os.makedirs(os.path.join(EDITORS, "vscode", "icons"), exist_ok=True)
        shutil.copy(os.path.join(ICONS, f"{kind}-small.svg"), os.path.join(EDITORS, "vscode", "icons", f"{kind}.svg"))
        for size, name in ((16, ""), (32, "@2x"), (48, "@3x")):
            write(os.path.join(EDITORS, "sublime", "icons", f"file_type_doom_{kind}{name}.png"), png[kind, size])

if __name__ == "__main__": main()
