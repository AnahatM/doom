# Architecture

![From source to effects](assets/pipeline.svg)

## The crates

![Which crate uses which](assets/crates.svg)

`doom-judge` and `doom-vm` do not depend on the parser or the checker. The compiler hands `doom-code` a small resolved form, so a
bug in the parser cannot reach the trusted base. The rules for templates live once, in `doom-code`: the compiler asks them before it
accepts a program, and the runtime asks them again.

## An artifact

`*.doomed` is JSON: a body with manifest, constants, functions and the verdict, and a seal, the SHA-256 of its canonical form.
Signatures are Ed25519 over the same bytes. `doom inspect` shows one. The format is section 9 of [SPEC.md](../SPEC.md).

## The runtime

A stack machine with 25 kinds of instruction. Each instruction costs one unit of fuel. Every value is data and a label of one
byte; operations join labels, and the built-ins look at them before an effect. All calls share one stack of variables and one of
operands. A panic would be caught and reported as `DOOMED[R099]`, and the fuzzer looks for one.

## The folders

| Path | Contents |
| --- | --- |
| `crates/` | the implementation in Rust |
| `reference/` | the core language in one Python file, to compare with |
| `conformance/` | cases that are independent of the implementation, their runner, and the fuzzer |
| `examples/` | programs, and `attack.py` |
| `docs/` | these guides, the [comparison](compare/README.md), and `assets/draw.py`, which draws the pictures and holds the colours |
| `site/` | the web site: `build.py` makes it from the guides, `pages.py` lists them, and `compiler/` is the compiler for the browser |
| `editors/` | support for editors |

## Changing something

A new effect needs a capability, a label rule, a check in the runtime, an audit event and attack cases, all in one change.
[CONTRIBUTING.md](../CONTRIBUTING.md) has the commands.
