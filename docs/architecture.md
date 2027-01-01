# Architecture

For whoever wants to read or change the code: which part does what, and which part has to be trusted.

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

A stack machine with 25 kinds of instruction. Each instruction costs one unit of fuel. Every value is data and a label of two
bytes; operations join labels, and the built-ins look at them before an effect. All calls share one stack of variables and one of
operands. A panic would be caught and reported as `DOOMED[R099]`, and the fuzzer looks for one.

## The server

![Who answers what](assets/server.svg)

Threads read requests and write answers, and hand each request in at one of three queues. What could change something goes to the machine
that ran `main`, one after the other, together with the log-ins and the jobs. What only reads goes to up to eight more machines,
also a call of a tool that says `reads`: the thread of the connection reads the message of an agent and looks the tool up in the artifact.
What runs `aside` waits in the third queue, and at most half of these machines take from it (`Lanes` in `queue.rs`). Each
machine has its own values, files and connection to the database, on a thread of its own, and the connections of the readers cannot
change anything. What they share is small and stands in one place, `shared.rs`: the log-in, the count of memory, the output. A lock
is held for the look at one of these and not while a program runs. The exceptions are there on purpose: a file while it is read or
written, and the one password that a program may check at a time.

Mail has a queue and a thread of its own (`post.rs`, `smtp.rs`), and gets there only when the request that wrote it has ended well. The accounts that
Doom keeps (`accounts.rs`, `account_pages.rs`) stand in tables of the database that begin with `_doom_`. The engine asks the runtime before it touches a table,
and `db.rs` says no to every statement of a program there.

With `--sessions`, `sessions.rs` writes the state of the log-in into a file, and then only what changes (`login_saved.rs`). A visitor waits for the disk only if their request changed
that state.

What the operator sees and does ([running a program](running.md)) goes around the program. `private.rs` answers at a second address on threads of its
own. `operations.rs` knows for each machine since when it is at work, counts what is not answered yet, and leads a stop. `numbers.rs` counts,
`records.rs` knows what a line of the log looks like, and `proxy.rs` who may say where a visitor comes from.

## The folders

| Path | Contents |
| --- | --- |
| `crates/` | the implementation in Rust |
| `reference/` | the core language in one Python file, to compare with |
| `conformance/` | cases that are independent of the implementation, their runner, and the fuzzer |
| `examples/` | programs, and `attack.py` |
| `library/` | modules in Doom that `doom add` takes from the command itself: [`ui`](ui.md) for web pages, [`ai` and `chat`](ai.md) for AI models |
| `docs/` | these guides, the [comparison](compare/README.md), and `assets/draw.py`, which draws the pictures and holds the colours |
| `site/` | the web site: `build.py` makes it from the guides, `pages.py` lists them, and `compiler/` is the compiler for the browser |
| `editors/` | support for editors |

## Changing something

A new effect needs a capability, a label rule, a check in the runtime, an audit event and attack cases, all in one change.
[CONTRIBUTING.md](../CONTRIBUTING.md) has the commands.
