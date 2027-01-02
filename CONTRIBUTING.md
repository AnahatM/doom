# Contributing

Thank you for helping. The most useful things are attacks that work, programs that Doom refuses although they are harmless, and
messages that did not tell you what to do.

**Found a way around a guarantee?** Do not open an issue. [SECURITY.md](SECURITY.md) says how to report it in private.

## Check your change

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

cargo build --release
python3 conformance/all.py          # every suite, side by side, in less than a minute
python3 examples/attack.py
```

On Windows, one case needs the right to make symbolic links: use an administrator terminal or switch on Developer Mode.
Without it `symlink-escape` fails.

For a change in the judge or the runtime, attack it as well. This takes one hour of processor time, spread over the cores:

```
python3 conformance/fuzz.py --hours 1
```

A new check needs a test that fails without it. This takes away each check of the judge, the runtime and the rules about labels in a copy, one by one,
and lists those that no test missed. It runs in a container without a network, because a program without a check does what it should forbid. For all of
them it needs hours, and goes on where it was stopped. `--checks 7,8` takes some of the list that `--show` prints, and its first lines say how to start it:

```
python3 conformance/weaken.py --show
python3 conformance/weaken.py --work /work --alone      # in the container
```

For a change in the prover (`crates/doom-check/src/prove*.rs`, `linear.rs`), run more of the random programs that look for something that
is called proved and goes wrong. `cargo test` does 600 of them:

```
DOOM_PROVE_ROUNDS=200000 DOOM_PROVE_SEED=1000000 cargo test --release -p doom-check nothing_that_is_proved
```

New cases change numbers in the README and the guides. `python3 docs/numbers.py` counts them and writes them where they stand, and `--list` shows every place.

The paper and the beginner's guide are also PDFs, which `python docs/print/print.py` makes from their Markdown with LibreOffice. `--out FOLDER` adds the
Word files and a picture of each page: look at them. For a release, once the version stands in `Cargo.toml`:

```
cargo build --release
python conformance/fuzz.py --hours 24 > fuzz.log
DOOM_PROVE_ROUNDS=1000000 cargo test --release -p doom-check nothing_that_is_proved
python docs/compare/measure.py                                      # about an hour. The less others run, the better
python docs/numbers.py --fuzz fuzz.log --proved 1000000             # writes all numbers, and names those that are missing
python docs/compare/flaws.py > docs/compare/results-flaws.txt         # the 20 flaws, on Windows
python docs/assets/draw.py && python docs/print/figure.py            # the pictures of both
python docs/print/print.py --release --out FOLDER                   # refuses a paper with an open number
```

## The web site

`site/pages.py` lists every page of the site. A new guide is one more `Page` there, and the menu, the search and the maps
of the site follow. [site/README.md](site/README.md) has the parts of the look and how to add another page. A new built-in needs a line in `site/functions.json`, and a new error code a place in `SUBJECTS` of
`site/reference.py`; the build says so if one is missing.

```
pip install markdown
python3 site/build.py               # after cargo build --release. Checks every link inside the site
python3 site/serve.py               # shows it on http://localhost:9100/ with the headers of the real host
python3 site/publish.py             # the same with the compiler for the browser, which needs Docker
```

`python3 site/publish.py --push` also puts the result on the branch `site`, which the host serves.

The site is at https://doom-lang.com. `site/moved.js` takes a visitor of an earlier address to the same page there, once that address
answers. It asks for the logo first, which is why `site/_headers` lets pictures come from the site's own address.

## Rules

1. The checks are the product. Do not weaken one, widen a limit, or change or delete a conformance case to get a green run. If
   a case seems wrong, open an issue.
2. A new effect needs a capability, a label rule, a check in the runtime, an audit event and attack cases, in one change.
3. No `unsafe`. A new dependency needs a reason in the pull request.
4. `doom-judge` and `doom-vm` are the trusted base. Keep them small, and independent of the parser and the checker.
5. No panic reaches the user. Messages of the runtime are fixed text and never contain a value of the program.
6. Where [SPEC.md](SPEC.md) leaves something open, choose the stricter behaviour and add a case.
7. Code, specification and guides change together.
8. Do not use names, art or terms from the video game of the same name.

`reference/doom.py` changes only for a bug that the conformance cases show.

Contributions are under the [Apache License 2.0](LICENSE), like the project.
