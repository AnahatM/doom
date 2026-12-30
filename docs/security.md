# Security model

Doom does not trust the author, whether a person or an agent. Security has to follow from the toolchain having accepted the
program, and from nothing else.

![The labels of values](assets/labels.svg)

## Guarantees

They hold for every artifact that the judge accepts, also for bytecode that no compiler made.

| | Guarantee | Enforced by |
| --- | --- | --- |
| G1 | No memory corruption, no wrapping arithmetic, no access out of bounds | grammar, runtime |
| G2 | Data never becomes code: SQL, HTML structure, program names and patterns come from literals only | compiler, runtime |
| G3 | Untrusted text reaches a page only escaped for its place, and a database only as a bound value | compiler, runtime |
| G4 | A secret reaches no output except as `[REDACTED]` or a hash, and decides nothing | compiler, runtime |
| G5 | No effect outside the declared capabilities | compiler, judge, runtime |
| G6 | Untrusted text never chooses a server or a program | compiler, runtime |
| G7 | Only a judged artifact runs, and a changed one is noticed | judge |
| G8 | Steps, depth and memory are bounded, and running out stops the program | runtime |

The exact wording is in [SPEC.md](../SPEC.md), section 1.1.

## Three answers to a flaw

- **Repair**, where there is one right way: values in SQL are bound, values in HTML escaped, secrets redacted.
- **Refuse**, where only the author can know what was meant: a secret sent somewhere, a query on a signed-in page that does not
  say whose data it wants, a password in the source. These are errors like a missing bracket, with a fix in the message.
- **Stop**, where it shows only at run time: a path that leaves its folder, a number that overflows, an endless loop. The
  program is *doomed*: nothing more is executed, and a web server goes on with the next request.

## What is trusted

The judge (`doom-judge`), the runtime (`doom-vm`), the libraries they use, the signing key and the computer. Not the compiler:
the runtime makes its own checks. Rust code of the project is `#![forbid(unsafe_code)]`; SQLite is written in C.

## How it is tested

- 1,655 conformance cases, most of them attacks, and the 49 tests of the reference implementation.
- Artifacts written and changed by hand, sealed again with a correct seal.
- `conformance/fuzz.py`: random artifacts, sources and web requests, comparison with the reference, and double runs of one program
  with different secrets, which have to look the same from outside.
- `examples/attack.py`: 24 attacks on the examples.

**Doom has not been audited by anybody outside the project. It is a research prototype and not for production.**

## Known limits

Doom refuses the known flaws that a compiler can recognise. It cannot prove that a program does what you meant.

- **Business rules** are the application's job, and so is what a person may do beyond their own records. For a query or
  a file name on a page behind a log-in, Doom checks that it uses who is signed in, not that it does so in the right place.
- **Secrets in the source** are found by their form or by the name they are stored under. One under a harmless name or in
  disguise gets through. In the other direction, `let token = "word"` in a program about words is refused; use another name.
- **A check with `expect`** is the author's word. A pattern can be right in form and wrong in meaning.
- **Numbered records** in a table that another program made are recognised by a name such as `id` or `order_id`. Under
  another name the program compiles, and the runtime stops it when the database says that the column is a key. A counting
  number that was copied into an ordinary column with an unrelated name gets past both.
- **An approval** binds an agent only if the approver is named from outside, with `--approver` or `DOOM_APPROVER`. An agent
  that can change that setting, or read the key, can approve for itself.
- **A secret** decides nothing that a program does, but whoever may ask `secret.equals` can try whole guesses, so a token has
  to be long and random. A short secret can be found from its `hash`. How long a program takes, and where it reaches a limit,
  can depend on a secret. For data that is not secret, what a condition reveals is not tracked: a program that asks for each letter of an
  input and writes the same letter from a literal has made trusted text out of it.
- **Log-in** is by name and password only: no second factor, passkeys or "forgot my password". Nothing stops someone who
  tries one common password with many names. Sessions are kept in memory, so a restart signs everyone out, and programs on
  one host with different ports share their cookies.
- **Undoing** a request that fails covers the database, not files, programs it started or requests it sent.
- The web server answers one request at a time, and has no HTTPS of its own.
- Redaction is per value. `net.send` is simulated; `http.post` sends.
- There is no way to revoke or expire a signing key other than to stop trusting it, and an older artifact with a good
  signature still runs.
- Doom is tested on Windows and Linux. macOS was tested with an earlier version.
- The reference has further gaps, listed in section 10.1 of the specification.

Found a hole? See [SECURITY.md](../SECURITY.md).
