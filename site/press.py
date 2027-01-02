"""The page for people who write about Doom, and the archive with the logo, the colours, the texts and some pictures."""
import html, io, os, re, shutil, zipfile
import draw
from common import AUTHOR, HERE, MAKING, REPO, ROOT

TEXTS = (("In one line", "Doom is a programming language with built-in security, enforced at the machine level."),
         ("In 25 words", "Doom is a programming language with built-in security. The compiler refuses known flaws, a judge checks the sealed program, and the machine checks every effect."),
         ("In 50 words", "Doom is a programming language with built-in security. Glue a stranger’s text into SQL and it refuses to build. Send a key to a server and it refuses to build. Forge bytecode that breaks the rules and the machine stops it. No comment, flag or setting switches a check off."),
         ("In 100 words", "Doom is an open-source programming language with built-in security, developed by Anahat Mudgal. You write ordinary code. The compiler repairs what has one right answer, such as values in SQL and HTML, and refuses what only you can decide, such as whose invoice an address may open. A judge checks the sealed program before it runs. Then the machine labels every value as untrusted, secret or personal and checks each effect while the program runs, even if somebody wrote the bytecode by hand. No comment, flag or setting switches a check off. Version 0.2 is an early preview, not audited, for learning and experiments."))
# File, the ground that it is made for, and what it is.
LOGOS = (("doom-logo-beside", "night", "With the name, for dark grounds"), ("doom-logo-beside-for-light", "white", "With the name, for light grounds"), ("doom-mark", "night", "The mark alone"), ("doom-mark-for-light", "white", "The mark, for light grounds"), ("doom-logo", "night", "The tile, for icons"), ("doom-logo-lime", "night", "The tile in lime"),
         ("doom-mark-white", "night", "One colour, white"), ("doom-mark-black", "white", "One colour, black"), ("doom-mark-dark", "lime", "Dark green, for lime"))
COLOURS = (("Lime", draw.LIME, "Buttons, marks, the one thing that matters"), ("Night", draw.NIGHT, "The ground"), ("Light", draw.TEXT, "Words on the ground"), ("Hedge", draw.HEDGE, "Lines and quiet parts"), ("Leaf", draw.LEAF, "The second green"), ("Glare", draw.GLARE, "Where light falls"))
SHOTS = (("assets/social-preview.jpg", "Insecure code is doomed"), ("apps/ledger.webp", "Ledger, an app for invoices in Doom"), ("apps/helpdesk.webp", "Helpdesk, with pages that follow what happens"), ("apps/watchtower.webp", "Watchtower, with tools for AI agents"))
FOLDER = os.path.join(HERE, "press", "logo")

def archive(site):
    """All of it in one file. Without the time of the build, so that the same files give the same archive."""
    def data(*path):
        with open(os.path.join(*path), "rb") as fh: return fh.read()
    words = "\n\n".join(f"{name}\n{text}" for name, text in TEXTS) + "\n\nColours\n" + "\n".join(f"{n} {c}" for n, c, _ in COLOURS)
    words += f"\n\nThe name\nDoom, with one capital letter. In the first sentence: the Doom programming language.\nThe project is not affiliated with, sponsored by or endorsed by id Software, ZeniMax Media or Microsoft.\n\nSite {site}\nCode {REPO}\n"
    files = {"README.txt": words.encode("utf-8"), **{f"logo/{n}": data(FOLDER, n) for n in sorted(os.listdir(FOLDER))}, **{f"pictures/{n}.webp": data(HERE, "apps", f"{n}.webp") for n in ("ledger", "helpdesk", "watchtower")},
             "pictures/insecure-code-is-doomed.jpg": data(ROOT, "docs", "assets", "social-preview.jpg")}
    held = io.BytesIO()
    with zipfile.ZipFile(held, "w", zipfile.ZIP_DEFLATED) as box:
        for name, content in files.items():
            entry = zipfile.ZipInfo(f"doom-brand/{name}", (2027, 1, 1, 0, 0, 0))
            entry.compress_type, entry.external_attr = zipfile.ZIP_DEFLATED, 0o644 << 16
            box.writestr(entry, content)
    return held.getvalue()

def page(shell, times):
    shutil.copytree(FOLDER, os.path.join(MAKING, "press-kit"))
    whole = archive(shell.site)
    with open(os.path.join(MAKING, "doom-brand.zip"), "wb") as fh: fh.write(whole)
    def logo(name, ground, says):
        png = next(n for n in sorted(os.listdir(FOLDER)) if re.fullmatch(rf"{name}-\d+\.png", n))
        return f'<li><div class="stand on-{ground}"><img src="press-kit/{name}.svg" alt="{says}" loading="lazy"></div><p><b>{says}</b><span><a href="press-kit/{name}.svg" download>SVG</a><a href="press-kit/{png}" download>PNG</a></span></p></li>'
    return dict(home=AUTHOR[1], site=shell.site, size=f"{len(whole) / 1e6:.1f} MB", texts="".join(f'<article class="card glass"><h3>{name}</h3><p id="text-{i}">{html.escape(text, quote=False)}</p><button type="button" class="button deep small" data-copy="text-{i}">Copy</button></article>' for i, (name, text) in enumerate(TEXTS)),
                logos="".join(logo(*l) for l in LOGOS), colours="".join(f'<li><svg viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true"><rect width="1" height="1" fill="{c}"/></svg><b>{n}</b><code>{c}</code><span>{says}</span></li>' for n, c, says in COLOURS),
                shots="".join(f'<li><a href="{src}" download><img src="{src}" alt="" loading="lazy"><span>{says}</span></a></li>' for src, says in SHOTS))
