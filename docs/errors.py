#!/usr/bin/env python3
"""Writes errors.md from what the compiler itself says, so that the two never differ.

    cargo build --release
    python3 docs/errors.py            # writes docs/errors.md
    python3 docs/errors.py --check    # changes nothing, and fails if the file is old
"""
import argparse, json, os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
KINDS = {
    "B": ("Build errors", "`doom build` found a flaw or a mistake, and wrote no artifact. Exit code 1."),
    "J": ("Judgment failures", "The judge refused an artifact before its first instruction. Exit code 2."),
    "R": ("Stops at run time", "The program was *doomed*: nothing more was executed. A web server stops only the one request, and goes on. Exit code 3."),
}

def program(name, text):
    # Not the usual fence: a test compiles every program between ``` in the guides, and half of these must not compile.
    return f"{name}:\n\n~~~rust\n{text.rstrip()}\n~~~\n"

def entry(rule):
    cwe = ", ".join(f"[{c}](https://cwe.mitre.org/data/definitions/{c[4:]}.html)" for c in rule.get("cwe", []))
    title = rule["title"][0].upper() + rule["title"][1:]
    parts = [f"### {rule['code']}\n", f"**{plain(title)}.**{' ' + cwe if cwe else ''}\n", plain(rule["why"]) + "\n", f"**Fix:** {plain(rule['fix'])}\n"]
    if example := rule.get("example"):
        parts += [program("Wrong", example["wrong"]), program("Right", example["right"])]
    return "\n".join(parts)

def plain(text):
    """The texts are written for a terminal, so what Markdown would read as markup is escaped."""
    for c in "\\`*_{}[]<>|": text = text.replace(c, {"<": "&lt;", ">": "&gt;"}.get(c, "\\" + c))
    return text

def page(rules):
    out = ["# Error codes\n", "Each message of Doom has a code. `doom explain B030` shows the same text in the terminal, and `doom explain --json` gives all of it as data.\n",
           "<!-- Written by docs/errors.py. Change the texts in crates/doom-cli/src/explain.rs. -->\n"]
    for letter, (title, _) in KINDS.items():
        out.append(f"| {title} | |\n| --- | --- |\n" + "\n".join(f"| [{r['code']}](#{r['code'].lower()}) | {plain(r['title'])} |" for r in rules if r["code"][0] == letter) + "\n")
    for letter, (title, about) in KINDS.items():
        out += [f"## {title}\n", about + "\n", *(entry(r) for r in rules if r["code"][0] == letter)]
    return "\n".join(out)

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--doom", default=os.path.join(os.path.dirname(HERE), "target", "release", "doom" + (".exe" if os.name == "nt" else "")))
    ap.add_argument("--check", action="store_true", help="change nothing, and fail if errors.md is old")
    a = ap.parse_args()
    if not os.path.exists(a.doom): sys.exit("build Doom first: cargo build --release")
    done = subprocess.run([os.path.abspath(a.doom), "explain", "--json"], capture_output=True, encoding="utf-8")
    if done.returncode: sys.exit(done.stderr)
    rules = json.loads(done.stdout)
    if left := [r["code"] for r in rules if r["code"][0] not in KINDS]: sys.exit(f"errors.py knows no group for {', '.join(left)}")
    text, path = page(rules), os.path.join(HERE, "errors.md")
    if a.check:
        with open(path, encoding="utf-8", newline="") as fh: old = fh.read().replace("\r\n", "\n")
        if old != text: sys.exit("docs/errors.md is old: python3 docs/errors.py")
        return
    with open(path, "w", encoding="utf-8", newline="\n") as fh: fh.write(text)

if __name__ == "__main__":
    main()
