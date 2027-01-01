#!/usr/bin/env python3
"""Builds everything that the web site needs, and with --push gives it to the host.

    pip install markdown
    python3 site/publish.py            # builds site/out and changes nothing else. site/serve.py shows it
    python3 site/publish.py --push     # and puts it on the branch `site`

The compiler for the browser is built in a container, so it needs Docker and nothing else. The host serves the folder public/ of
the branch `site`. That branch has one commit without history, which every push replaces: all of it can be made again from main.
"""
import argparse, os, shutil, subprocess, sys, tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import HERE, OUT, REPO, ROOT

BRANCH = "refs/heads/site"
# One version and one digest, so that nobody else decides what builds the compiler that visitors run.
IMAGE = "rust:1.94.1-bookworm@sha256:6ae102bdbf528294bc79ad6e1fae682f6f7c2a6e6621506ba959f9685b308a55"
README = f"""# The web site, built

The files of https://doom.anahatmudgal.com, made by `site/publish.py` on the branch `main` of {REPO}. Change them there. This
branch has no history and is replaced as a whole.
"""
# The source is read only, and the container leaves nothing behind but the finished file.
COMPILER = """set -e
rustup target add wasm32-unknown-unknown
mkdir -p /work/site
cp -r /source/Cargo.toml /source/Cargo.lock /source/crates /source/docs /source/SPEC.md /source/CONTRIBUTING.md /work/
cp -r /source/site/compiler /work/site/
cd /work/site/compiler
cargo build --release --locked --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/doom_in_the_browser.wasm /made/doom.wasm
"""

def run(*words, **more):
    if not shutil.which(words[0]): sys.exit(f"{words[0]} is not installed, or not on the PATH")
    if subprocess.run(words, cwd=ROOT, **more).returncode: sys.exit(f"`{' '.join(words[:3])} ...` failed")

def git(*words, **more):
    done = subprocess.run(["git", "-c", "core.autocrlf=false", *words], cwd=ROOT, capture_output=True, encoding="utf-8", **more)
    if done.returncode: sys.exit(f"git {words[0]}: {done.stderr.strip()}")
    return done.stdout.strip()

def build(folder):
    """The compiler for this computer, the one for the browser, and the pages."""
    run("cargo", "build", "--release")
    run("docker", "run", "--rm", "-v", f"{ROOT}:/source:ro", "-v", f"{folder}:/made", IMAGE, "sh", "-c", COMPILER)
    run(sys.executable, os.path.join(HERE, "build.py"), "--wasm", os.path.join(folder, "doom.wasm"))

def published(remote):
    """Stops unless what is built here is in the public history of main. Nobody could make the site again otherwise."""
    if git("status", "--porcelain"): sys.exit("There are changes that are not committed. Commit them first, or build without --push")
    git("fetch", "--quiet", remote, "refs/heads/main")
    known = subprocess.run(["git", "merge-base", "--is-ancestor", "HEAD", "FETCH_HEAD"], cwd=ROOT).returncode
    if known: sys.exit(f"HEAD is not in main of {remote}. Push it there first, or build without --push")

def push(folder, remote):
    """One commit with site/out as public/, made beside the working tree, which stays as it is."""
    tree = os.path.join(folder, "branch")
    shutil.copytree(OUT, os.path.join(tree, "public"))
    with open(os.path.join(tree, "README.md"), "w", encoding="utf-8", newline="\n") as fh: fh.write(README)
    apart = {"env": os.environ | {"GIT_INDEX_FILE": os.path.join(folder, "index")}}
    git(f"--work-tree={tree}", "add", "--all", "--force", tree, **apart)
    commit = git("commit-tree", git("write-tree", **apart), "-m", f"The web site, from {git('rev-parse', '--short', 'HEAD')}")
    old = git("ls-remote", remote, BRANCH).partition("\t")[0]
    # Only what was there a moment ago is replaced, so two people cannot undo each other without noticing.
    git("push", f"--force-with-lease={BRANCH}:{old}", remote, f"{commit}:{BRANCH}")
    print(f"{commit[:12]} is on {BRANCH} of {remote}")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--push", action="store_true", help="put the site on the branch that the host serves")
    ap.add_argument("--remote", default="origin", help="where to push to")
    a = ap.parse_args()
    if a.push: published(a.remote)
    with tempfile.TemporaryDirectory() as folder:
        build(folder)
        if a.push: push(folder, a.remote)

if __name__ == "__main__":
    main()
