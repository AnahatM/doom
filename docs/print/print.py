#!/usr/bin/env python3
"""Makes the printed documents from their Markdown: the paper and the beginner's guide, as PDF and as Word files.

    pip install python-docx pymupdf pillow
    python docs/print/print.py                       # writes docs/pdf/*.pdf
    python docs/print/print.py --out FOLDER          # also the Word files, and a picture of each page to look at
    python docs/print/print.py --release             # the same, and refuses what a release must not have

LibreOffice turns the Word files into PDFs. style.docx holds the fonts, colours and margins; change it in Word. The pictures of the
paper are here in light colours. The site has the same ones for a dark page in docs/assets.

It stops if something would be lost or wrong: a line of a program that is too long for the page, a table that is too wide, a picture
or a section that is not there, a word that a table breaks, or a reference without a source or the other way round.
"""
import argparse, os, re, shutil, subprocess, sys, tempfile, textwrap
import docx
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.opc.constants import RELATIONSHIP_TYPE
from docx.shared import Inches, Pt

HERE = os.path.dirname(os.path.abspath(__file__))
DOCS = os.path.dirname(HERE)
SITE = "https://doom.anahatmudgal.com/docs/"
WIDTH = 9360            # of the text on a page, in twentieths of a point
LONGEST = 82            # characters of a line of code that fit on the page
OPEN = "TODO-RELEASE"   # stands where a number is measured only for a release

DOCUMENTS = {
    "paper": ("doom-paper.pdf", "Doom a programming language that treats known security flaws like syntax errors", "The design, the evaluation and the performance of Doom"),
    "beginners-guide": ("beginners-guide.pdf", "How to write programs in Doom a beginner's guide in five examples", "A beginner's guide to the Doom programming language"),
}
PICTURES = {"paper-gates": "gates", "paper-request": "request", "paper-agent": "agent", "paper-flaws": "flaws"}

# ---- Markdown: the part of it that these two texts use. Anything else is an error, so that nothing disappears.

def blocks(text):
    """(kind, content) for each block: heading, code, table, picture, quote, bullets, numbers or text."""
    lines, at, out = text.replace("\r", "").split("\n"), 0, []
    item = re.compile(r"(- |\d+\. )(.*)")
    while at < len(lines):
        line = lines[at]
        if not line.strip(): at += 1; continue
        if line.startswith("```"):
            end = next(i for i in range(at + 1, len(lines)) if lines[i].startswith("```"))
            out.append(("code", "\n".join(lines[at + 1:end]))); at = end + 1
        elif found := re.match(r"(#{1,3}) (.*)", line): out.append((f"heading {len(found[1])}", found[2])); at += 1
        elif found := re.fullmatch(r"!\[(.*)\]\(assets/([\w-]+)\.png\)", line): out.append(("picture", (found[1], found[2]))); at += 1
        elif line.startswith("|"):
            rows = []
            while at < len(lines) and lines[at].startswith("|"):
                rows.append([c.strip().replace("\\|", "|") for c in re.split(r"(?<!\\)\|", lines[at].strip())[1:-1]]); at += 1
            if any(len(r) != len(rows[0]) for r in rows): sys.exit(f"line {at}: a row of this table has another number of cells")
            out.append(("table", [rows[0]] + rows[2:]))
        elif line.startswith("> "):
            quote = []
            while at < len(lines) and lines[at].startswith(">"): quote.append(lines[at][1:].strip()); at += 1
            out.append(("quote", " ".join(quote)))
        elif found := item.match(line):
            kind, items = "bullets" if found[1] == "- " else "numbers", []
            while at < len(lines):
                if found := item.match(lines[at]): items.append(found[2])
                elif lines[at].startswith("  ") and lines[at].strip(): items[-1] += " " + lines[at].strip()
                else: break
                at += 1
            out.append((kind, items))
        elif line[0] in "*+<" and not re.match(r"\*{1,2}\w", line): sys.exit(f"line {at + 1} is Markdown that print.py does not know: {line[:60]}")
        else:
            part = []
            while at < len(lines) and lines[at].strip() and not re.match(r"```|#{1,3} |\||> |!\[", lines[at]): part.append(lines[at].strip()); at += 1
            out.append(("text", " ".join(part)))
    return out

PIECES = re.compile(r"`([^`]+)`|\[((?:[^\[\]`]|`[^`]*`)+)\]\(([^)\s]+)\)|\*\*(.+?)\*\*|(?<![\w\\*])\*([^*]+)\*(?!\w)")

def pieces(text, bold=False, italic=False):
    """(text, bold, italic, code, address) for each part of a paragraph."""
    plain = lambda t: re.sub(r"\\([\\*_<>\[\]{}|`#])", r"\1", t)
    at = 0
    for m in PIECES.finditer(text):
        if m.start() > at: yield plain(text[at:m.start()]), bold, italic, False, None
        if m[1]: yield m[1], bold, italic, True, None
        elif m[2]: yield plain(m[2].replace("`", "")), bold, italic, False, m[3]
        elif m[4]: yield from pieces(m[4], True, italic)
        else: yield from pieces(m[5], bold, True)
        at = m.end()
    if at < len(text): yield plain(text[at:]), bold, italic, False, None

def bare(text): return "".join(p[0] for p in pieces(text))

def address(link):
    """Where a link of the Markdown leads on paper: a guide is a page of the site."""
    if re.match(r"https?://", link): return link
    page, _, part = link.partition("#")
    if not page: return None
    path = os.path.normpath(os.path.join(DOCS, page))
    if not os.path.exists(path): sys.exit(f"{link} leads nowhere")
    if page.endswith(".md") and os.path.dirname(path) == DOCS: return SITE + page[:-3] + ".html" + (f"#{part}" if part else "")
    return "https://github.com/doom-lang/doom/blob/main/" + os.path.relpath(path, os.path.dirname(DOCS)).replace("\\", "/")

# ---- Word

def element(name, **values):
    e = OxmlElement(name)
    for k, v in values.items(): e.set(qn("w:" + k), str(v))
    return e

class Paper:
    def __init__(self):
        self.doc = docx.Document(os.path.join(HERE, "style.docx"))
        self.body = self.doc.element.body
        self.end = self.body.find(qn("w:sectPr"))

    def add(self, e): self.end.addprevious(e); return e

    def run(self, text, bold=False, italic=False, style=None):
        r = OxmlElement("w:r")
        if bold or italic or style:
            look = r.get_or_add_rPr()
            if style: look.append(element("w:rStyle", val=style))
            for on, names in ((bold, ("w:b", "w:bCs")), (italic, ("w:i", "w:iCs"))):
                if on: look.extend([OxmlElement(n) for n in names])
        for n, line in enumerate(text.split("\n")):
            if n: r.append(OxmlElement("w:br"))
            t = OxmlElement("w:t"); t.text = line; t.set("{http://www.w3.org/XML/1998/namespace}space", "preserve"); r.append(t)
        return r

    def fill(self, p, text, style=None):
        for part, bold, italic, code, link in pieces(text):
            to = address(link) if link else None
            r = self.run(part, bold, italic, "CodeChar" if code else "Hyperlink" if to else style)
            if to:
                h = OxmlElement("w:hyperlink"); h.set(qn("r:id"), self.doc.part.relate_to(to, RELATIONSHIP_TYPE.HYPERLINK, is_external=True)); h.append(r); r = h
            p.append(r)
        return p

    def paragraph(self, text="", style=None, number=None, after=None, together=()):
        p = OxmlElement("w:p"); look = p.get_or_add_pPr()
        if style: look.append(element("w:pStyle", val=style))
        for name in together: look.append(OxmlElement(name))
        if number is not None:
            n = OxmlElement("w:numPr"); n.append(element("w:ilvl", val=0)); n.append(element("w:numId", val=number)); look.append(n)
        if after is not None: look.append(element("w:spacing", after=after))
        return self.fill(p, text)

    def numbered(self):
        """A list that begins at 1 again. In style.docx the first kind of list has points and the second one numbers."""
        all_ = self.doc.part.numbering_part.element
        number = 1 + max(int(n.get(qn("w:numId"))) for n in all_.findall(qn("w:num")))
        n = element("w:num", numId=number); n.append(element("w:abstractNumId", val=1))
        over = element("w:lvlOverride", ilvl=0); over.append(element("w:startOverride", val=1)); n.append(over); all_.append(n)
        return number

    def picture(self, path, about, width, number):
        p = self.doc.add_paragraph(); p.paragraph_format.keep_with_next = True; p.paragraph_format.space_after = Pt(6)
        shape = p.add_run().add_picture(path, width=width)
        for side in ("distT", "distB", "distL", "distR"): shape._inline.set(side, "0")
        shape._inline.docPr.set("id", str(number)); shape._inline.docPr.set("descr", about)
        return p._p

    def table(self, rows):
        size = widths(rows)
        t = OxmlElement("w:tbl"); look = OxmlElement("w:tblPr"); t.append(look)
        look.extend([element("w:tblStyle", val="TableGrid"), element("w:tblW", w=sum(size), type="dxa"), element("w:tblLayout", type="fixed"),
                     element("w:tblLook", val="04A0", firstRow=1, lastRow=0, firstColumn=0, lastColumn=0, noHBand=0, noVBand=1)])
        grid = OxmlElement("w:tblGrid"); grid.extend([element("w:gridCol", w=w) for w in size]); t.append(grid)
        for n, row in enumerate(rows):
            r = OxmlElement("w:tr"); rules = OxmlElement("w:trPr"); rules.append(OxmlElement("w:cantSplit")); r.append(rules)
            if n == 0: rules.append(OxmlElement("w:tblHeader"))
            # A short table stays in one piece, and the head of a long one with its first rows.
            keep = n < len(rows) - 1 if len(rows) <= 11 else n < 2
            for w, cell in zip(size, row):
                c = OxmlElement("w:tc"); of = OxmlElement("w:tcPr"); of.append(element("w:tcW", w=w, type="dxa")); c.append(of)
                if n == 0: of.append(element("w:shd", val="clear", color="auto", fill="E1F2C9"))
                p = OxmlElement("w:p")
                if keep: p.get_or_add_pPr().append(OxmlElement("w:keepNext"))
                c.append(self.fill(p, cell, None if n else "TableHead")); r.append(c)
            t.append(r)
        return t

def fitted(code):
    """A program gets smaller letters if a line is too long, and what Doom says gets another line. (text, half points or None)"""
    longest = max(map(len, code.split("\n")))
    if longest <= LONGEST: return code, None
    if "fn main()" in code or "\n    db.exec(" in code:
        return code, next((size for size in (19, 18, 17, 16) if longest <= LONGEST * 20 // size), None) or sys.exit(f"a line of a program has {longest} characters: {code[:40]}")
    break_ = lambda l: textwrap.wrap(l, LONGEST, subsequent_indent=re.match(" *", l)[0] + "    ", break_long_words=False, break_on_hyphens=False) or [""]
    return "\n".join(part for l in code.split("\n") for part in (break_(l) if len(l) > LONGEST else [l])), None

def widths(rows):
    """Columns as wide as their text needs, and no word broken. The numbers are twentieths of a point at 10 points."""
    letter, room = 113, 250
    # In a program all letters have one width.
    wide = lambda c, code: 1.08 if code else 1.25 if c.isupper() or c in "mwMW_@" else 0.62 if c in "iljtf.,:;' |" else 1
    cells = [[[(ch, p[3], n == 0) for p in pieces(c) for ch in p[0]] for n, c in enumerate(column)] for column in zip(*rows)]
    # The letters of the head are a little larger.
    size = lambda chars: int(sum(wide(c, code) * (1.15 if head else 1) for c, code, head in chars) * letter)
    def words(chars):
        """The parts between two blanks."""
        cut = [-1, *(n for n, (c, *_) in enumerate(chars) if c == " "), len(chars)]
        return [chars[a + 1:b] for a, b in zip(cut, cut[1:])]
    least = [max(size(w) for c in column for w in words(c)) + room for column in cells]
    whole = [max(size(c) for c in column) + room for column in cells]
    if sum(least) > WIDTH: sys.exit(f"a table is too wide for the page: {rows[0]}")
    if sum(whole) <= WIDTH: return whole
    # What is left goes to the columns with the most text, so that the rows get about the same height.
    text = [max(w - l, 0) ** 0.72 for w, l in zip(whole, least)]
    left = WIDTH - sum(least)
    return [min(w, l + int(left * t / sum(text))) for w, l, t in zip(whole, least, text)]

def word(name, parts, title, subject, out):
    paper, pictures = Paper(), 0
    banner = paper.picture(os.path.join(HERE, "banner.jpg"), "Doom, the programming language with built-in security", Inches(6.5), 100)
    paper.add(banner)
    for at, (kind, content) in enumerate(parts):
        after = parts[at + 1][0] if at + 1 < len(parts) else None
        if kind.startswith("heading"): paper.add(paper.paragraph(content, "Heading" + kind[-1]))
        elif kind == "code":
            content, size = fitted(content)
            p = paper.paragraph(style="Code", together=["w:keepLines"] if content.count("\n") < 48 else [])
            line = paper.run(content); paper.add(p); p.append(line)
            if size: line.get_or_add_rPr().append(element("w:sz", val=size))
        elif kind == "table":
            paper.add(paper.table(content))
            gap = paper.add(paper.paragraph(after=0)); of = OxmlElement("w:rPr"); of.append(element("w:sz", val=10)); gap.find(qn("w:pPr")).append(of)
        elif kind == "picture":
            pictures += 1
            if content[1] not in PICTURES: sys.exit(f"{content[1]}.png has no light picture in docs/print")
            paper.add(paper.picture(os.path.join(HERE, PICTURES[content[1]] + ".png"), content[0], Inches(6.0), pictures))
        elif kind == "quote": paper.add(paper.paragraph(content, "Quote"))
        elif kind in ("bullets", "numbers"):
            number = paper.numbered() if kind == "numbers" else 2
            for item in content: paper.add(paper.paragraph(item, "ListParagraph", number))
        else:
            # The words before a list, a table or a program stay with it.
            leads = after == "code" or content.rstrip().endswith(":") and after not in ("text", None)
            paper.add(paper.paragraph(content, after=120, together=["w:keepNext"] if leads else []))
    about = paper.doc.core_properties
    about.title, about.subject, about.author, about.keywords = title, subject, "Anahat Mudgal", "Doom, programming language, security"
    about.comments = about.last_modified_by = ""; about.revision = 1
    paper.doc.save(out)

# ---- Checks

def check(name, text, parts, release):
    wrong = []
    heads = {m[1] for k, c in parts if k.startswith("heading") and (m := re.match(r"(\d+(?:\.\d+)?)\.? ", c))}
    prose = "\n".join(c if isinstance(c, str) else "\n".join(map(str, c)) for k, c in parts if k not in ("code", "picture"))
    if name == "paper":
        for listed in re.findall(r"Sections? (\d[\d., and to]*)", prose):
            wrong += [f"there is no Section {n}" for n in re.findall(r"\d+(?:\.\d+)?", listed) if n not in heads]
        numbers = [k for k, c in parts if k == "numbers"]
        sources = len(next(c for k, c in reversed(parts) if k == "numbers"))
        body = re.sub(r"^```.*?^```", "", text[:text.index("## References")], flags=re.M | re.S)
        used = {int(n) for group in re.findall(r"\[(\d+(?:, \d+)*)\](?!\()", body) for n in group.split(", ")}
        wrong += [f"[{n}] is not in the list of references" for n in sorted(used) if n > sources]
        wrong += [f"nothing refers to source {n}" for n in range(1, sources + 1) if n not in used]
        figures = [c[0] for k, c in parts if k == "picture"]
        said = [int(n) for n in re.findall(r"^\*Figure (\d+)\.", text, re.M)]
        if said != list(range(1, len(figures) + 1)): wrong.append(f"the figures are numbered {said}")
        wrong += [f"there is no Figure {n}" for n in set(map(int, re.findall(r"Figure (\d+)", prose))) if n > len(figures)]
    open_ = text.count(OPEN)
    if release and open_: wrong.append(f"{open_} numbers are still open; python docs/numbers.py says which")
    return wrong, open_

def pages(pdf, folder):
    import pymupdf
    os.makedirs(folder, exist_ok=True)
    with pymupdf.open(pdf) as d:
        for old in os.listdir(folder): os.remove(os.path.join(folder, old))
        for n, page in enumerate(d, 1): page.get_pixmap(dpi=80).save(os.path.join(folder, f"{n:02}.png"))
        return len(d)

def cut(pdf, parts):
    """The words of tables that do not stand in one piece in the PDF."""
    import pymupdf
    plain = lambda t: t.replace("\ufb01", "fi").replace("\ufb02", "fl").replace("\ufb00", "ff").replace("\ufb03", "ffi").replace("\ufb04", "ffl").strip(".,;:()")
    with pymupdf.open(pdf) as d: there = {plain(w[4]) for page in d for w in page.get_text("words")}
    wanted = {plain(w) for kind, rows in parts if kind == "table" for r in rows for c in r for p in pieces(c) if not p[3] for w in p[0].split()}
    return sorted(w for w in wanted if len(w) > 2 and not any(w in t for t in there))

def office():
    usual = ["C:/Program Files/LibreOffice/program/soffice.exe", "/Applications/LibreOffice.app/Contents/MacOS/soffice"]
    found = shutil.which("soffice") or next((p for p in usual if os.path.exists(p)), None)
    return found or sys.exit("LibreOffice is missing: https://www.libreoffice.org")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("name", nargs="*", choices=[[], *DOCUMENTS], help="only this one")
    ap.add_argument("--out", help="a folder for the Word files and the pictures of the pages")
    ap.add_argument("--no-pdf", action="store_true", help="leave docs/pdf as it is")
    ap.add_argument("--release", action="store_true")
    a = ap.parse_args()
    failed = 0
    with tempfile.TemporaryDirectory() as work:
        for name in a.name or DOCUMENTS:
            pdf, file, subject = DOCUMENTS[name]
            text = open(os.path.join(DOCS, name + ".md"), encoding="utf-8").read()
            parts = blocks(text)
            wrong, open_ = check(name, text, parts, a.release)
            for w in wrong: print(f"{name}: {w}")
            if wrong: failed = 1; continue
            made = os.path.join(work, file + ".docx")
            word(name, parts, bare(parts[0][1]), subject, made)
            how = 'pdf:writer_pdf_Export:{"UseTaggedPDF":{"type":"boolean","value":"true"},"ExportBookmarks":{"type":"boolean","value":"true"}}'
            # A profile of its own, so that a LibreOffice that is open does not matter.
            profile = "-env:UserInstallation=file:///" + os.path.join(work, "profile").replace("\\", "/").lstrip("/")
            subprocess.run([office(), profile, "--headless", "--convert-to", how, "--outdir", work, made], check=True, capture_output=True)
            result = os.path.join(work, file + ".pdf")
            if broken := cut(result, parts):
                print(f"{name}: a table breaks these words, so correct widths() in print.py: {', '.join(broken)}"); failed = 1
            count = ""
            if a.out:
                os.makedirs(a.out, exist_ok=True)
                for f in (made, result): shutil.copy(f, a.out)
                count = f", {pages(result, os.path.join(a.out, name))} pages"
            if not a.no_pdf: shutil.copy(result, os.path.join(DOCS, "pdf", pdf))
            print(f"{name}: made{count}" + (f", {open_} numbers are open" if open_ else ""))
    return failed

if __name__ == "__main__":
    sys.exit(main())
