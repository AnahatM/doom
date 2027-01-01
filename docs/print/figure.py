#!/usr/bin/env python3
"""Draws figure 4 of the paper from docs/compare/results-flaws.txt: what happens to 20 flaws in each language.

    pip install pillow
    python docs/print/figure.py             # writes docs/print/flaws.png and, in dark colours, docs/assets/paper-flaws.png
    python docs/print/figure.py --check     # only looks, with exit code 1 if the numbers in the pictures are old

The words are in Public Sans, a free font (https://public-sans.digital.gov), which has to be installed.
"""
import glob, os, sys
from PIL import Image, ImageDraw, ImageFont
from PIL.PngImagePlugin import PngInfo

HERE = os.path.dirname(os.path.abspath(__file__))
DOCS = os.path.dirname(HERE)
KINDS = ("does not build", "safe or not possible", "stops while running", "gets through")
# Ground, words, quiet words, and one colour for each kind.
LIGHT = "#ffffff", "#191919", "#515151", ("#2f8034", "#94cf56", "#cdeba7", "#e4e3df")
DARK = "#08200f", "#e2eed0", "#b9c7ac", ("#b4ff01", "#6cc212", "#397312", "#344936")
LEFT, WIDE, TOP, STEP, HIGH = 159, 990.5, 163, 67.2, 46
FONTS = [os.path.join(os.environ.get("LOCALAPPDATA", ""), "Microsoft", "Windows", "Fonts"), r"C:\Windows\Fonts", os.path.expanduser("~/.local/share/fonts"), os.path.expanduser("~/Library/Fonts"), "/usr/share/fonts/**"]

def counted():
    """[(language, how many flaws end in each of the KINDS)], the best first."""
    found = {}
    with open(os.path.join(DOCS, "compare", "results-flaws.txt"), encoding="utf-8") as f:
        for line in f:
            if line.startswith("=="): counts = found[line.split()[1]] = [0] * 4
            elif line.strip() and not line.startswith(" "):
                begins = {"REFUSED": 0, "SAFE": 1, "not": 1, "stopped,": 2, "THROUGH": 3}
                counts[begins[line[10:].split()[0]]] += 1
    if any(sum(c) != 20 for c in found.values()): sys.exit("results-flaws.txt does not have 20 flaws for each language")
    return sorted(found.items(), key=lambda one: (one[1][3], one[0] != "C#", one[0]))

def font(size, weight):
    path = next((p for folder in FONTS for p in glob.glob(os.path.join(folder, "PublicSans-VariableFont*.ttf"), recursive=True)), None)
    if not path: sys.exit("the font Public Sans is not installed: https://public-sans.digital.gov")
    made = ImageFont.truetype(path, size); made.set_variation_by_axes([weight])
    return made

def draw(path, rows, colours, says):
    ground, words, quiet, kinds = colours
    picture = Image.new("RGB", (1344, 678), ground)
    pen, plain = ImageDraw.Draw(picture), font(22.9, 400)
    others = min(counts[3] for name, counts in rows if name != "Doom")
    pen.text((28, 46), f"{dict(rows)['Doom'][3]} of 20 flaws get through in Doom; in the others at least {others}", words, font(30.3, 600), "ls")
    x = LEFT
    for kind, colour in zip(KINDS, kinds):
        pen.rectangle((x, 82, x + 20, 102), colour)
        pen.text((x + 32, 101), kind, quiet, plain, "ls")
        x += 32 + pen.textlength(kind, plain) + 32
    for at, (name, counts) in enumerate(rows):
        y, done = TOP + at * STEP, 0
        pen.text((LEFT - 22, y + 32), name, words, plain, "rs")
        for count, colour in zip(counts, kinds):
            if count: pen.rectangle((round(LEFT + done * WIDE / 20), round(y), round(LEFT + (done + count) * WIDE / 20) - 1, round(y) + HIGH - 1), colour)
            done += count
        pen.text((LEFT + WIDE + 18, y + 32), f"{counts[3]} through", words, plain, "ls")
    told = PngInfo(); told.add_text("numbers", says)
    picture.save(path, pnginfo=told, optimize=True)

def main():
    rows = counted()
    says = "; ".join(f"{name} {' '.join(map(str, counts))}" for name, counts in rows)
    pictures = {os.path.join(HERE, "flaws.png"): LIGHT, os.path.join(DOCS, "assets", "paper-flaws.png"): DARK}
    if "--check" in sys.argv:
        old = [path for path in pictures if Image.open(path).info.get("numbers") != says]
        print("\n".join(f"{path} is old" for path in old) or "nothing is old")
        return bool(old)
    for path, colours in pictures.items(): draw(path, rows, colours, says)
    print(says)

if __name__ == "__main__":
    sys.exit(main())
