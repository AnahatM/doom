"""The glass at the top of a page: a still, and a loop that plays over it while somebody looks (art.js).

site/art has a folder for each page, with files of these names, each as .avif and .webp:
    still-<look>-<width>   across the head, with the glass at the right and room for words at the left
    phone-<look>-768       for a narrow screen, where it lies below the words
    loop-<look>-<width> and loop-phone-<look>-640, as .av1.mp4 and .h264.mp4, where there is a loop. It begins with the still.
A look is `vivid`, `vivid-day` for the light theme, or `lime`, which is the same at any time. The ground is part of the picture.
"""
import html, json, os, re, shutil
from common import HERE, MAKING

# The pages that begin in lime. All others begin in the green of the first page.
LIME = ("new", "questions", "posts", "press", "site-map")
FOLDER = os.path.join(HERE, "art")
with open(os.path.join(FOLDER, "art.json"), encoding="utf-8") as fh: WORDS = json.load(fh)

def copy(): shutil.copytree(FOLDER, os.path.join(MAKING, "art"), ignore=shutil.ignore_patterns("art.json"))

def one(name, look, when, root):
    files = os.listdir(os.path.join(FOLDER, name))
    def widths(kind):
        found = sorted(int(m[1]) for f in files if (m := re.fullmatch(rf"still-{look}-(\d+)\.{kind}", f)))
        return ", ".join(f"{root}art/{name}/still-{look}-{w}.{kind} {w}w" for w in found)
    narrow = "".join(f'<source media="(max-width: 54rem)" type="image/{kind}" srcset="{root}art/{name}/phone-{look}-768.{kind}">' for kind in ("avif", "webp"))
    loops = ""
    for key, start in (("phone", f"loop-phone-{look}-"), ("wide", f"loop-{look}-")):
        film = next((f for f in sorted(files) if re.fullmatch(re.escape(start) + r"\d+\.h264\.mp4", f)), None)
        if film: loops += f' data-{key}="{root}art/{name}/{film.removesuffix(".h264.mp4")}"'
    # The picture of the other theme is not shown, and so it is not fetched either. What is the same at any time comes at once.
    load = 'loading="lazy"' if when else 'fetchpriority="high"'
    return (f'<picture class="art{when and " " + when}"{loops}>{narrow}<source type="image/avif" srcset="{widths("avif")}" sizes="100vw"><img src="{root}art/{name}/still-{look}-1280.webp" srcset="{widths("webp")}" sizes="100vw" '
            f'width="1280" height="480" alt="{html.escape(WORDS[name])}" {load} decoding="async"></picture>')

def picture(name, root=""):
    """The picture of a page, or the two for night and day."""
    if name in LIME: return one(name, "lime", "", root)
    return one(name, "vivid", "by-night", root) + one(name, "vivid-day", "by-day", root)

def head(name, root=""):
    """The opening tag of the head of a page, with its picture."""
    return f'<header class="masthead calm {"on-lime" if name in LIME else "vivid"}">{picture(name, root)}'
