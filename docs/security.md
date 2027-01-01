# Security model

This page says what holds for every program that Doom accepts, who makes sure of it, and where it ends. Doom does not trust the author, whether a
person or an agent. Security has to follow from the toolchain having accepted the program, and from nothing else.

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

- **Repair**, where there is one right way: values in SQL are bound, values in HTML escaped, secrets redacted, line breaks from outside kept
  on their line of the output.
- **Refuse**, where only the author can know what was meant: a secret sent somewhere, a query on a signed-in page that takes
  something from the request and not who is signed in, a password in the source. These are errors like a missing bracket, with a fix in the message.
- **Stop**, where it shows only at run time: a path that leaves its folder, a number that overflows, an endless loop. The
  program is *doomed*: nothing more is executed, and a web server goes on with the next request.

## What is trusted

The judge (`doom-judge`), the runtime (`doom-vm`), the libraries they use, the signing key and the computer. Not the compiler:
the runtime makes its own checks. Rust code of the project is `#![forbid(unsafe_code)]`; SQLite is written in C.

## How it is tested

- 4,151 conformance cases, most of them attacks, and the 49 tests of the reference implementation.
- Artifacts written and changed by hand, sealed again with a correct seal.
- `conformance/live_review/run.mjs`: live pages in Chrome, Firefox and WebKit, while lists change under somebody who types, chooses or presses a button
- `conformance/fuzz.py`: random artifacts, sources and web requests, comparison with the reference, and double runs of one program
  with different secrets, which have to look the same from outside.
- `conformance/weaken.py`: takes away one check after the other in a copy, and says which of them no test missed
- `examples/attack.py`: 24 attacks on the examples.

**Doom has not been audited. It is a research prototype and not for production.**

## Known limits

Doom refuses the known flaws that a compiler can recognise. It cannot prove that a program does what you meant.

- **Business rules** are the application's job, and so is what a person may do beyond their own records. For a query or a file name on a page behind a
  log-in, Doom checks that it uses who is signed in, not that it does so in the right place. A text with a name and something else in it counts only
  if there is one way to read the name out of it: `"{user}{x}"` is refused, and so is `"{user}-{id}"` for a person called `ann-b`. That is about one
  form of text. Two forms in one column, such as `"{user}:{x}"` and `"{x}:{user}"`, can still be the same for two people. So give a query each value
  by itself, and give each person a folder. Keep names in columns of type TEXT: a column of numbers finds the row of `7` for `07` too. A query that takes
  nothing from the request, such as `SELECT title FROM books`, compiles, and shows the rows of everybody. What a query
  returns counts as the program's own, also if it only repeats a value of the request. Do not take from there whose data it is.
- **Names of files** for a person have to be spelled as on the disk. On Windows and macOS, where `ANN` and `ann` are one folder, two
  people whose names differ only in this cannot both have one. `hash(user)` gives each a name of its own.
- **Secrets in the source** are found by their form or by the name they are stored under. One under a harmless name or in
  disguise gets through. In the other direction, `let token = "word"` in a program about words is refused; use another name.
- **Lines of the output.** In `print("user: {x}")` nobody can begin a second line. A value that stands alone on its line, as in `print(x)`, keeps its
  line breaks and can say anything, also something that looks like your program. So can a text that you joined and then stored in a database, a file or JSON: what comes back is
  from outside as a whole. `fs.write` and `fs.append` store what they get, so a line of a file needs `text.line(x)`. `log` has none of these limits.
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
- **AI models and agents.** A model can be talked into a wrong answer by a text that it reads. Doom keeps the answer from becoming code and from
  getting a permission or a secret, and cannot tell whether it is true ([more](ai.md#what-a-model-can-be-talked-into)). B045 finds a text about a
  person on its way to a model only where the text goes through `personal.refuse`, as in the libraries `ai` and `chat`. A tool does what its function
  does, whatever the agent was told.
- **Log-in.** A second factor and links for a lost password are there with [`accounts`](accounts.md) and not for programs with a table of their own.
  There are no passkeys. Whoever reads the database finds the secrets of the second factor, though no password and no link, and whoever reads
  somebody's mail can choose a new password for them. Whoever watches the mail server may see that a mail goes out. The counts that keep a program from
  flooding somebody with mail begin again with each start. Nothing stops someone who
  tries one common password with many names. Programs on one host with different ports share their cookies. Without `--sessions` a
  restart signs everyone out and forgets the wrong passwords. With it,
  a clock that was set back while the server was away, by less than that time, makes sessions longer by as much.
- **The operator's address** (`--private`) has no password. Whoever reaches it sees which pages the program has and how often they are asked
  for, so leave it on this computer. It never says anything about a visitor, and stopping the server needs a key that only its user can read.
  A name that leads to the public address of the server itself is not recognized, so do not open the private port to the world.
- **Behind a proxy**, a server without `proxies` in its Deployfile believes the address of a visitor from whoever reaches it.
- **Undoing** a request or a job that fails covers the database, not files, programs it started or requests it sent.
- The web server has no HTTPS of its own. It answers pages side by side and changes one after the other, so one slow change keeps the
  others waiting. All requests share 512 MiB for values, and one that takes most of it can stop another one.
- Redaction is per value. `net.send` is simulated; `http.post` sends.
- There is no way to revoke or expire a signing key other than to stop trusting it, and an older artifact with a good
  signature still runs.
- Doom is tested on Windows and Linux. macOS was tested with an earlier version.
- The reference has further gaps, listed in section 10.1 of the specification.

Found a hole? See [SECURITY.md](../SECURITY.md).
