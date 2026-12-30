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

## The web site

`site/pages.py` lists every page of the documentation. A new guide is one more `Page` there, and the menu, the search and the map
of the site follow. A new built-in needs a line in `site/functions.json`, and a new error code a place in `SUBJECTS` of
`site/reference.py`; the build says so if one is missing.

```
pip install markdown
python3 site/build.py               # after cargo build --release. Checks every link inside the site
python3 site/serve.py               # shows it on http://localhost:9100/ with the headers of the real host
python3 site/publish.py             # the same with the compiler for the browser, which needs Docker
```

`python3 site/publish.py --push` also puts the result on the branch `site`, which the host serves.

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
