"""Keeps the look in one place. Every style file but css/tokens.css may only use the names that stand there: a colour, a size, a
time, a layer or a font written anywhere else is an error, and so is a style in a page. The build runs this.

What is free: 0, per cent, fr, ch and em (they follow what is around them), shares of the screen (vw, vh, dvh), numbers without a
unit, and the widths of @media, which cannot be variables. A size that belongs to one drawing alone is named in DRAWN.
"""
import os, re
from common import HERE

CSS = os.path.join(HERE, "css")
RAW = re.compile(r"#[0-9a-fA-F]{3,8}\b|\b(?:rgb|hsl|oklch)a?\(|(?<![\w.-])-?\d*\.?\d+(?:rem|px|ms|s)\b|cubic-bezier\(|z-index: *-?\d|font-family: *[\"A-Z]|(?<![-\w])(?:lime|white|black|red|green)(?![-\w])")
# Sizes of one drawing or one list, which mean nothing to any other part.
DRAWN = {
    "home.css": ("80rem", "36.8rem", "48rem", "16rem", "0rem", "18.4rem", "19.2rem", "90s", "60s", "140s", "48s", "44.8rem", "41.6rem", "8rem", "43.2rem", "19rem"),
    "live.css": ("5.6rem", "8rem", "18.4rem", "13.6rem", "1.12rem", "5px"),
    "docs.css": ("11.2rem", "27.2rem", "48rem", "1.2rem", "10.4rem", "13.6rem", "26.4rem", "21.6rem", "16.8rem", "1.6rem", "11.6rem", "1px"),
    "rooms.css": ("49.6rem", "4.4rem", "19.2rem", "16rem", "33.6rem"),
    "shapes.css": ("48rem", "14px", "12.5px", "8px", "96px", "94px", "35.2rem"),
    "bar.css": ("1.4rem", "16.8rem", "15.2rem", "13.2rem", "11.2rem", "2.8rem"),
    "section.css": ("49.6rem", "22rem", "38rem", "44rem", "35.2rem", "24rem", "26rem"), "glass.css": (), "stage.css": (), "foot.css": (), "lists.css": ("27.2rem",), "search.css": ("36.8rem",), "base.css": ("1px",), "code.css": (), "button.css": (), "tabs.css": (),
}

def bare(text):
    """A style file without its remarks, its addresses, and the conditions of @media, line by line."""
    text = re.sub(r"/\*.*?\*/", lambda m: re.sub(r"[^\n]", " ", m[0]), text, flags=re.S)
    text = re.sub(r"url\([^)]*\)|local\([^)]*\)", " ", text)
    text = re.sub(r"@(?:media|supports|font-face)[^{]*\{", " ", text)
    return text

def check():
    """[what is wrong and where]."""
    wrong = []
    known = set(re.findall(r"(--[\w-]+) *:", open(os.path.join(CSS, "tokens.css"), encoding="utf-8").read())) | {f"--{n}" for n in ("night", "moss", "hedge", "leaf", "fern", "lime", "glare", "light", "quiet-green", "white")}
    # Set by a script, or by a part for what is inside of it.
    local = {"--mx", "--my", "--ex", "--ey", "--near", "--left", "--wide", "--shown", "--read", "--x", "--y", "--lit", "--own", "--tx", "--ty", "--pull", "--kind"}
    for name in sorted(os.listdir(CSS)):
        if name == "tokens.css": continue
        with open(os.path.join(CSS, name), encoding="utf-8") as fh: text = bare(fh.read())
        mine = known | local | set(re.findall(r"(--[\w-]+) *:", text))
        used = set()
        for number, line in enumerate(text.splitlines(), 1):
            if "font-family: Archivo;" in line or "font-family: \"" in line and "src:" in line: continue
            for found in RAW.findall(line):
                if found.strip() == "#000" or found in DRAWN.get(name, ()) or found.lstrip("-") in DRAWN.get(name, ()):
                    used.add(found.lstrip("-"))
                    continue
                wrong.append(f"site/css/{name}:{number}: `{found}` belongs into tokens.css")
            for variable in re.findall(r"var\((--[\w-]+)", line):
                if variable not in mine: wrong.append(f"site/css/{name}:{number}: there is no {variable}")
        for size in DRAWN.get(name, ()):
            if size.lstrip("-") not in used: wrong.append(f"site/style_check.py: {name} does not use {size} any more")
    return wrong

def pages(texts):
    """`texts`: {page: its HTML}. A style in a page would also need a wider policy in _headers."""
    return [f"{page}: has a style of its own: {m[0][:60]}" for page, text in texts.items() for m in [re.search(r'<[a-z][^<>]*\sstyle="[^"]*"', text)] if m]

if __name__ == "__main__":
    print("\n".join(check()) or "only names of tokens.css")
