# Tools

Everything that the command `doom` does, for people at a keyboard, editors, pipelines and coding agents. What an operator needs is in
[Running a program for others](running.md).

| Command | Does |
| --- | --- |
| `doom new name` | a directory with a `Doomfile`, a program, its tests, a README and an `AGENTS.md`. `--web`, `--login`, `--api` and `--tool` begin with more |
| `doom check [app.doom]` | finds everything that is wrong, like `doom build`, and writes nothing. Also for a file with tests. `--fix` [repairs](#repairs) what has one right answer |
| `doom dev [app.doom]` | checks, tests and runs the program again [after every change](#while-you-work) |
| `doom review [old] [new]` | [what a person has to look at](#review), or what changed since another version, of a program or of a server's `Deployfile` |
| `doom build [app.doom]` | checks, repairs, and writes a sealed `app.doomed` |
| `doom run app.doomed` | judges the artifact and runs it. `--input NAME=VALUE`, `--db FILE`, `--root DIR`, `--audit`, `--fuel N`, [`--trace`](#where-it-went-wrong), and for a server `--listen ADDRESS`, `--host NAME`, `--sessions FILE`, `--workers N`, `--mail-folder DIR`, and what [an operator needs](running.md) |
| `doom status 9100`, `doom stop control` | how a running server is doing, and an orderly end for it: [running a program for others](running.md) |
| `doom judge app.doomed` | only judges it. `--trust KEY.pub`, `--policy FILE` |
| `doom inspect app.doomed` | shows manifest, repairs and bytecode |
| `doom prove [app.doom]` | which [contracts](contracts.md) and calculations cannot fail, with which values the others do, and what to write. `--fail-on-checked` is for a pipeline |
| `doom test`, `doom fmt` | see below |
| `doom db status`, `doom db backup FILE` | which [migrations](database.md#on-a-server) ran, and a copy of the database while a server uses it |
| `doom api [app.doom]` | [describes the routes](api.md#a-description-for-other-programs) as OpenAPI 3.1. `-o FILE` writes it into a file |
| `doom add folder` | copies a module that somebody else wrote into the package and [pins it](packages.md#using-a-module-that-somebody-else-wrote) |
| `doom add ui`, `doom add ai`, `doom add chat` | adds a library that comes with `doom`: [web pages](ui.md), and [questions to AI models](ai.md) |
| `doom lsp` | serves [editors](editors.md): errors while you type, repairs, names, layout |
| `doom mcp [folder]` | serves [coding agents](agents.md): the same tools without a shell |
| `doom guide [topic]` | prints these guides, also without a network. `--short` is the language on one page, `--search WORDS` looks into all |
| `doom explain [CODE]` | what a code means, why, and a wrong and a right program |
| `doom icons` | shows files of Doom with [their icons](editors.md#icons) in Explorer and in the file managers of Linux. `--remove` takes them away |
| `doom keygen`, `doom approve`, `doom pack`, `doom deploy` | [signing and deployment](packages.md) |

Exit codes: 0 success, 1 the build was refused, 2 the judge refused the artifact, 3 the program was doomed, 4 a review found something wider, or
something that a person has to look at.

## Layout and tests

`doom fmt` gives source files one layout and `doom fmt --check` only looks. `doom test` runs the functions named `test_...`
in files named `*_test.doom`; one named `r021_...` passes if Doom stops it with that code:

```
module notes_test
import notes

fn test_a_title_is_kept() -> Bool { return notes.title("a") == "a" }
fn r021_no_way_out_of_the_folder() { notes.open("../x") }
```

A test with parameters runs a hundred times with values that Doom makes: first the awkward ones, such as the largest integer or
text with quotes, then random ones. If it fails, Doom looks for the simplest values with which it still fails:

```
fn pages(rows: Int) -> Int { return rows / 25 }

fn test_all_rows_fit(rows: Int) -> Bool {
    if rows < 0 || rows > 100000 { return true }
    return pages(rows) * 25 >= rows
}
```

```
FAILED  test_all_rows_fit
a_test.doom:8: it answered false
    with rows = 1
    found in run 2; repeat it with --seed 5
```

Parameters are `Int`, `Bool`, `Str` and lists of these. `--runs 5000` tries harder. The values count as text from outside, as in
a real program. A `requires` says for which values the test is meant, instead of the first `if` above.

Functions with [contracts](contracts.md#contracts-are-tests-too) need no test for this: `doom test` tries all of them in the modules that
your tests import, and reports the ones that break a promise in the same way.

A test cannot start programs, reach other servers or change your files and databases, so you can run the tests of code that
you have not read yet. Each one has a new database, on which the migrations of the program have run, and empty folders. The `[grants]` hold in tests too, so
a test can put a file there only if the package may write into this folder, and its own module says so in `needs`. It is easier to test a function that takes
the text of the file.

What a handler answers is an `Answer`, and a test can look into it: `answer.status` is a number, and `answer.body` the page, the JSON, or where a redirect leads.

`doom check` looks at the program and not at its tests: `doom test` finds what is wrong in those, or `doom check src/main_test.doom` for one file.
`examples/notes_test.doom` tests the notes example.

## While you work

`doom dev` looks at the sources, the `Doomfile` and the modules of dependencies five times a second. After a change it checks, runs the tests, and
starts the program again. It takes the options of `doom run`:
`doom dev --db app.sqlite --sessions app.sessions` keeps the records, and whoever is signed in stays so. A program with a finding or a failing
test never starts. The last good version keeps running until there is a better one, so a server stays up while you write. Ctrl+C ends both.

If the `Doomfile` asks for a signature, `doom dev` only checks and tests, unless you give it a key with `--sign KEY.doomkey`.

## Repairs

`doom check --fix` repairs what has one right answer, checks the program again, and shows what is left. `--dry-run` only shows what it would
do. With `--json`, also without `--fix`, each finding that can be repaired has `edits`. [Editors](editors.md) offer them as quick fixes.

| Code | Repair | Only if |
| --- | --- | --- |
| B005 | removes the second import of a module | |
| B013 | removes a capability or a key that nothing uses | every call in the program was understood |
| B020 | makes one literal of a text that is joined with `+` | all parts are literal, or the values stand in a page, or each stands alone between quotes in SQL |
| B021 | joins the text of `LIKE '%{word}%'` in a line before | the statement stands on its own line, and not in `while` |
| B040 | compares the text in `required="{text}"` with `""` in a line before | the attribute is one that is there or not, and the statement stands on its own line |
| B042 | makes a key `TEXT` instead of `INTEGER` | the program fills and compares it with an `Id` everywhere |

A repair is made only if the changed program was checked, no longer has the finding, and has no more findings than before. None adds a capability,
`public`, `shared`, `expect` or a grant, and none touches a module of a dependency.

All other codes need a decision, so nothing is guessed: which column holds the owner (B035), who may open a page (B001), whether a program should have a
permission (B010, B011) or do without a secret (B030), whether a secret is a password or a token (B036), and what any other type error was meant to say
(B040).

## Review

`doom review` shows what a program may do, for a person who has not read it: pages and who may open them, what each module may do and in which lines,
servers, secrets, the patterns of `expect`, contracts that are not proved, modules that somebody else wrote, and the rules of the `Doomfile`. It takes
a folder with a package, a source file, an artifact or a `.doompack`.

It also lists the [migrations](database.md) and the tables that they make.

`doom review OLD NEW` shows only what changed. What became wider comes first: a new permission, server or secret, a page that is open to everyone,
`shared`, another function that decides who may come in, a pattern that takes more or vouches for another text, a contract that is gone or says
less, a new `requires`, a migration that deletes or rewrites something, a dependency with another text, or looser rules in the `Doomfile`.
Then comes what a person has to look at, because no rule says whether it is right: SQL and started programs that are new or get other values, and
pages that another function answers. If there is any of both, the exit code is 4. After that it names every other function whose code changed. What
cannot be compared counts as wider. `--markdown` writes it for a pull request. Two folders with a `Deployfile` are compared in the same way.

An artifact holds no lines and says less than its source. Which dependencies it has and which contracts are proved is the word of whoever built it;
its permissions, pages, patterns, contracts and SQL are what the machine runs.

## Guides without a network

`doom guide` lists the guides that belong to this version of the command, and `doom guide language` prints one. The beginning of a
name is enough. A coding agent finds the whole language there, up to the specification.

## Errors as data

`doom check --json` and `doom build --json` report everything that is wrong at once: file, line, code, message and CWE number, `edits` if there is a
repair, and for each broken rule the reason, the fix, and a wrong and a right program. `notes` has what could go wrong with the
[database](database.md). A coding agent can correct its program from that alone. `doom test`, `doom fmt`, `doom prove` and `doom review` have `--json`
too. Each document has `ok`, which is true if the exit code is 0, and `findings`. `doom explain B042` shows the same for one rule. No comment, option
or setting switches a rule off.

## Where it went wrong

A program that is stopped says where, and which calls led there. A server writes the same into its log, and its visitor sees nothing of it:

```
DOOMED[R042]: a function was called in a way that its contract forbids (execution stopped, fail-closed)
    at src/main.doom:210 in add_line
    called at src/main.doom:55 in main
```

If that is not enough, `doom run app.doomed --trace` shows each step with its line: calls with their values, results, effects, and which way each condition went.
`doom test --trace test_name` does it for one test.

```
trace  src/main.doom:55     add_line("tea", 0)
trace  src/main.doom:210      condition is false
trace  src/main.doom:210      DOOMED[R042]: a function was called in a way that its contract forbids
```

Secrets are `[REDACTED]`, wherever they are, and text from outside stays on its line. So are the passwords and tokens that go through `password.hash`,
`password.verify`, `secret.equals`, `hmac`, `random.bytes` and `account.create`, from the call on and in the 100 steps before it. **Doom cannot know
about others**: a token that your program only stores or sends is shown like any text. Read a trace before you give it to somebody. An input, form
field or header with a name such as `password`, `token` or `Cookie` is always hidden. `--trace-json` writes one JSON object in each line, and
`--trace-file FILE` writes into a new file. A deployed program has no trace.

## The record of effects

`doom run --audit` writes one JSON line for each effect: statements, files, requests, log-ins, redactions. Secrets are never
in it. With `--log-format json` every line of a program is JSON, also what it writes with `log`, and names its request.

## Files

| Item | Name |
| --- | --- |
| Source | `*.doom` |
| Sealed artifact | `*.doomed` |
| Project file | `Doomfile` |
| Build attestation | the verdict, `*.verdict.json` |
| Signing keys | `*.doomkey` (private), `*.doomkey.pub` (public) |
| Tests | `*_test.doom` |
| Approval of the project file | `Doomfile.approval` |
| Package for a server, rules of a server, deployed program | `*.doompack`, `Deployfile`, `*.deployed` |
| Commands | `doom new`, `doom add`, `doom dev`, `doom check`, `doom build`, `doom judge`, `doom run`, `doom inspect`, `doom test`, `doom fmt`, `doom prove`, `doom review`, `doom explain`, `doom guide`, `doom lsp`, `doom mcp`, `doom icons`, `doom approve`, `doom keygen`, `doom pack`, `doom deploy`, `doom status`, `doom stop`, `doom db` |
| Runtime stop | `DOOMED` |
| Environment | `DOOM_BUILD_KEY`, `DOOM_SECRET_<NAME>`, `DOOM_APPROVER` |
