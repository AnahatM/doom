"""The page about doom-audit: sixteen checks for apps in any language. What they say comes from the files of that repository, so that
nobody writes the same thing twice.

    python3 site/checks.py FOLDER/doom-audit      # reads checks/*.md there and writes site/checks.json. Run it when they have changed
"""
import json, os, re, sys, tomllib
from common import HERE

PLACE = os.path.join(HERE, "checks.json")
# The stone of each check, and its name in the list. Its title says what goes wrong.
NAMES = {"access": ("people", "Access"), "login": ("lock", "Signing in"), "sql": ("stack", "SQL"), "commands": ("terminal", "Commands"), "pages": ("web", "Scripts in pages"), "files": ("page", "Files"),
         "requests": ("link", "Addresses"), "forged": ("flag", "Forged requests"), "secrets": ("key", "Keys"), "crypto": ("cube", "Cryptography"), "input": ("down", "Data from outside"), "supply": ("server", "Libraries"),
         "settings": ("pen", "Settings"), "limits": ("scales", "Rules of the business"), "errors": ("x", "Errors"), "agents": ("agent", "Models and agents")}

def taken(folder):
    """The sixteen checks, in their order, with the parts that the page shows."""
    found = []
    for n in sorted(os.listdir(os.path.join(folder, "checks"))):
        if not n.endswith(".md") or n == "FORMAT.md": continue
        with open(os.path.join(folder, "checks", n), encoding="utf-8") as fh: _, head, text = fh.read().split("---\n", 2)
        head = tomllib.loads(head)
        part = lambda name: re.search(rf"^## {name}\n(.*?)(?=^## |\Z)", text, re.S | re.M)[1].strip()
        examples = re.findall(r"^```(\w+) (bad|good)\n(.*?)\n```", text, re.S | re.M)
        # The shortest pair shows the flaw best.
        pairs = [(a[0], a[2], b[2]) for a, b in zip(examples, examples[1:]) if (a[1], b[1]) == ("bad", "good") and a[0] == b[0]]
        language, wrong, right = min(pairs, key=lambda p: len(p[1]) + len(p[2]))
        found.append({"id": head["id"], "order": head["order"], "title": head["title"], "summary": head["summary"], "cwe": head["cwe"][:3], "free": head["free"],
                      "what": part("What it is"), "refute": [p.strip() for p in re.findall(r"^- (.+?)(?=^- |\n\n|\Z)", part("How to refute") + "\n\n", re.S | re.M)][:3],
                      "doom": [p.strip() for p in re.findall(r"^- (.+?)(?=^- |\n\n|\Z)", part("In Doom") + "\n\n", re.S | re.M)], "language": language, "wrong": wrong, "right": right})
    return sorted(found, key=lambda c: c["order"])

def known():
    with open(PLACE, encoding="utf-8") as fh: return json.load(fh)

if __name__ == "__main__":
    if len(sys.argv) != 2: sys.exit(__doc__.strip())
    with open(PLACE, "w", encoding="utf-8", newline="\n") as fh: json.dump(taken(sys.argv[1]), fh, ensure_ascii=False, indent=1)
    print(f"{len(known())} checks in {PLACE}")
