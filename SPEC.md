# Doom language specification

Version 0.2 (draft). Status: normative for implementers. Licence: Apache-2.0.

Doom is a programming language in which security is enforced by the toolchain and not by the
author. *Doom* is used in its old sense of a judgment: the compiler judges source, the judge
verifies artifacts, and a program that violates the contract at run time is doomed (stopped).

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## 0. How to use this document

- `reference/doom.py` is an executable reference for Part A. Where this document and the
  reference disagree on Part A behaviour, the conformance suite decides; if the suite is silent,
  this document wins, and section 10.1 lists the difference.
- `conformance/cases.json` with `conformance/run.py` is the acceptance test for Part A.
- Part A (sections 2 to 10) is fully specified and already validated by the reference.
- Part B (sections 11 to 15) extends the language. It is specified at the level of rules and
  acceptance criteria. Where Part B leaves a choice open, choose the stricter behaviour and
  add a conformance case for it.
- Section 16 describes this implementation and the gate that each part has to pass.

## 1. Goals, guarantees and non-goals

### 1.0 Design goals

1. **Security comes from the language alone.** A program is secure because the toolchain accepted
   it, not because its author, a framework, a linter, a prompt, an agent skill or an agent
   framework did something right. No guarantee in 1.1 may depend on any of these.
2. **The author needs no security knowledge.** There are no security annotations to write, no
   safe-versus-unsafe API to choose between, and no flag that turns enforcement off.
3. **Rust-based.** The toolchain is written in Rust. The surface syntax follows Rust wherever
   both languages have the construct (`fn`, `let`, `struct`, `match`, `Option`, `->`, `//`), so
   that people and coding agents who know Rust can write Doom with little new learning. Doom is
   its own language: it does not compile Rust code and has no `unsafe`, pointers, lifetimes,
   macros or foreign-function interface.
4. **Agent-friendly feedback.** Every refusal names the line, a stable code and the rule broken, so an agent can correct its
   own code from the compiler output without outside guidance. The same as data, with the reason, the fix and an example,
   comes from `--json` (2.3).
5. **A known security flaw is a build error.** What the compiler can recognise as a known flaw is refused like a syntax
   error: there is no artifact until it is fixed (6.5). The judge and the runtime check again, for artifacts that another
   compiler made.

### 1.1 Guarantees

For every program the toolchain accepts, regardless of who or what wrote it:

| Id | Guarantee | Enforced by |
| --- | --- | --- |
| G1 | No memory corruption, no wrapping arithmetic, no out-of-bounds access, no read of an unset variable | grammar, runtime |
| G2 | Data never becomes code: SQL text, HTML structure, program names and patterns come only from literals | compiler, runtime labels |
| G3 | Untrusted data reaches an HTML sink only escaped for the place it stands in (6.4), and a SQL engine only as a bound parameter | compiler rewrite, runtime |
| G4 | A secret reaches no sink except redacted output and the results of `hash`, `hmac` and `password.hash`, and decides nothing that the program does except through `password.verify` and `secret.equals` (6.7 has the exact claim). The runtime, not the program, puts a key that `net.key` names into requests to the one origin named with it (14.4) | compiler, runtime labels |
| G5 | The program performs no effect outside its declared capability manifest | compiler, judge, runtime |
| G6 | Untrusted data never chooses a network destination or program, nor who gets a mail of the program, except for the person who is signed in (14.13). To an address that a visitor gives the runtime sends only its own links, which are limited (14.14) | compiler, runtime labels |
| G7 | Only an artifact that passes the judge executes; a modified artifact is detected | judge |
| G8 | Execution is bounded in instructions, call depth and value size, and fails closed | runtime |

G2 to G6 MUST hold for any artifact the judge accepts, including bytecode not produced by the
compiler. The compiler is outside the trusted computing base for these guarantees.

### 1.2 Non-goals

Authorization and business logic, beyond the rule for records in 6.5; what a condition reveals about data that is not
secret; timing and other side channels; and availability beyond the budgets in G8 and the limits in 14.3.

### 1.3 Trusted computing base

The judge, the runtime, the signing key and the host platform. Keep the judge and runtime small.

## 2. Names, files and commands

| Item | Name |
| --- | --- |
| Language, command | Doom, `doom` |
| Source file | `*.doom`, UTF-8 |
| Sealed artifact | `*.doomed` |
| Project file | `Doomfile` (TOML, Part B) |
| Approval of its rules | `Doomfile.approval` (12.4) |
| Package for a server | `*.doompack` (13.5) |
| Rules of a server, their approval | `Deployfile` (TOML), `Deployfile.approval` (13.5) |
| Program deployed on a server | `*.deployed` (13.5) |
| Tests | `*_test.doom` (2.5) |
| Build attestation | the *verdict*; standalone copy `*.verdict.json` |
| Signing keys | `*.doomkey` (private), `*.doomkey.pub` (public) (Part B) |
| Runtime stop | `DOOMED` |
| Environment | `DOOM_BUILD_KEY`, `DOOM_SECRET_<NAME>`, `DOOM_APPROVER` (12.4) |

Do not use the file extension `.wad`, or names, art or terms from the video game of the same name.

### 2.1 Commands

```
doom new     <name> [--web | --login | --api | --tool]
doom dev     [<source.doom>] [--sign KEY.doomkey]... [<option of run>]...
doom add     <folder> | ui | ai | chat [--as NAME] [--grant] [--replace]
doom check   [<source.doom>] [--fix [--dry-run]] [--db FILE] [--json] [--approver KEY.doomkey.pub]
doom review  [[<old>] <new>] [--json | --markdown]
doom keygen  <name>
doom approve --key KEY.doomkey
doom fmt     [<source.doom>]... [--check] [--json]
doom test    [<file_test.doom>]... [--runs N] [--seed N] [--trace NAME] [--json] [--approver KEY.doomkey.pub]
doom explain [<code>] [--json]
doom guide   [<topic> | --short | --search WORDS]
doom lsp     [--stdio]
doom mcp     [<folder>]
doom icons   [--remove]
doom prove   [<source.doom>] [--json] [--fail-on-checked]
doom api     [<source.doom>] [-o <file>]
doom build   [<source.doom>] [-o <out.doomed>] [--sign KEY.doomkey]... [--verdict FILE.verdict.json]
                        [--db FILE] [--json] [--approver KEY.doomkey.pub]
doom pack    --sign KEY.doomkey [-o <out.doompack>] [--approver KEY.doomkey.pub]
doom deploy  <package.doompack>... --key KEY.doomkey [-o <out.deployed>] [--check] [--json]
                        [--approver KEY.doomkey.pub]
doom judge   <artifact> [--require-signature] [--trust KEY.doomkey.pub]... [--policy FILE]
                        [--approver KEY.doomkey.pub]
doom inspect <artifact>
doom db      status [--db FILE] [--json]
doom db      backup <new file> [--db FILE]
doom run     <artifact> [--input NAME=VALUE]... [--root DIR] [--db PATH]
                        [--fuel N] [--audit] [--require-signature] [--trust KEY.doomkey.pub]...
                        [--listen ADDRESS] [--host NAME[:PORT]]...
                        [--session-idle SECONDS] [--session-total SECONDS]
                        [--workers N] [--sessions FILE]
                        [--trace] [--trace-json] [--trace-file FILE]
                        [--mail-folder DIR | --mail-roots FILE]
                        [--private [ADDRESS:]PORT] [--control FILE] [--stop-within SECONDS]
                        [--slow MILLISECONDS] [--log-format text|json]
                        [--approver KEY.doomkey.pub]
doom status  [ADDRESS:]PORT | <control file> [--ready]
doom stop    <control file>
```

- `keygen`, `--sign`, `--trust`, `--verdict` and `--policy` belong to Part B (section 13), `approve` and `--approver` to
  12.4, `fmt` to 2.4, `test` to 2.5, `new` to 2.6, `lsp` to 2.7, `prove` to 2.8, `--fix` to 2.9, `review` to 2.10, `mcp` to 2.11, `dev` to 2.12, `icons` to 2.13, `--trace` to 2.14, `db` to 2.15, `api` to 2.16, `check --db` and `build --db` to 6.10, `add` to 12.5, `pack`, `deploy` and files ending in `.deployed` to 13.5, and `status`, `stop`, `--private`, `--control`, `--stop-within`, `--slow` and `--log-format` to 13.6.
- `explain` says what a code of 2.3 means, why it is a problem and how to solve it, with a wrong and a right example for
  every build error. Without a code it lists all codes.
- `guide` prints one of the guides that belong to this version, or lists them. `--short` is the language on one page, with fewer than
  3,000 words. `--search` prints the five sections of all guides that have the most of the words.
- `check` does all that `build` does before it writes, and writes nothing. It also takes a file with tests (2.5), and then runs
  none of them. The exit codes are those of `build`.
- `build` writes the artifact only if there are no errors. The default output path replaces the source extension with
  `.doomed`. Each automatic hardening is printed to stdout as `<file>:<line>: hardened: <note>`. If `DOOM_BUILD_KEY` is set
  the artifact is signed (9.3). The output path MUST NOT end in `.doom`, `.doomkey`, `.doomkey.pub` or `.verdict.json`, be
  the source file or be named `Doomfile` or `Deployfile`; nor may it be one of the other files of 13.5. Without a source, `build` builds the package of the Doomfile in the current
  directory as `<package name>.doomed`.
- `judge` runs section 9.4 and prints one line on success.
- `inspect` prints the module name, manifest, verdict and a bytecode listing. Its format is not normative.
- `run` judges the artifact, then executes `main`. `--root` (default `.`) is the base for file
  capabilities. `--db` (default in-memory) is the SQLite database. `--fuel` defaults to 2,000,000 and cannot raise the limit
  of a Doomfile. Section 12 says which Doomfile applies to `build`, `judge` and `run`.
  `--audit` prints one `audit <json>` line per audit event to stderr after execution, and for a server after each request, but always before
  something that nothing can undo (section 8).
  `--listen`, `--host`, `--session-idle`, `--session-total`, `--workers` and `--sessions` are for programs with routes (14.3).
- `judge`, `inspect` and `run` MUST refuse a path ending in `.doom` with exit code 2. Source is never executed directly.
- Secrets come only from environment variables named `DOOM_SECRET_<NAME>`.

### 2.2 Exit codes

| Code | Meaning |
| --- | --- |
| 0 | success |
| 1 | build refused, no artifact written; no key pair created; `pack` or `deploy` found something to correct in the program |
| 2 | judgment failed, or usage error for `judge`/`inspect`/`run`; `deploy` refused the package |
| 3 | doomed at run time |
| 4 | `review` found that the new version may do something that the old one could not, or something that a person has to look at (2.10) |
| 5 | `run`: a server was stopped, and something that ran did not end in time (13.6) |

`status` and `stop` give 1 if the server does not answer, is not ready, or cut something off.

### 2.3 Diagnostics

Messages go to stderr. A conforming implementation other than the reference MUST include the code:

```
<file>:<line>: error[B030]: secret value flows into net.send()
build refused: no artifact was produced
judgment failed[J002]: seal mismatch
DOOMED[R021]: path escapes the roots granted to fs.read
```

**Where a program stopped.** After the line of a doom come lines that name the file, line and function of the instruction, and then
the calls that led there, at most six in all and then how many are left:

```
DOOMED[R042]: a function was called in a way that its contract forbids (execution stopped, fail-closed)
    at src/main.doom:210 in add_line
    called at src/main.doom:55 in main
```

They stand in the log of a server as well, and never in an answer to a visitor. `doom test` shows them with a failure, and in `--json` as
`calls`, a list with `file`, `line` and `function`. They come from the table of lines (9.1). An artifact without one has no such lines. What a
migration (14.12) was stopped by is told in the same way, `at migration "002 emails", statement 1`.

Text of a program, such as a name, a line or a file name, can be made to mislead whoever reads it. So in all messages and in the texts of all documents, a character that nobody
sees or that controls a terminal is written as `\u{...}`: control characters except the end of a line and tab, those that turn the direction of text around, and all that Unicode calls
default ignorable, such as U+200B and the tags from U+E0000 on. The log of a program (14.5) escapes the same ones. A finding has no `edits` if they would hold one. Only the output of a program itself,
and a text that `format` of 2.11 gives back, are left as they are.

With `--json`, `doom build` and `doom check` write one JSON object to stdout instead of these messages and notes, whether it succeeds or
not:

```
{ "ok": false,
  "findings": [ { "file": "...", "line": n, "code": "B030", "title": "...", "message": "...", "fix": "..." } ],
  "rules": { "B030": { "code": "B030", "title": "...", "why": "...", "fix": "...", "cwe": ["CWE-200", ...],
                       "example": { "wrong": "<program>", "right": "<program>" } } } }

{ "ok": true, "findings": [], "artifact": "app.doomed", "signed": "no", "capabilities": "db",
  "hardened": [ { "file": "...", "line": n, "message": "..." } ],
  "hardened_in_dependencies": { "ui": n },          // only how many, if there are any
  "contracts": { "proved": n, "checked": n } }      // only if a function has a contract (6.9)
```

A finding that can be repaired (2.9) also has `edits`: `[ { "file", "start": { "line", "column" }, "end": { "line", "column" }, "old", "new" } ]`.
Lines and columns begin at 1 and count characters, and `end` is the first one that stays. `old` is the text that stands there.

`doom test`, `doom fmt`, `doom prove` and `doom review` take `--json` too, and print one object with `ok`, which is true exactly if the exit code is 0, and
`findings` in the form above, which is empty if the files could be used. The exit codes are the same as without. A field is never
renamed or given another meaning; new ones may come. The example of B001 is there only if a finding is about a route.

`doom check` with a module of the package here that has no `main` checks the whole package, because a module alone says neither what it may do nor who calls it.
With `--json` it leaves out `artifact` and `signed`. `findings` has everything that was found, not only the first, and `rules` has each broken rule once. Neither repeats a
secret that was found. The examples are programs that a test compiles. There is no comment, option or setting that switches
a rule off, and no message suggests one.

Message wording is not normative. Codes are. Program output written before a doom stays written.

| Code | Build error |
| --- | --- |
| B001 | syntax error, unknown capability name, program over a machine limit; missing module, cycle of imports, error in the `Doomfile`; a route that says neither `public`, `guard(...)` nor `login`; a `login` route without the log-in it needs; a job at a time that is not of the form of 14.3, or in a program without routes and tools; a tool without `tools`, without a description or that is not `public` or `guard(...)` (14.17); a route, job, tool or log-in outside the entry module |
| B002 | variable not defined on every path to its use; assignment to an undeclared variable |
| B003 | unknown function, or one that is private to another module; wrong number of arguments |
| B004 | missing `main`, or `main` has parameters or a result; a test that has the wrong form (2.5) |
| B005 | duplicate function, parameter, type, field, variant or constant; a name that a module passes on and that would mean two things (12.1); redefinition of a built-in; a `for`, `match`, `all` or `any` name that is already a variable; a module imported twice or named like a group of built-ins; a variable named like an imported module, an enum or a constant; two routes that one request could match; a second log-in, or a route that takes a request of the log-in; two tools of one name, or something else at the path of the tools; the same job twice |
| B010 | effect used without declaring its capability; capability not granted by the `Doomfile` |
| B011 | literal resource (host, path, program, secret name) not covered by the manifest; resource in `needs` not covered by the `Doomfile` |
| B012 | something that changes data can be reached from a GET route, from a function of the log-in or what runs `aside` (14.3), or from a tool that `reads` or the guard of a tool (14.17) |
| B013 | a capability, a key, a fixed header, the log-in or the path of tools is declared and never used |
| B014 | the rules of the `Doomfile` are not the ones that were approved (12.4) |
| B015 | a module of a dependency is not the one that the `Doomfile` pins (12.5) |
| B020 | a code position requires a literal (SQL or HTML template, program name, pattern, secret name, the origin of a request, the start of a redirect or of `text.url`, the status of `json.answer`); a constant as a template (11.7) |
| B021 | interpolation inside a quoted SQL fragment, or where HTML is not safe (6.4); a file that `file` does not send or a status that `json.answer` does not give (14.3); an `expect` pattern that is invalid or does not say which characters it allows |
| B022 | a shell in `needs exec(...)`, or text from outside in the arguments of an interpreter, also after `expect` |
| B030 | secret flows into a sink |
| B031 | untrusted value chooses a network destination or who gets a mail |
| B032 | the key of `hmac` is not a secret |
| B033 | a key or password is written in the source |
| B034 | `hash` of a password or token from outside |
| B035 | a query or a file name uses a request but not who is signed in, or a mail to somebody else has data of this person |
| B036 | a secret decides what the program does (6.7) |
| B040 | type error (section 11) |
| B041 | a call that gives a Bool stands alone, so nobody reads the answer; or the answer of a password check or of `secret.equals` has a name that nobody reads |
| B042 | records are numbered, and the number is used as a reference (6.6) |
| B043 | a call always breaks a `requires`, or an `ensures`, `invariant`, `decreases`, `check` or `keeps` never holds (6.9) |
| B044 | a contract does something, or needs the function or struct that it belongs to (6.9) |
| B045 | something about a person who is signed in goes into a question to a model without `personal.share` (14.18) |
| B046 | a statement for the database does not fit the tables (6.10) |

| Code | Doom (run time) |
| --- | --- |
| R001 | integer overflow |
| R002 | index out of bounds |
| R003 | division by zero |
| R004 | wrong type for an operation or built-in |
| R005 | read of an unset variable |
| R010 | instruction budget exhausted |
| R011 | call depth limit exceeded |
| R012 | size limit of a string, list or file exceeded |
| R020 | capability not granted, or resource not allowed by it; a request to a private address; a change while a GET request or a tool that `reads` is answered, or here by what runs `aside`; a redirect to another server; also before the start, if the artifact needs more than the `Doomfile` grants or could reach the file with the sessions (14.3) |
| R021 | path escapes the granted roots |
| R030 | secret reached a sink |
| R031 | non-constant value used as code, or text from outside in the arguments of a program that runs text as code, also after `expect` |
| R032 | untrusted value chose a network destination or who gets a mail |
| R033 | program argument from outside begins with `-`, also after `expect` |
| R034 | a value stands where HTML is not safe (6.4) |
| R035 | the key of `hmac` is not a secret |
| R036 | `hash` of a password or token from outside |
| R037 | a query or a file name uses a request but not who is signed in, or a mail to somebody else has data of this person |
| R038 | a secret was about to decide what the program does (6.7) |
| R040 | validation failed (`expect`, `int`, `json.parse`, a URL of a request or redirect, a password too short to be stored, a stored password hash) |
| R041 | the number of a record is used as a reference to it (6.6) |
| R042 | a function was called in a way that its `requires` forbids (6.9) |
| R043 | a function did not keep what it says about itself: an `ensures`, `invariant`, `decreases` or `check`, or the promise of a struct (6.9) |
| R046 | the migrations do not fit what ran on this database (14.12) |
| R050 | external failure: database rejected the statement, file unreadable or unwritable, program could not run, secret not provisioned, server not reachable or its certificate not valid, file with the sessions broken or not writable |
| R044 | something about a person who is signed in was about to go into a question to a model (14.18) |
| R099 | internal fault (any unexpected runtime error MUST map here and fail closed) |

| Code | Judgment failure |
| --- | --- |
| J001 | malformed artifact or body, or a malformed or ambiguous route, tool, log-in or job |
| J002 | seal mismatch |
| J003 | signature missing or wrong, a trusted key cannot be used, or the trust rules of the `Doomfile` cannot be applied |
| J004 | illegal instruction, operand, constant or call |
| J005 | stack discipline violated, or execution can fall off the end |
| J006 | built-in used without its capability in the manifest |
| J007 | unsupported magic or version |
| J008 | the artifact needs more than the `--policy` file grants, or that file cannot be applied |
| J009 | a known flaw (6.5): a text with the form of a key, a shell in the manifest, a capability or a log-in that nothing uses |
| J010 | the rules of the `Doomfile` or `Deployfile` are not the ones that were approved (12.4, 13.5) |
| J011 | this server did not deploy the program with its present rules, or the program is not what its source gives (13.5) |
| J012 | what the program needs is not on this server, or it could reach what protects it (13.5) |

### 2.4 Layout

`doom fmt` gives source files one layout. Without names it takes every `.doom` file beside the entry of the package, or in
the current directory. `--check` changes nothing, names the files that have another layout and exits with 1.

- Indentation is four spaces for each open bracket, one statement stands on a line, and at most one empty line separates
  two. Where the lines of a long expression end is up to the author.
- Only blanks between tokens change. The tool MUST read its own result again and compare the tokens and comments; if they
  differ, or if one of the files has a syntax error, it changes no file.
- The text of a long string (section 3) stands one step further in than the line on which it begins, and stays the same.

- With `--json` the result has `changed`, the files with another layout, and `written`, whether they were changed.

So the indentation always shows what belongs together, and nothing can stand unseen far to the right.

### 2.5 Tests

`doom test` runs the tests in files named `*_test.doom`: those that are named, or all beside the entry of the package. Such
a file is a module without `main`, routes, jobs and log-in, and imports what it tests.

```
module notes_test
import notes
fn test_a_title_is_kept() -> Bool { return notes.title("a") == "a" }
fn r021_no_way_out_of_the_folder() { notes.open("../x") }
```

- `fn test_...() -> Bool` passes if it answers `true`. `fn r021_...()` passes only if it is stopped with that code. A test
  of another form is B004. The exit code is 0 if every test passed, 1 if one failed, and 1 if one of the files cannot be
  built; then no test runs.
- **Tests with parameters.** `fn test_...(n: Int, l: List[Str]) -> Bool` runs `--runs` times (100 by default), each time with
  other values, and passes if it answers `true` for all of them. A parameter is an Int, a Bool, a Str or a list of these;
  any other is B004. The first runs use values that programs often get wrong, such as the largest integer, the empty text and
  text with quotes, `..` or line breaks. The values arrive as input from outside: a text has the label {U}, and {U, S} if the
  parameter is named like a secret (6.5), so the rules for such text are tested too.
- When such a test fails, simpler values are tried as long as it fails for the same reason, at most 500 times. What is shown
  are the simplest values, the number of the run and the seed. `--seed` with this number makes the same values again, on every
  platform. In `--json` a test with parameters has `runs` and `seed`, and `with` if it failed.
- **What a handler answers.** Only in a file with tests an Answer has the fields `status`, an Int, and `body`, a Str: the page, the JSON, or where a redirect leads (B040). The
  body of a file is R004, as for `str`.
- A test with parameters can have a contract (6.9). Values that its `requires` does not allow, or for which it cannot be
  worked out, are passed over. At most ten times `--runs` values are made, and a test for which none was allowed fails.
- **Functions with contracts are tried without a test**, also `--runs` times and with values from the seed. These are the
  functions of the modules that the tests import, and of the test files themselves, that have a contract, also one inside, and at least
  one parameter and that only look at values (6.9). Their parameters are Int, Bool, Str, and lists, options and structs of these, at
  most four deep. Functions with other parameters, tests, modules of dependencies, and functions that do not compile with text from
  outside are left out. Half of the values are near to the numbers and texts that stand in the function and in what it calls.
- Such a function fails if it is stopped after its own `requires` held: by its `ensures` (R043), by the `requires` of a function
  that it calls (R042), or by anything else. If its `requires` allows none of the values, it is `untried`, which is no failure.
  All that kept their contracts share one line. In `--json` they are in `contracts`, in the form of a test and with the name
  `module.function`; `runs` is 0 for one that is untried. `passed` and `failed` are the numbers that the last line shows.
- Each test is a program of its own that is compiled and judged like any other, with the ceilings, limits and approval of
  the `Doomfile`. Routes and the log-in of imported modules are left out; tests call the functions behind them.
- `upload.sample(name, hex)` makes an `Upload` (14.10) with this file name and these bytes, written as pairs of hexadecimal digits
  (else R040), so that a test can call the handler of a route with files. Outside of a module whose name ends in `_test` it is
  B003, and outside of `doom test` it is R050. Its label is U.
- **Tests have no effect outside of themselves.** Files are in a new directory with the granted roots, which is removed
  afterwards; the database is in memory; secrets are invented; `input("x")` is the untrusted text `x`. Starting a program, a
  request to a server and serving are R050, after every check of the rule was made. So running the tests of code that nobody
  has read yet gives it nothing.

### 2.6 A new package

`doom new <name>` creates a directory of this name with a `Doomfile` that grants nothing, `src/main.doom`, `src/main_test.doom`, a
`README.md`, an `AGENTS.md` for coding agents and a `.gitignore` for artifacts and private keys. `--web` makes pages with a form and a database, `--login` accounts with
private records, `--api` JSON for clients with a token, and `--tool` a command that reads files and writes a report; their `Doomfile` grants what they
use. Every such package builds, passes its tests, which include attacks, and has the usual layout. A name has at
most 64 letters, digits, `-` and `_` and begins with a letter. If there is anything of this name already, nothing is changed.

### 2.7 Editors

`doom lsp` is a language server: it speaks the Language Server Protocol 3.17 over stdin and stdout. It shows the findings of
`doom check` for each open file while it is written, with the repairs of 2.9 as quick fixes, and as hints each automatic repair and whether each contract is proved (6.9); it formats (2.4), explains codes and
names, finds definitions, outlines a file and completes names.

- A file is checked with the rules of the nearest `Doomfile` at or above it. A module that the package uses is checked with the
  whole package, and any other file by itself; a missing `main` is then no finding.
- It MUST NOT run a program, write a file or use the network, so opening a folder that nobody has looked at is safe.
- A message that is not JSON, that is no request, or that asks for something unknown gets an error, and the next one is read. A
  message is at most 32 MiB. A header without a usable length ends the server with exit code 1, and so does the end of its input
  without `shutdown`.

### 2.8 What is proved

`doom prove` lists each contract (6.9), each promise of a struct at each place that makes a value of it, each calculation that could
leave the range of Int, `list.sum` included, each division and each index of a list, `text.slice` and `list.slice` included, one on a
line:

```
bank.doom:19: proved   overflow  a.cents + cents
bank.doom:32: checked  index     names[at]
    there is nothing at this position with names = [], at = -1
    write below line 30:
        requires at >= 0
14 proved, 1 checked at run time
```

What is in a dependency (12.5) counts in the last line and gets one line, such as `dependency csv: 3 proved, 1 checked at run time`; with `--json` it is
`"dependencies": { "csv": { "proved": 3, "checked": 1 } }`. Only what always fails is listed there too.

`proved` means that it cannot go wrong, `checked` that the runtime will see, and `fails` that it goes wrong whenever the program
gets there. The exit code is 1 if there is a `fails` or if the program has an error, with `--fail-on-checked` also if there is a
`checked`, and otherwise 0. With `--json` it is one object with `ok`, `proofs` (`file`, `line`, `function`, `kind`, `what`, `found`) and
the three counts. `kind` is `requires`, `ensures`, `invariant`, `decreases`, `check`, `keeps`, `overflow`, `division` or `index`. A
calculation inside a contract has no line of its own; the contract is `proved` only if nothing in it, and in what it calls, can stop the program either.

What is `checked` has advice below it, and in `--json`:

- `why`: one sentence. It names the values below, or what too little is known about.
- `example`, if one was found: `function`, and `with`, which has a value for each parameter. A value MUST have been tried: called with
  these values, which its `requires` allows, the function is stopped at this place. Only functions that do nothing but look at values
  (6.9) are tried.
- `suggest`, if something was found: `write` (a line of a contract, or the head of an `if`), and `file`, `line` and `place`, which is `below` the
  head of a function, loop or struct in this line, or `around` the statement in it. With it the place MUST be proved, or for a `requires` the
  first call that does not show it.

The search for all of this is bounded by counted steps, so the same source always gets the same advice. `build` and `check` do not
search.

### 2.9 Repairs

`doom check --fix` repairs findings that have one right answer, writes the files, checks again, and reports what is left, with the exit code of
`check`. `--dry-run` writes nothing, says what would change, and exits with 1 if there is anything to repair or left. With `--json` the result has `fixed`, a list with `file`, `line`, `code`, `message` and
`edits`, and `written`.

- **What counts as a repair.** The changed program MUST be checked. It no longer has the finding, and it has none that it did not have
  before. A finding can hide another one; then the repair waits until somebody has corrected what is behind it. If there is no such change, nothing is written and no `edits` are given.
- **The same program.** Apart from the finding, the changed program does what the program said. Nothing is evaluated earlier or later in a way that could be seen.
- **What a repair never does.** It adds no capability, `public`, `shared`, `expect`, grant or contract, removes no check, and
  changes no Doomfile, no approval and no module of a dependency (12.5). Neither `old` nor `new` ever holds a key (6.5).
- If a file was changed since it was read, or is no regular file, no file is written.

| Code | Repair |
| --- | --- |
| B005 | the second import of a module is removed |
| B013 | a capability, or one key of several, is removed from `needs`; not while the program has a B001 or B003, because the call that is not understood may be the one that uses it. A log-in is left alone: the word `login` may be missing in a route |
| B020 | an argument that joins texts with `+` becomes one literal: if all parts are literal, for each built-in; in `html`, if the others are variables or `str(variable)`; in SQL, if each variable stands alone between single quotes, where the statement can only have a value: no name of a table or column, and nothing in a `CREATE` |
| B021 | `'%{x}%'` and the like in SQL: the text is joined in a `let` on a line of its own before the statement, and bound as a whole. Only if the call belongs to the first statement of its line, and is always evaluated once in it: not in a block, an arm, a branch, a list with `for`, behind an operator that can skip it, or in the condition of `while`. The text must stand where the statement can only have a value |
| B040 | a Str as the value of an attribute that is there or not, such as `required="{x}"` (6.4): it is compared with `""` in a `let` before the statement. No other type error is repaired |
| B042 | `INTEGER PRIMARY KEY` becomes `TEXT PRIMARY KEY`, if every `INSERT` gives the key a variable that holds `id.new()` or is an `Id`, every comparison does, no field of that name has another type, and nothing needs the order or the number |

All other codes are a decision of the author: a name (B002, B003), who may open a page (B001), a permission (B010, B011), what another type error means
(B040), whether a secret is a password, a token or no secret at all (B030, B033, B036), which column holds the owner (B035), or which
side of a contract is wrong (B043).

### 2.10 What a person looks at

`doom review <new>` shows what a program may do: routes and who may open them, jobs (14.3), the tools of agents (14.17), the places of `personal.share` (14.18), the capabilities of each module with the places that use them, servers, secrets,
each `expect` with its pattern (6.5), contracts that are not proved, dependencies, and the rules of the Doomfile. It takes a folder with a
Doomfile (by default the current one), a source file, an artifact or a `.doompack`, whose signature it does not check. For a folder with a Deployfile (13.5), or
the Deployfile itself, it shows what that server allows and adds. It runs nothing and writes nothing.

`doom review <old> <new>` shows only what changed. Each change is *wider*, or for a person to *look* at, or neither. The exit code is 4 if there is a change of the first two kinds.
Wider is:

- a route that is new, unless the old version has a route with the same guard that does the same, or a log-in for a `login` route; one that is new and `public`, `shared` or `upload`,
  or became one of these; and one whose access is another one, unless it was `public`. Two paths that differ only in the names of their holes are one path;
- a log-in that is new; a guard, or the function that finds an account, whose code or the code of a function that it calls, through all levels, is another one;
- a job that is new, or that runs at another time, unless `every` got a longer time;
- a second factor that is not required or not there any more, links by e-mail that are new or lead elsewhere, `open`, another keeper of the accounts,
  and a route that asks for the password later or not again (14.14);
- a tool that is new, whose access is another one, unless it was `public`, that became `shared`, or that may do more now: `reads` is the least, `aside` more, and neither of them the most; and a route that no longer runs `aside`;
- a `personal.share` in a function that had fewer of them;
- a capability, or a parameter of one, that a module did not have and that its old ones do not cover; and one that a route, a tool, a job or `main` reaches through the functions that it
  calls, and that only others reached before. Routes with the same guard count together;
- an `expect` that its function did not have, for this pattern and for the text that is made in this way, unless it takes the place of one in the same function that is about the same text
  and has a pattern that takes everything that the new one takes;
- a contract (6.9) that is gone, or whose condition is another one, also by way of a constant or a function that it calls, while its function or struct is still there. It is not wider if
  each part of an old condition between `&&` is still there, or a tighter bound of the same value, as `result <= 5` after `result <= 9`. This takes both sources, the same parameters, and
  is not for `requires`. Wider is also a `requires` that a function did not have. An artifact shows of an `invariant`, `decreases`, `check` or `keeps` only that a function has fewer checks than before;
- a new migration (14.12) that deletes a table, a column or rows, changes rows, or gives something another name; and one that is gone, says something
  else or stands at another place, because databases on which it ran stop the new version;
- a dependency that is new, on one line with all that it may use, or has another text, and a module of one that became a module of the program with another text;
- in the Doomfile: a grant, a missing `[grants.module]` section, more `fuel` or `workers`, another key, no signature or approval where there was one, or an approval by another key; or no
  Doomfile where there was one. Keys count by what they are and not by the names of their files;
- in a Deployfile: a grant, a higher or missing limit, another trusted key or host, `numbered_tables` or `narrow` that became true, `sessions` that are kept, a `private` address that is new or that others than this computer reach, a `control` file, other or no
  `proxies` than before, no approval where there was one or one
  by another key, and any other entry with another value.

For a person to look at, because no rule says whether it is right:

- a statement of SQL, or a program for `exec`, that a function did not run before, and one that gets values that are made in another way;
- SQL that was there before and that a route, a tool, a job or `main` reaches for the first time, as above;
- a description that agents get of a tool, its arguments and their fields, and that says something else now. Every review shows these texts;
- a route, a tool or a log-in page that another function answers, and a function with contracts that is gone.

Every other function whose code is new, changed or gone is named, with the capabilities that it uses. What the compiler made for a part of a function, such as the loop of a list,
counts as that function. Whether its code is right, a review does not say.

What cannot be shown to be narrower is wider. An artifact holds no lines. Its dependencies, and whether a contract is proved, are the word of its verdict; everything else is read from the
bytecode. Everything that comes from the program is shown so that it can neither control a terminal nor become Markdown.
If one of the two would not be built the exit code is 1, and 2 if the judge refuses it.

With `--json` one version is an object with `name`, `version`, `from`, `pages`, `login`, `jobs`, `tools`, `shared`, `modules`, `servers`, `secrets`, `expect`, `unproved`, `proved`,
`dependencies`, `rules`, `migrations` and `tables`, or for a Deployfile with `name`, `server` and `approved_by`. Two versions are an object with `wider`, `look`, `old`, `new` and `changes`, a list with `wider`, `look`, `kind`, `what` and, if it is known, `file` and `line`.

### 2.11 Coding agents

`doom mcp` is a server for the Model Context Protocol, version 2026-07-28, over stdin and stdout, one message on a line. Clients that begin with
`initialize` get version 2025-11-25 or 2025-06-18. It has the tools `check`, `fix`, `format`, `test`, `prove`, `explain`, `guide` and
`review`, which do what the commands do and give the same documents as `structuredContent` and as text. `folder` in a document says where its files are.
At most 100 findings are given, and `left_out` says how many there are beyond that.

- It MUST read and write only below its folder, the current one by default. Paths that lead out, also by `..`, a link, a network name or an entry of a Doomfile,
  are refused, before anything outside is opened. This holds for every file that a tool reads, also for the keys in `[trust]` and for an approval: a path is followed one part after the other, a link that leads out
  ends it, and what is read is a regular file. No answer tells whether there is something outside. Only the key that the operator names in `DOOM_APPROVER` can be elsewhere. Only `fix` and `format` write.
- It MUST NOT build, run or deploy a program, use a private key, or give a secret or `DOOM_BUILD_KEY` to a tool. `test` has the limits of 2.5.
- Each call is a process of its own, which is stopped after 30 seconds, or 120 for `test`, when the client cancels it, and when the server ends. Four run at once and 64 wait. When the
  server ends it waits for the calls that it stopped, and removes what their tests wrote. A server that was killed cannot, so the next one removes its folder before it ends: only one with a name and a lock file that `doom mcp`
  makes, whose lock nobody holds any more, or an empty one that is older than an hour. What is still in use then stays for the one after it. A message has at
  most 4 MiB and an answer 16 MiB.
- A message that is not JSON, is too long or is no request gets an error, and the next one is read. What a tool cannot use is an answer with `isError`, so
  that a model can read why.
- Nothing in a source, a file name or the output of a program changes what the server does. The descriptions of the tools are fixed texts.

### 2.12 While somebody writes

`doom dev` checks a program, runs its tests and starts it with `doom run`, again after every change of a source, the Doomfile or its approval. All options after the
source go to `doom run`, except `--sign`, which signs the build.

- A program with a finding or a failing test MUST NOT start. The one that runs is stopped only when there is a better one.
- For a source file without a package only `<name>_test.doom` is run.
- If the Doomfile asks for a signature and there is no `--sign`, the program is checked and tested and not started.
- The program ends with `doom dev`, however that ends, and its artifact is removed. Files are looked at five times a second.

### 2.13 Icons

`doom icons` shows the files of 2 with their icons in the file manager, for the user who runs it and without administrator rights.
`--remove` takes away what it added. The exit code is 1 if something could not be written or removed.

- It MUST NOT change what opens a file, replace an ending or a description that belongs to another program, or write anything if all is there already.
  If it cannot find out what is there, it changes nothing and the exit code is 1.
- **Windows.** Under `HKCU\Software\Classes` there is one kind for each of source, sealed program and key, with a name and a `DefaultIcon` and no command,
  and the endings `.doom`, `.doomed`, `.deployed`, `.doompack` and `.doomkey` name it. An ending that has a key already, there or for all users, is left alone, and
  the command says so. The pictures are in `%LOCALAPPDATA%\doom-lang\icons`.
- **Linux.** `mime/packages/doom.xml` and `icons/hicolor/<size>/mimetypes/doom-lang-*` below `XDG_DATA_HOME`, by default `~/.local/share`. Every kind is a sort of
  `text/plain`. If there is a `doom.xml` of another program, nothing is written and the exit code is 1.
- **Elsewhere** it changes nothing, says why, and the exit code is 0.

### 2.14 Following a program

`doom run --trace` writes a line to stderr for each step of the program, with its file and line: every call with its arguments, every result,
every effect and question to the outside (each built-in with a capability, `input`, `print`, `respond`, `expect`, `json.parse`, `json.read`,
`id.new`, `id.parse`, `random.bytes`, `password.*` and `secret.equals`) with its values, every condition, and where the program stopped.
`--trace-file FILE` writes to a new file, and `--trace-json` writes one JSON object in each line. `doom test --trace NAME` runs only this test and
shows the steps of the failing run, or else of the last one.

- A value MUST NOT show more than `print` would: one with the label S is `[REDACTED]` wherever it stands, and so is a map whose keys depend on one.
- **What a program treats as a secret is hidden too:** the arguments of `password.verify` and `secret.equals`, those of `password.hash`, `hmac` and `account.create` that
  are one, the body of `mail.send`, and the results of `password.hash`, `hmac` and `random.bytes`. From then on the same text is hidden everywhere, as a part of another
  text if it has 8 characters or more, and also in the 100 steps before. Doom remembers 200 of them. A value that no such function gets is shown.
  Two runs that differ only in values with the label S have the same trace (6.7).
- Text is quoted and escaped so that it can neither end a line nor control a terminal. At most 80 characters of a text, ten items of a list
  or map and four levels are shown, and 100,000 steps.
- A trace is for whoever runs a program on their own computer. No Deployfile can ask for one, and `run` refuses the options for a deployed
  program (2).
- Without these options the machine does nothing for them. With them it takes no short cuts, results and fuel are the same,
  and a server answers one request after the other (14.3).

### 2.15 Databases

`doom db status` lists the migrations (14.12) that ran on a database, with their time, and those of the package here that did not. It exits with
1 if the package here would be stopped with R046. `doom db backup <new file>` writes a copy while a server goes on; the copy shows one moment. It gets
its name when it is complete, only this user can read it, and it never replaces a file. It keeps no change waiting, except on a file that has no write-ahead log yet or cannot have one: there it also waits itself, up to two minutes, for a gap between two changes. Beside a Deployfile both use its database, and refuse
`--db`. Neither makes a database or changes what is in it.

### 2.16 A description for other programs

`doom api` writes the routes of a program without errors as an OpenAPI 3.1 document in JSON, to standard output or to the file after `-o`. A program without routes
and one with errors give exit code 1, and nothing is written.

- `paths` has every route, and `components` each struct that a body or an answer uses, under its name, or with the name of its module in front if another module
  has a struct of this name. The schemas are those of 14.16.
- `summary` is the first line of what `///` says above the route, or else above its handler, and `description` all of it if there are more lines.
- `security` says who may call: nobody has to say who they are for `public`, `__Host-doom` is the cookie for `login`, and a guard asks for the header that it reads from
  `req.headers` with a literal name. For a guard that reads another number of headers than one, the description says which function decides.
- The parameters of the address are the values of the path and the literal names with which the handler reads `req.query`. A form has those of `req.form`. Every method but GET
  needs the header `Origin` (14.3).
- The answers are those that the handler returns, also by way of variables, branches and calls: the statuses, and the type of what `json` and `json.answer` get. The answers of
  the runtime to a wrong body, a missing name and a missing session are added.
- The tools of 14.17 are not part of it, because agents ask the server itself. Nothing serves the document. It is not normative that two versions of `doom` write the
  same one.

# Part A: core language (validated by the reference)

## 3. Lexical structure

- Whitespace (space, tab, carriage return) and newlines separate tokens and are otherwise insignificant. `//` starts a
  comment to end of line. In Part B, lines that begin with `///` and not `////` describe what the next token begins, if nothing else stands on
  their line: a module, a route, a function, a parameter, a struct, a field or a tool. Elsewhere they are ordinary comments. The text is what follows `///`
  and one space, with the lines joined by newlines. A description that becomes a part of the artifact has at most 2,000 characters (B001). Agents and models read these texts and do what they say, so a character that nobody sees (2.3) in one of them is B001 in every module, also of a dependency, and J001 in
  what an artifact says about a tool.
- Bidirectional control characters, and control characters other than tab, carriage return and newline, are B001 anywhere in
  source, including comments and strings: they can make source display differently from what it means. For the same reason a
  carriage return is only allowed right before a newline.
- Identifiers: `[A-Za-z_][A-Za-z0-9_]*`.
- Keywords: `module needs fn let if else while return true false`. Sections 11 and 12 add more. `route`, `public`, `guard`,
  `shared` and `login` mean something only at the start of a program (14.3), `const` and `enum` only outside of functions
  (11.1), `tools`, `tool`, `reads`, `aside`, `upload` and `json` only beside them, `break` and `continue` only as a statement of their own, and the words of contracts only in their places (6.9). All of
  these are free as names.
- Integers: decimal digits; the value MUST NOT exceed 9223372036854775807 (B001). There are no negative literals; `-` is an
  operator.
- Punctuation: `( ) { } [ ] , . = < > + - * / % ! ;` and `== != <= >= && ||`.
- Strings: double-quoted, on one line. Escapes: `\n \t \" \\`; any other escape is B001.
  - `{name}` is an interpolation hole; `name` MUST be an identifier. In Part B it can be followed by fields, as in
    `{user.home.city}`. Nothing else stands in a hole, not even a blank (B001).
  - `{{` and `}}` are literal braces. A single `}` is B001.
  - A string is a sequence `lit, hole, lit, ..., lit` with n holes and n+1 literal parts (parts may be empty).
  - A *plain literal* is a string with no holes.
- Long strings (Part B): `"""`, which only blanks may follow on its line, begins one. The first line below it whose first
  characters after blanks are `"""` ends it, and the program goes on behind them. The lines between are the text, joined by
  newlines, without one at the end. The blanks before the ending `"""` MUST stand at the beginning of each line and are taken
  off; a line of blanks only may be shorter. Escapes and holes work as in other strings, `"` stands for itself, and `"""`
  inside the text is B001. In every other respect it is the string with this text.

## 4. Grammar

This is the grammar of Part A. Section 11.1 extends it, and makes the type of every parameter mandatory.

```
program  = "module" IDENT { needs } { function } ;
needs    = "needs" cap { "," cap } ;
cap      = IDENT [ "." IDENT ] [ "(" PLAIN { "," PLAIN } ")" ] ;
function = "fn" IDENT "(" [ IDENT { "," IDENT } [ "," ] ] ")" block ;
block    = "{" { stmt } "}" ;
stmt     = "let" IDENT "=" expr [ ";" ]
         | IDENT "=" expr [ ";" ]
         | "return" [ expr ] [ ";" ]
         | "if" expr block [ "else" ( block | ifstmt ) ]
         | "while" expr block
         | expr [ ";" ] ;
expr     = or ;
or       = and  { "||" and } ;
and      = eq   { "&&" eq } ;
eq       = rel  { ( "==" | "!=" ) rel } ;
rel      = add  { ( "<" | "<=" | ">" | ">=" ) add } ;
add      = mul  { ( "+" | "-" ) mul } ;
mul      = unary { ( "*" | "/" | "%" ) unary } ;
unary    = ( "-" | "!" ) unary | primary { "[" expr "]" } ;
primary  = INT | STRING | "true" | "false" | "(" expr ")"
         | "[" [ expr { "," expr } [ "," ] ] "]"
         | name [ "(" [ expr { "," expr } [ "," ] ] ")" ] ;
name     = IDENT [ "." IDENT ] ;
```

- All binary operators are left-associative.
- `return` has no expression when the next token is `}` or `;`.
- A dotted name MUST be called. Functions are not values.
- Because newlines are insignificant, a statement that begins with `(`, `[` or `-` continues the
  previous expression. Authors separate such statements with `;`.
- Capability names: `db`, `fs.read`, `fs.write`, `exec`, `net`, `secrets`, and those of section 14: `log`, `mail`, `net.header`, `net.key`,
  `http.serve`. Any other name is B001. Repeated `needs` entries for one capability accumulate their parameters.
- An implementation MAY limit nesting and expression size. Going over such a limit is B001, never a crash. It MUST accept 90
  nested blocks and a chain of 900 operators.
- Variables are function-scoped. `let` declares or re-declares; plain assignment requires a prior declaration (B002).

## 5. Values and labels

Values: `none`, Bool, Int (signed 64-bit), Str (sequence of Unicode scalar values), Html (a Str
produced only by `html`), List (immutable, heterogeneous).

Every value carries a label, a subset of {U, S}: U means untrusted, S means secret. A list
carries its own label and each element carries its own. The *deep label* of a value is its label
joined with the deep labels of its elements. Join is set union.

`text(x)`, the text form of a value: `none`; `true` / `false`; decimal integer; the string itself;
for a list, `[` + elements' text joined by `, ` + `]`. The *redacted text form* is the same except
that any value whose own label contains S is written `[REDACTED]`.

HTML escaping replaces `&` `<` `>` `"` `'` with `&amp;` `&lt;` `&gt;` `&quot;` `&#x27;`, in that order of precedence.

## 6. Static analysis

The compiler MUST reject a program with any error below and MUST NOT write an artifact.

### 6.1 Label inference

Labels are inferred. The language has no label annotations.

| Expression | Label |
| --- | --- |
| integer, boolean, plain literal | {} |
| string with holes | join of the hole variables' labels; for *who* see 6.5 |
| variable | its current label in the flow environment |
| list literal | join of the elements |
| unary, binary, index | join of the operands; what a secret may not decide is B036 (6.7) |
| call to a user function | result of analysing that function with these argument labels |
| call to a built-in | section 8 |

- Analysis is flow-sensitive. After `if`, a variable is defined only if defined on both branches
  (a missing `else` is an empty branch), and its label is the join. A `while` body is re-analysed
  until labels stop changing; variables first declared in the body are not defined after the loop.
- Each function is analysed once per distinct tuple of argument labels. Its result is the join of
  all `return` expressions. Recursion is solved by fixpoint iteration starting from {}.
- Every function is also analysed once with all-empty argument labels, so that errors in
  unreachable code are reported.
- A use of a variable not defined on every path is B002.
- Findings are de-duplicated by (line, message). All findings are reported, sorted by line.

### 6.2 Capability checking

A call to a built-in that requires a capability (section 8) is B010 unless the module declares it. A literal resource
argument not covered by the declaration is B011. Non-literal resources are checked at run time (R020, R021).

A literal path is covered by root `r` if, after lexical normalisation, it is not absolute, does
not start with `..`, and equals `r` without its trailing `/` or starts with `r` + `/`.

A root declared for `fs.read` or `fs.write` MUST itself be relative and stay inside `--root` after lexical normalisation,
else B011. At run time such a root in a manifest grants nothing. In both rules `\` counts as a separator and a `:` is
refused, so that the answer does not depend on the platform.

### 6.3 Templates

`html`, `db.query` and `db.exec` take exactly one argument, which MUST be a string literal
(B020). Any hole whose label contains S is B030.

SQL rewriting, applied left to right over the parts, building `out`:

1. Append each literal part to `out`.
2. At a hole: let `q` be the number of `'` characters in `out`.
   - If `out` ends with `'`, the next literal part starts with `'`, and `q` is odd: remove the
     trailing `'` from `out` and the leading `'` from the next part.
   - Otherwise, if `q` is odd: B021.
   - Append `?` and record the hole's variable as the next bound parameter.

The compiled call passes `out` as a constant and the recorded variables as a list.
`html` compiles to a constant list of the n+1 literal parts and a list of the n hole values.
A list or struct in which only literal texts stand compiles to a constant list too, with the same labels as one that MKLIST makes.

### 6.4 Values in HTML

Escaping is right only for the place it is meant for. The compiler reads the literal parts of an `html` template with a
small scanner, finds out where each hole stands, and refuses the template (B021) if a value would not be safe there. The
runtime runs the same scanner on the parts it is given (R034).

| Where the hole stands | What happens |
| --- | --- |
| between tags | escaped; a value of type Html goes in as it is |
| in `<title>` and `<textarea>` | escaped; Html is refused (B040, R004) |
| in a quoted attribute | escaped; Html is refused (B040, R004) |
| in a quoted attribute that holds a URL | the rules for URLs below, then escaped |
| as the value of an attribute that is there or not | a Bool, and nothing beside it: `true` writes the name of the attribute alone, `false` leaves it out |
| in the `content` of a `<meta>` with a permitted name | escaped, or the rules for URLs; Html is refused (B040, R004) |
| anywhere else | B021, R034 |

- *Anywhere else* is: unquoted attributes, names of tags and attributes, comments, `<script>`, `<style>`, `<iframe>`,
  `<noscript>`, `<svg>` and `<math>`; the attributes `on...`, `style`, `srcdoc`, `srcset`, `imagesrcset`, `ping` and
  `attributionsrc`; and every attribute of `<script>`, `<link>`, `<base>`, `<meta>`, `<object>`, `<embed>` and `<iframe>`.
- *There or not* are `autofocus`, `autoplay`, `checked`, `controls`, `default`, `disabled`, `formnovalidate`, `hidden`, `inert`, `ismap`,
  `itemscope`, `loop`, `multiple`, `muted`, `novalidate`, `open`, `playsinline`, `readonly`, `required`, `reversed` and `selected`: HTML reads
  `required="false"` as required. Any type but Bool is B040 there (R004), and text beside the value B021 (R034).
- An `Option` of a value with a text form is permitted where it is the whole value of any other quoted attribute that takes a value. `some(x)` is
  written like `x`, with the same checks of its place, its labels and its address. `none` leaves the attribute out, with the space before it.
  Anywhere else an Option is B040. An Option of a list, an Option or Html is B040 there too (R004).
- A list is no value of an attribute: as the whole value of a quoted attribute it is B040. `text.join` makes one text of its items.
  A mixed value (11.2) is B040 there if the template also has an attribute that can be left out, because it could be a list; `str(x)` can stand there.
- *Permitted names* of a `<meta>` are `description`, `author`, `keywords`, `application-name`, `theme-color`, `og:title`, `og:description`,
  `og:site_name`, `og:type`, `og:locale`, `og:image:alt`, `article:author`, `article:section`, `article:tag`, `article:published_time`,
  `article:modified_time`, `twitter:title`, `twitter:description` and `twitter:image:alt`, and for a URL `og:url`, `og:image` and `twitter:image`. A
  tag with a value has exactly one `name` or `property`, with one of these as literal text without character references, exactly one `content`,
  and besides only `id`, `lang` and `media`. So `http-equiv` never stands beside a value, whatever the order, and a value never chooses the
  referrer policy or where the page leads.
- An attribute holds a URL if it is `action`, `formaction`, `cite`, `poster`, `background`, `longdesc` or `manifest`, or if
  its name contains `url`, `uri`, `src` or `href`, such as `data-url`.
- A template begins and ends between tags, so that joining two pieces cannot move a hole to another place. It need not close
  every element, except `<svg>`, `<math>` and `<noscript>`.
- What browsers could read in different ways is refused also without a hole: a `<` that begins no tag, an attribute without
  a space before it, a comment that a browser ends early, `/>` on an element that needs an end tag, a doctype other than
  `<!DOCTYPE html>`, and the obsolete elements `plaintext`, `xmp`, `noembed`, `noframes`, `frameset`, `frame` and `applet`.

A template in which a value can leave out its attribute or stands in a `<meta>` is filled by the built-in `html.choice` instead of `html`. It has the
same arguments, checks and fuel, takes a Bool or the list of an Option there, and is known since version 10. The name cannot be called from source
(B003). In `html` a Bool is still written as `true` or `false`, and a value in a `<meta>` is R034, so older artifacts keep their pages.

**URLs.** A hole at the start of the attribute takes a whole URL. Any other hole is one piece of a URL: every byte except
letters, digits and `-._~` is percent-encoded. A hole cannot be part of the host (B021). Then the finished URL is checked as
a browser reads it. If it has a scheme other than `http`, `https` and `mailto`, contains a control character, begins with a
space, or if a piece makes a path segment `.` or `..`, the attribute gets `about:invalid` instead, which leads nowhere, and
the audit event `link.replaced` says how many. A page would otherwise fail for everyone because of one stored link. In the
literal text of such an attribute `&` is allowed only after a literal `?` or `#`, because a browser reads `{a}&#58;{b}` as
`{a}:{b}`; spaces and backslashes are B021.

### 6.5 Known flaws

These are errors like any other: no artifact is written. Messages never repeat a key or password they found.

| Flaw | Build | Judge | Run |
| --- | --- | --- | --- |
| A key in the source: text in the form of a known kind of key, a private key, a password hash or a URL with a password, in any string, name or comment, and in the artifact in any text. In the Doomfile it is B001 | B033 | J009 | |
| A password in the source: literal text that is stored under, compared with, passed or returned as something named like a secret, or given to `password.hash` | B033 | | |
| A shell in `needs exec(...)` | B022 | J009 | |
| Text from outside in the arguments of an interpreter or of a program that runs another one, also after `expect` | B022 | | R031 |
| `hash` of a password or token from outside: too fast to protect it | B034 | | R036 |
| A password, token or cookie from outside in any sink (its label is {U, S}, see below) | B030 | | R030 |
| An `hmac` whose key anyone can know | B032 | | R035 |
| A password check, or a comparison with `secret.equals`, whose answer nobody reads | B041 | | |
| A secret that decides what the program does (6.7) | B036 | | R038 |
| A capability, a key or a header in `needs`, or a log-in, that nothing uses | B013 | J009 | |
| A GET route, or a tool that `reads`, that changes something; something that runs `aside` and changes something here | B012 | | R020 |
| A query or a file name that takes something from a request but not who is signed in | B035 | | R037 |
| A mail to somebody whom a visitor or another text from outside chooses (14.13) | B031 | | R032 |
| A mail to somebody else with data of the person who is signed in (14.13) | B035 | | R037 |
| A redirect that could lead to another server (14.3) | B020 | | R020 |
| A password of fewer than 15 characters (14.2) | | | R040 |
| A text about somebody who is signed in, on its way to a model (14.18) | B045 | | R044 |

- *Named like a secret*: the name ends in `password`, `token`, `api_key`, `secret` or one of the other words in
  `doom_code::flaws`, without regard to case, `_`, `-`, `.` and spaces. `input` of such a name, and a field of a request
  with such a name or with the names `Authorization` and `Cookie`, have the label {U, S}. `password.verify`, `password.hash`
  and `hmac` accept them.
- The program names count as the system reads them: without the directory, `.exe` or a version, so `python3.12` is `python`.
- **Records.** On a route with a guard or behind the log-in that is not `shared` (14.3) the request also has the label
  *personal*, and the second parameter of the handler has the label *who*. *Personal* follows a value as U does, and stays on
  the results of `expect`, `int`, `hash`, `hmac`, `password.hash`, `len` and `password.verify`. A statement of `db.query` or
  `db.exec` whose values are *personal* and among which no value is *who* is refused, and so is the name of a file in
  `fs.read`, `fs.write`, `file` and the functions of 14.10 and 14.11 that is *personal* and not *who*. What a permitted query or file returns is the program's own
  data and has neither. The answer of `http.get`, `http.post` and their `try_` forms, and the output of `exec`, are *personal* if
  anything in the address, the body or the arguments was: `http.get("https://a.example/{x}")` can give x back.
- **People.** On every route and tool that is not `public`, the request and the name of the person have the label *private*, and also the label *own* if the route or tool is not `shared`. The request that a guard gets has both, because whoever is let in has sent it. What the functions of the log-in get has *private*: the name that somebody typed, and the forms of the runtime (14.3, 14.14). Both follow a
  value as U does, stay on the results of `expect`, `int`, `hash`, `hmac` and `password.hash`, and are on everything that `db.query`, the functions that read files, `exec`,
  and the functions of 14.4 return for arguments that have them. `len`, `password.verify` and `secret.equals` keep only *own*. A mail to somebody else may not have *own* (14.13), and a question to a model may not have
  *private* (14.18). They are two because people who share records may write them to each other, while a model is none of these people. The author has one word for both: only `personal.share` takes them away.
- **Who.** *Who* means that the whole name is in the value, so that nobody can put another one in its place. The table says
  what becomes of it. *Personal* in the table stands beside U and the other labels of the parts, which are joined as always, and
  beside *own*, also on a route that is `shared`.

  | Made from a value that is *who* | |
  | --- | --- |
  | the value in a variable, field, list, map, Option or variant of an enum, or what `if`, `match` and `??` give if they give this one; `str`, `expect`, `hash`, `hmac`, `password.hash`, `json`; a text with holes and `+` of two texts, if the name can be read out of it in one way (see below) | stays *who*. A list, map or struct does not say it for its parts: each one has its own label |
  | `int` and `id.parse` | stays *who* if the text is the name. If it is *personal* too, there was something beside the name, and only *personal* is left: `int("0{x}")` is x. The machine also makes it *personal* if the text is not how the number or id is written: `07` is another name than `7`, and an id has small letters |
  | arithmetic, also `-n`; `json.parse` and `json.read`; the functions of 14.8 and 14.9, but not an item that they leave as it is; any built-in for which nothing else is written | *personal* |
  | any other text with holes or `+`; `str` of a list with more than one item | *doubtful* |
  | `html` | the same as a text with holes, if each value has only ASCII letters, digits, `-`, `_` and `.` and none is a choice or a link that was replaced (6.4). *Doubtful* otherwise, because a page writes other characters in another way |
  | comparisons, `State.name` and `State.parse`; what stands under this key in a map or at this position in a list; `len` | neither. The answer depends on who asks, and nobody can choose it |

  The compiler has one label for a variable, a list, a map or a struct, and is as strict as the machine with these rules: where
  `if`, `match`, a loop or a function gives one value or another, all of them have to be *who*, and so have all items of a list
  or map. How a name is written only the machine knows. For a field of a struct and for a value in a variant of an enum, all that the program ever puts there counts.
- **Joined texts.** `an` with `n` behind it is `ann` too, so a text with a name in it does not always say whose it is. Its parts are
  literals and values. A value without any label counts as a literal, literals that follow each other are one, and empty ones do not
  count. The text stays *who* if one of its values that are *who* fulfils all of these:

  1. On each side of it is a literal, or the beginning or end of the text.
  2. The *mark* at each side is the character of the literal that stands next to the value if that is ASCII and no letter or digit,
     and the whole literal otherwise. The mark behind the value is found for the first time in value and mark directly behind the
     value, and the mark in front of it for the last time in mark and value at the beginning. So `ann-b` is not *who* in `{user}-{id}`.
  3. If other values stand both before and behind it, the mark in front of it stands nowhere else before it.

  So the text tells the name, whatever visitors write: with fixed text on one side, that side gives one end of the name and the mark
  gives the other, and with values on both sides rule 3 gives its beginning. `a + b` is a text of two parts, so `user + "-" + x` does not
  stay *who* and `"{user}-{x}"` does. The compiler sees rule 1. The machine has all three, for each text that it joins, and pays one unit of fuel
  for each byte of a text with a name in it.

  Texts are compared by their bytes. A mark that a name or value begins with, such as U+0301, joins with the letter in front of it on the screen and
  for some disks, but not here: `e` and the name U+0301 `n` are another text than `én`. Nothing brings a joined text into a normal form,
  a mail or an account takes none that is not in its one form already, and the name of a file has to be spelled as on the disk (below).

  A text that stays *who* and has a value in it that is not *who* is also *personal*: `"{user}.{x}"` tells whose it is, and is still not
  the address or the account of this person, wherever x is from (14.13, 14.14).

  A text without this is *doubtful* (*unsure* in the code). As a value of a statement or the name of a file it is B035 and R037 where no other value is *who*, also
  without anything *personal*, except on a `shared` route. `hash`, `hmac`, `expect` and `str` keep the label, and where *who* becomes
  *personal* it does too. It says nothing about texts of two forms in one column: `"{user}:{x}"` beside `"{x}:{user}"` needs a second column.
- **Names of files.** The name of a file that is *personal*, *who* or *doubtful* must not lead from the files of one person to those of
  another. These are R037: a part that is empty, `.`, `..` or has `~` and a digit; on Windows also a part that ends in a dot or
  space; and a name of a person with `/` or `\` in it, wherever it stands in the name of the file. Many systems find `ann` for
  `ANN`. So the machine also looks whether each part below the granted folder is spelled as on the disk: the folders before
  it opens the file, and the last part after that and before it reads or changes the file. Otherwise it is R037. A new file is
  made only if there is none by any spelling. The system is asked for the true spelling of a name in a folder, by another spelling
  of it, so that a system that only repeats the question is seen. This costs the same in a folder of any size. A letter with a mark and
  the same letter with the mark by itself are two spellings. Only where it gives no such
  answer, as for a link, for a name that is not spelled right, on macOS also for one without large and small letters,
  and on other systems for one that is not ASCII, is the folder listed. Then each
  name in it costs one unit of fuel, once in a request (R010). On such systems a file belongs to whoever came first, and somebody
  whose name differs only in the size of letters cannot use it.
- **Checked text.** `expect` is the author's word that a text has a certain form. It is no longer untrusted then, and gets
  the label *checked*, which follows a value as U does and ends at `int`, `id.parse`, `hash`, `hmac`, `len` and
  comparisons. Checked text may choose a server among those in `needs`. It is still text that somebody outside wrote: it
  may not be in the arguments of an interpreter (B022, R031), and as an argument of another program it may not begin with
  `-` (R033), also not as part of `--name={text}`; an option and its value are two items of the list. The runtime also remembers for a number or id made from such text that it is no constant, so that nothing
  from outside is ever a statement, a pattern, a part of a page or the name of a program, whoever compiled the artifact.

What this cannot find: a secret under a harmless name or in disguise; whether a query compares the person with the right
column, or a file name puts them in the right place; how the database compares them: a column of numbers finds the row of `7` for the
texts `07`, `7.0` and `+7`, and one with `COLLATE NOCASE` that of `ann` for `ANN`, so keep names in columns of type TEXT; whether texts of two forms in one column are the same for two people (6.5); and what a condition reveals about data that is not secret (1.2). It can refuse good code: `let
token = "word"` in a program about words is B033, and another name solves it.

### 6.6 References to records

Whoever sees record 17 knows that there is a 16. If one check is missing somewhere, a short script then reads them all. So
references to records are random. This is a second protection and does not replace the rule for records in 6.5.

An `Id` (14.7) is a random UUID, version 4. These are B042 in the compiler and R041 in the runtime:

| What | Seen by |
| --- | --- |
| `CREATE TABLE` or `ALTER TABLE ... ADD` with a key that is a whole number, or a column named like a record that is a number or has no type | the text of the statement |
| The number of a record in an attribute or URL of `html`, in `redirect` or `text.url`, or in a JSON answer of a route | the label *number*, below |
| A statement that compares a column named like a record with a value from a visitor that is, or could be, a number | the text of the statement and the label of the value |

- *Named like a record*: the name is or ends in `id`, as in `id`, `order_id`, `noteId`, `userid` or `rowid`, or is `pk`,
  `uid` or `oid`. `paid` and `grid` are not.
- *Number*: whole numbers that a query reads from a column named like a record, or calculates from one, have this label. It
  follows a value like U, also through `str`, `hash` and `expect`, and ends at `==`, `<` and the like, and at `count`. The
  number may be shown as text between tags; only links, forms and data for programs lead somewhere.
- **The runtime also asks the database.** A column is the number of a record if it alone is the key of its table and holds
  whole numbers, whatever its name is, and whether the program or another one made the table. This also holds through views
  and queries in brackets.
- Text from a visitor becomes an `Id` with `id.parse`. Text that passed `expect` may be compared too, because another
  program may use references of another form, but not if it is a number (R041).

What this cannot find: in a table that another program made, the compiler knows a record number only by its name, and the
runtime has to stop the others; a counting number that was copied into an ordinary column with an unrelated name gets past
both; and nothing in a UUID says whether another program really made it at random. It can refuse good code: `year INTEGER
PRIMARY KEY` counts nothing, and a `customer_id` that another company assigned may have to be a number. Make the first `year
INTEGER NOT NULL UNIQUE`, and store the second as `TEXT` or under a name such as `customer_number`.

A database that already has numbers keeps working: programs may read them, join tables with them, show them, and look
records up by numbers that do not come from a visitor. To link to such a record, add a column with random ids and use that.

### 6.7 Secrets decide nothing

A program that does one thing or another depending on a secret tells it to whoever watches, one question at a time. Ten
questions of the form "is it above 500?" are enough for a number below 1,000. So a value with S may not decide anything.
These are B036 in the compiler and R038 in the runtime:

| What | Why |
| --- | --- |
| The condition of `if` and `while`, and the first operand of `&&` and `||` | what runs next shows the answer |
| The index of a list, the key of a map in `m[k]` and `put`, and the name in `input(name)` | what is found there shows which one was chosen |
| `int`, `id.parse`, `json.parse`, `json.read` and `expect` of a secret, and `random.bytes(n)` with a secret `n` | whether they fail shows the form of the secret |
| `-`, `*`, `/`, `%`, unary `-`, and `+` between numbers | where a calculation overflows or divides by zero shows how large the number is |

Everything else that keeps S on its result is allowed, because nobody sees the result: comparing with `==`, joining texts,
`len`, lists, structs and functions. Four things may be asked:

- **Whether it is the right one.** `secret.equals(a, b)` compares two texts as a whole and gives a Bool without S. It takes
  the same time wherever they differ. To ignore the answer is B041, and to compare with a text in the source is B033.
  The audit event `secret.equals` names no value. A program that uses it has version 6 (9.1).
- **Whether a password is right**, with `password.verify` (14.2).
- **Whether it is empty**, with `==` or `!=` and the literal `""`.
- **Whether there is one**: an Option that holds a secret, and the number of items in a list of secrets.

**The claim.** Take a judged program and run it twice with the same input, files, database, requests, random numbers and
clock, and with other values for its secrets and for the passwords given to it. Then everything that can be seen from
outside is the same: output, answers, effects with their arguments, the record of effects, and how the run ends. There are
these exceptions, and no others are known:

1. The answers of `password.verify` and `secret.equals`, and the log-in. Whoever may ask can try whole guesses, so a secret
   has to be long and random. `random.bytes(32)` makes one.
2. The results of `hash`, `hmac` and `password.hash`. A short secret can be found from its hash by trying all of them.
3. Whether a secret is empty, whether a new password is too short or too long (14.2), and whether the key of `hmac` is empty.
4. Time, and which run reaches a limit of section 7: a longer secret fills a text, the memory or the budget sooner.
5. What a server or program that received one of these results does with it.

This is a statement that is tested and not proved. `conformance/fuzz.py --only secrets` runs random programs, compiled and
then changed, twice each and compares (section 10).

### 6.8 Hardening notes

The compiler records, per call site, one note for each automatic control: SQL holes bound, HTML
holes escaped, URL holes encoded, `print` and `log` of a secret redacted, untrusted holes in `print` that stand beside other text kept on one line, `respond` of a non-`html()` expression escaped,
dynamic file path confined, untrusted `exec` arguments passed as argv. Notes go to stdout and into the verdict.

`expect` is no automatic control but the word of the author, so the verdict lists every use separately: `accepted` has the
`line` and the `pattern`, and the `module` in a program with several. Whoever reviews a program finds there all places where
it vouches for text from outside. The list is missing if there are none.

### 6.9 Contracts

```
function  = "fn" IDENT "(" ... ")" [ "->" type ] { contract } block ;
contract  = ( "requires" | "ensures" ) head ;
struct    = "struct" IDENT "{" ... "}" { "keeps" head } ;
stmt      = ...
          | "while" head { invariant } [ "decreases" head ] block
          | "for" IDENT [ "," IDENT ] "in" head { invariant } block
          | "check" expr [ ";" ] ;
invariant = "invariant" head ;
primary   = ...
          | ( "all" | "any" ) IDENT "in" expr ":" expr ;
```

```
fn withdraw(balance: Int, amount: Int) -> Int
    requires amount > 0 && amount <= balance
    ensures result == balance - amount
{
    return balance - amount
}
```

A function MAY have any number of them, in any order. Contracts need the types of section 11. `requires`, `ensures`, `invariant`,
`decreases`, `keeps`, `check`, `all`, `any`, `result` and `done` are names like others in every other place. `check` begins a statement of
its own only before something that begins an expression, and before `(` only if the module has no function of this name, before `-` and `[`
only if it has no variable of this name. `check x = 1` is an expression and an assignment, as without this rule.

- **Meaning.** A `requires` holds when the function is called. An `ensures` holds when it returns, and calls the returned value
  `result`; a function without a result has no `result` there (B002). In both, a parameter has the value that the caller gave,
  also if the body changed it. Names that a `match` in a contract binds belong to the contract. A parameter named `result` in a
  function with an `ensures` is B005.
- **Loops.** An `invariant` holds whenever the loop asks whether to go on: before the first round and after each one, also if there is no
  round. A `return` or `break` inside the loop does not ask; a `continue` ends the round, so the loop asks. In a `for`, an invariant can use `done`, the number of rounds that are over; if a
  variable has this name and an invariant uses it, that is B005. The names in the head of a `for` have no meaning there (B002). `decreases`
  is an Int (B040). It is calculated when a round begins, and MUST be at least 0 and less than in the round before. A `for` always ends and
  has none (B001).
- **`check`** holds where it stands. `check false` says that nothing leads here.
- **Lists.** `all x in l: c` is `true` if `c` holds for every item, and `any x in l: c` if it holds for one at least. Both are expressions like
  others and can stand anywhere. The items are looked at in order, up to the first one that decides. `c` goes on as far as it can. `x` exists
  only in `c` and MUST NOT be the name of a variable there (B005). The compiler makes a loop of it, with the fuel and the labels of a
  loop: `c` with the label S is B036 and R038.
- **Structs.** What follows `keeps` is a condition about the fields, which are its variables. It holds for every value of the struct: the
  machine checks it where a literal or `with` makes one, after all fields have their values, and for every value inside what
  `json.parse`, `json.read` and `db.query[...]` give, or a route with `json` (14.16) and a tool (14.17) take. What stands inside a value is checked before the value itself. A value that breaks it is R043 where the program makes it or the database holds it. In
  JSON it ends like a value of the wrong form: `none` for `json.read`, R040 for `json.parse`, 400 for a route, and `isError` for a tool. A calculation in the condition that
  fails, such as an overflow, stops the program with its own code, also in `json.read`. The line that is told (2.3) is that of the value, and
  not that of the struct.
- **A contract only looks.** It is a Bool (B040) made of operators, literals, `match`, struct fields and calls of functions
  whose result depends on their arguments alone (the forms of 11.6 to 11.8 included): `len`, `str`, `int`, `push`, `map`, `put`, `keys`,
  `hash`, `hmac`, `id.parse`, `json`, `json.parse`, `json.read`, `json.schema`, the functions of 14.8, those of 14.9 without `time.now` and
  `time.monotonic`, `upload.name`, `upload.size`, `upload.kind`, `upload.text`, and functions of the program that call nothing else. Anything else, and a
  contract that needs the function it belongs to, also by way of others, is B044. So is a promise of a struct that needs a value of the same
  struct to be made.
- **The machine checks.** The compiler puts the built-in `fn.requires` at the beginning of the function, for each `requires` in
  order, and `fn.ensures` before every return, for each `ensures` in order, and for all others where they have to hold. So they are checked
  for every call, from every module, by a route, a guard or a test, and also if they are proved. Nothing switches this off. A false `requires`
  is R042 before any of the body runs, and a false `ensures` is R043 before the caller gets the result. For values from JSON and the
  database, and for promises that call functions of another module, the compiler adds functions whose names begin with `keeps_`. The messages are fixed texts.
  The checks consume fuel like all instructions. Both built-ins take one Bool (else R004), give `none`, and appear in artifacts
  of version 8 and later. No source can call them, because `fn` is a keyword.
- **Labels.** A contract changes no label: text that passed a `requires` is as untrusted as before. A condition with the label S is
  B036 and R038, because whether the program goes on would tell something about the secret (6.7).
- **Size.** All `ensures` of a program, counted once for every return of their function, and all promises of structs, counted once for every
  place that makes a value, have at most 1,000,000 parts together (B001).

**What is proved.** The compiler tries to show that a contract cannot fail. It follows each function along its paths, with unknown
values for parameters and for everything from outside. It understands sums, differences, comparisons, booleans, the lengths of texts,
lists and maps, struct fields, Options, promises of structs, and calls of functions with contracts, whose `requires` it asks for and whose
`ensures` it then relies on. Products are multiplied out, and are as large as the limits of their factors allow. Division is understood
if the divisor is constant or above zero. Texts are compared with those in the source, and not looked into. Which variant an enum has is
unknown, so every arm may run.

- A loop forgets the values of the variables that it changes. Known again are its invariants, and how far each number and each length has
  moved after `n` rounds, if one round moves it by an amount within known limits. For `while a < b` it is also tried whether `a <= b` holds
  throughout, and the same for the other comparisons. Afterwards the end of the condition is known, or that `done` is the length of the list.
  A `continue` is the end of a round. Whoever leaves by a `break` knows none of what follows from the end of a loop, only what is known at
  the `break`.
- What `all` says is known for each item that the program or another contract reads, for a slice, for the list in another order, and with
  `push` for one more item. To show it, any item is taken of which nothing is known but what other statements say about all items. What
  needs one step after the other through a list, such as that the first of many sorted items is at most the last, is not found.
- An item of `[value for x in list]` is the value for some item of the other list, and for the one at the same position if there is no
  `if`.

- `requires` is *proved* if it holds at every call in the program. If the server or the runtime calls the function, or nobody
  does, it is not. Of a function that a `keeps` calls the same is true, if values of the struct come from a request, a tool, JSON or the
  database. `ensures` is proved if it holds at every return.
- A contract that calls functions of the program is only proved if none of them can stop the program, also by way of others: in a calculation,
  with a contract of its own, or because a built-in refuses a value, as `int` does with a text. The limits of section 8 and the fuel do not count.
- What is proved relies on the runtime: behind a check, the check has passed. It is a statement about the program and not
  about the compiler, the runtime or the computer, and no check is left out because of it.
- A call that breaks a `requires` whenever it is reached, a function that breaks an `ensures` at every return, and any other contract that
  never holds where the program gets to it are B043, except `check false`.
- The search is bounded by counted steps and never by time, so that the same source always gives the same answer. What it does
  not reach is *checked at run time*.

The verdict has `contracts` if there are any: `line`, `function`, `kind`, `proved`, and `module` in a program with several.

### 6.10 Statements and tables

`doom check` tries every statement of a program on its tables before anybody runs it, in an empty database in memory that has the limits of
section 8. Nothing of the program runs. The tables are, on top of those of `--db FILE` if it is given:

1. what the migrations (14.12) make, one after the other;
2. what the other `CREATE` and `ALTER TABLE ... ADD` statements make, in whatever order works.

A statement that is certain to fail is B046, with the line inside of the text and, for a misspelt name, the one that was meant:

- one that the database would refuse: an unknown table, column or function, no SQL, more than one statement, or anything that section 8 forbids;
- one that the machine refuses: a statement that writes in `db.query`, a `?` or `:name` instead of a hole, `VACUUM`, and a use of a virtual table for which the
  engine needs a PRAGMA, such as rows of FTS5;
- a typed query (11.5) with another number of columns than fields;
- a field that can never hold what the table keeps: `Int` or `Bool` for a column with the affinity TEXT or REAL, and `Id` for REAL.

What only can fail is a *note*, which refuses nothing: a column that can be NULL and a field that is no Option, if a statement of the program
leaves the column out, sets it to NULL, adds it to rows that are there, or joins with `LEFT`, `RIGHT` or `FULL`; `sum`, `min`, `max` or `avg` without a
`GROUP BY` for such a field; a field with text for a column with numbers; and a migration that adds a `NOT NULL` column without a `DEFAULT`.

- **No false alarm.** If a statement outside of a migration takes something away or renames it, if a table is made in two ways, or if there are
  no tables at all, nothing is refused, and a note says that the statements were not checked. All statements together may cost 600,000 units
  of fuel (section 8), reading them included, and none is begun after 1.5 seconds; beyond that the same holds. For `doom deploy` only the fuel counts, and what
  could not be tried is J012.
- `doom build` and `doom pack` show B046 as a warning and write their file, because the machine refuses the statement as well, and the
  database of a server can have other tables. `doom deploy` tries all of them on the tables of the server (13.5).
- In `--json` notes are in `notes`, and B046 of a build in `warnings`. `doom lsp` and `doom mcp` show both. An implementation without a database, such as
  the compiler for a browser, leaves all of this out.

Acceptance: `conformance/data.json`.

## 7. Bytecode

A function is `{ "params": n, "nlocals": m, "code": [[op, a, b], ...] }` with params in locals
`0..n-1`. Unused operands are 0. The machine has an operand stack per call.

| Op | a | b | Pops | Pushes | Semantics |
| --- | --- | --- | --- | --- | --- |
| CONST | const index | | 0 | 1 | push constant with label {}; a list constant becomes a list of clean strings |
| LOAD | local | | 0 | 1 | R005 if unset |
| STORE | local | | 1 | 0 | |
| POP | | | 1 | 0 | |
| ADD | | | 2 | 1 | Int+Int checked; Str+Str concatenation (result is plain Str; R012 over the size limit); else R004 |
| SUB MUL | | | 2 | 1 | Int only (R004), checked (R001) |
| DIV MOD | | | 2 | 1 | Int only; zero divisor R003; floor division `q = floor(x / y)`, `r = x - q*y`; a `q` out of range is R001 for DIV, and `r` always fits |
| EQ NE | | | 2 | 1 | structural equality; values of different types are unequal; Str and Html compare as strings; Bool and Int are different types |
| LT LE GT GE | | | 2 | 1 | Int only (R004) |
| NOT | | | 1 | 1 | Bool only (R004) |
| NEG | | | 1 | 1 | Int only (R004), checked (R001) |
| JMP | target | | 0 | 0 | |
| JMPF | target | | 1 | 0 | Bool only (R004), without S (R038); jump if false |
| CALL | function name | argc | argc | 1 | R011 beyond depth 200 |
| CALLB | built-in name | argc | argc | 1 | section 8 |
| RET | | | 1 | 0 | return top of stack |
| MKLIST | n | | n | 1 | list with label {} |
| INDEX | | | 2 | 1 | list and Int (R004); bounds R002; result label = element ∪ list ∪ index labels |
| CONCAT | n | | n | 1 | join text forms; label = join of deep labels; R012 over the size limit |

- Result labels: arithmetic, NOT and NEG join the operands' own labels; comparisons join their deep labels. S is dropped if
  one side is the text `""` with the label {}. Arithmetic on numbers with S, and an index or key with S, are R038 (6.7).
- `&&` and `||` short-circuit and are compiled with JMPF; `a || b` is `!a` then JMPF.
- Every function body ends with `CONST none; RET`. A statement expression is followed by POP.
- Each executed instruction consumes one unit of fuel (R010 at zero).

Limits: Int range −2^63 to 2^63−1; call depth 200; strings 1,000,000 scalar values; lists 100,000 elements; default fuel
2,000,000 for `main`, and again for each request to a server; operand stack 1,024; locals 4,096 per function, and 1,000 names of variables in its source (B001). Lists nest at
most 200 deep, one `==` compares at most 10,000,000 elements, and the values of a run hold at most 512 MiB of memory; going
over any of these is R012. Text forms are bounded by the string limit even where no Str is produced (`print`, `respond`,
`hash`, `fs.write`).

## 8. Built-ins

Source arity is what authors write. Runtime arity is the `argc` of CALLB.

| Built-in | Src | Run | Capability | Static rule and result label | Runtime behaviour |
| --- | --- | --- | --- | --- | --- |
| `input(name)` | 1 | 1 | | {U}, or {U, S} if named like a secret (6.5) | Str from `--input`; missing input is `""`; label likewise |
| `secret(name)` | 1 | 1 | `secrets` | plain literal (B020) listed in manifest (B011); {S} | name in manifest (R020); provisioned (R050); label {S} |
| `print(x)` | 1 | 1 | | note if S; {} | write redacted text form and newline to stdout; what is from outside stays on its line, see below |
| `respond(x)` | 1 | 1 | | S is B030; {} | deep S is R030; Html written raw, anything else as escaped text; newline |
| `html(t)` | 1 | 2 | | 6.3; join of the holes' labels ∩ {U} | parts deep label MUST be {} (R031); a value with deep S is R030; Html values inserted raw, others escaped; result Html with the joined deep labels of the values |
| `expect(x, p)` | 2 | 2 | | `p` plain literal (B020), valid pattern (B021); label of x with *checked* (6.5) in place of U; S is B036 | `p` deep label {} (R031); x Str (R004), at most 4,096 long and fully matching `p`, else R040; result plain Str, label likewise |
| `hash(x)` | 1 | 1 | | {U, S} is B034 (6.5); {} | deep {U, S} is R036; lowercase hex SHA-256 of the UTF-8 text form; label {} |
| `len(x)` | 1 | 1 | | label ∩ {S} | Str or List (R004); count of scalar values or elements; label = deep ∩ {S} |
| `str(x)` | 1 | 1 | | label of x | text form; deep label |
| `int(x)` | 1 | 1 | | label minus U and *checked* | Int returned unchanged; Str matching `-?[0-9]{1,19}` parsed (range R001), label minus U; other Str R040; other types R004 |
| `push(l, x)` | 2 | 2 | | join | List (R004); new list with x appended, keeping the list's own label (R012 at the limit) |
| `db.query(t)` | 1 | 2 | `db` | 6.3; {U} | below; result label {U} |
| `db.exec(t)` | 1 | 2 | `db` | 6.3; {} | below; result Int row count, label {} |
| `fs.read(p)` | 1 | 1 | `fs.read` | S is B030; literal path B011; note if dynamic; {U} | below; contents as Str, label {U} |
| `fs.write(p, d)` | 2 | 2 | `fs.write` | S in either is B030; literal path B011; {} | below; writes text form of d |
| `exec(prog, args)` | 2 | 2 | `exec` | `prog` plain literal (B020) in manifest (B011); S in args B030; {U} | below; stdout as Str, label {U} |
| `net.send(host, d)` | 2 | 2 | `net` | S in either B030; U in host B031; literal host B011; {U} | below |

A built-in called with the wrong argument types is R004. Capability checks happen before any effect. Section 11.5 adds the
built-ins for maps and typed queries, and section 14 the standard library.

**Labels of Html.** Escaping makes untrusted text safe as markup, not trusted. Html keeps U so that `"" + html(...)` cannot
launder untrusted text into SQL, a program name or a network destination.

**Lines of `print`.** A line break in a value from outside could begin a line that looks as if the program had written it. So a text that is
joined from parts remembers which of them have the label U or *checked* and hold a character that ends a line or controls a terminal: U+0000 to U+001F without the
tab, U+007F to U+009F, U+2028 and U+2029. For each such part, `print` looks at the line on which it begins and the one on which it
ends, and only a LF outside of these parts ends one there. If anything but spaces and tabs stands beside the part, these characters in it are
written as `\n`, `\r` or `\u{1b}`, with the audit event `escaped`. Otherwise the part is written as it is. LF and CR LF at the end of a part that ends
its line stay too, and so does a CR there if no space or tab follows.

- It is the runtime that remembers this, so it holds for every way to join texts: templates, `+`, `str` and `print` of a list with its brackets,
  and the functions of 14.8, which keep it for what they cut out, replace and join. It also holds for artifacts that were built before this rule. Fields,
  lists, maps and calls hand on the same text.
- A text of one origin says so by its label. So `print(x)` and `print("Contents:\n{x}")` write the line breaks of x.
- Where a text leaves the runtime, this is forgotten: a text that comes from a database, a file, another server or JSON, and `str` of Html or Json, is from outside
  as a whole. Html in a text counts in this way too. The rule does not concern `print` of Html or Json by itself, or `respond`.
- It says who wrote a line and not what a value says: a value alone on its line can say anything, and one that has `\n` as two characters looks like one with a
  line break. For records there is `log` (14.5), and for lines of a file `text.line` (14.8).

**Patterns.** The `expect` pattern language is: literal characters, bracket classes with ranges, `+ * ?`, plain
groups, `|`, and `^` and `$` at the outer ends of the pattern. A backslash escapes one of `\ . ^ $ | ( ) [ ] { } * + ? -`.
Everything else is B021: `\d` and similar, counted, lazy and possessive repeats, group options, look-around,
back-references. A pattern outside the language in an artifact is R040. Matching MUST take linear time.

A pattern has to say which characters it allows, because text that passed it counts as checked. So `.`, a class that begins
with `^`, and a range that holds anything but letters and digits, such as `[ -~]` or `[A-z]`, are outside the language too.
Other characters are written one by one: `[a-zA-Z0-9 .,!-]+`. All ranges of a pattern together hold at most 1,048,576
characters.

**Database.** One SQLite connection per run, opened on first use. The template's deep label MUST be {} (R031). Parameters:
Str binds as text, Int and Bool as integer, anything else R004; a parameter with deep S is R030. The template MUST contain
exactly one statement; trailing statements MUST be rejected, not ignored (R050). Any engine error is R050. Before its first
change a program switches a database file to a write-ahead log, so that whoever reads it, such as a copy (2.15), stops no change. `-wal` and `-shm` beside it
are gone when the last program has ended, if nobody killed it. A statement waits up to 5 seconds for another program in a server that serves, and else up to 2 minutes. Outside of a request a change of `db.exec` stays,
also if the program is stopped later. `db.exec` returns 0 for a statement that changes no rows. `db.query` MUST reject a statement that writes (R050).
The `db` capability covers one database: `ATTACH`, `DETACH`, `VACUUM`, `PRAGMA`, explicit transactions and extension loading
are R050, and so is a table of the runtime (14.12). While a request is answered the runtime opens a transaction of its own (14.3).

**Changes of `main`.** To write each change of a database file to the disk by itself takes milliseconds. So the runtime MAY gather changes of rows that `main`
makes one after the other, and keep them together. It MUST keep all of them before anybody outside can notice what `main` does next: before `print`, `respond`, `log`, a
file, a request, a program, a mail or an account, and at the end of `main`, also if it is stopped. A statement that changes tables, and every statement of a database with a
`DEFERRABLE` reference, is kept by itself. A crash can therefore only lose the last changes, as if the program had ended before them, and the same holds if the
engine undoes a transaction by itself, as with `OR ROLLBACK` or when the fuel ends within a statement. After 100 milliseconds the runtime keeps what it has and lets other programs in.

**What the engine costs.** Every 100 steps of the SQLite
engine consume one unit of fuel (R010). **Reading a statement costs fuel too**, before the engine begins and also if it fails. Its size is counted in words, where
each name of a table, a view or a part behind `WITH` counts as all the words that made it, so that views of views are as large as they are. For a change, each trigger
and each table with a reference that it can reach counts once. 256 words cost nothing,
the others one unit for 32, and each beyond 1,024 one more. A statement that is kept ready, which are up to 64 with at most 4,096 bytes that begin with
`SELECT`, `INSERT`, `UPDATE`, `DELETE` or `WITH`, is not read again and pays a 64th of this. After a change of the tables they are read again, for the same price. A
statement that changes the tables costs 50 units more. One whose names stand for more than 50,000 words, or 200,000 for what a change sets off or for a new name of a table or column, is R050. `db.query` returns at most 100,000 rows as a list of lists: INTEGER becomes Int,
NULL becomes `""`, TEXT becomes Str; REAL and BLOB columns are R004. Every cell, row and the result carry {U}.

**Files.** The path MUST be a Str without deep S (R030), and on some routes it needs who is signed in and must be spelled as on
the disk (6.5). It is
normalised as in 6.2 and matched to a granted root, else R021. If several roots cover it, the widest counts. Each granted
directory is opened once and kept open, and the file is opened *from that directory* by a call that refuses to leave it
(R021), so that no other process can swap a file for a link in between. A link to an absolute path and a link into another
granted root are refused too. Whether it is a regular file is asked of the open file. `fs.write` empties the file only after
that. `fs.read` decodes UTF-8 (invalid bytes replaced) and dooms with R012 above the string limit. Other I/O errors are
R050.

**Programs.** `prog` deep label MUST be {} (R031) and be listed in the manifest (R020). `args` is a list; each element's
text form is one argument; deep S is R030; an element with deep U whose text begins with `-` is R033, and any with deep U is
R031 if the program runs text as code (6.5). The program runs without a shell, with environment `PATH=/usr/bin:/bin` only,
no stdin, and a 5 second timeout. Failure to start or timeout is R050. The exit status is ignored in Part A.

**Network.** Host deep U is R032. Host MUST be a Str listed in the manifest (R020). Data with deep
S is R030. In Part A the send is simulated: it is audited and returns `"ok"` with label {U}.

**Audit events.** One JSON object per effect with an `event` field: `secret.read`, `redacted`, `escaped`, `db.query`,
`db.exec`, `fs.read`, `fs.write`, `exec`, `net.send`, those of section 14, and `doomed` with a `reason`. Secret values MUST
NOT appear in audit events.

What nothing can undo is on record before it happens: with an audit, the runtime writes all events so far, in their order, before it sends a request
to another server, starts a program or hands over mail. If they cannot be written it does not happen (R050). All other events are kept until the request,
the job or the program ends. "Written" means handed to the system, so the record survives the end of the process but not that of the computer. After a
process was killed:

- an `http.send`, `exec`, `mail.send` or `mail.share` that is missing did not happen. One that is there may have happened or not;
- the changes to the database of a request or job that did not end are gone, although its `db.exec` may be on record. An end is `http.request`,
  `job.ended` or `job.doomed`. In the moment between the storing of the changes and this event, they are stored without a record of it;
- a file that such a request wrote stays as it is, and its `fs.write` may be missing.

## 9. Artifact, seal and judge

### 9.1 Container

A `.doomed` file is a UTF-8 JSON object:

```
{ "body": { "magic": "DOOMED", "version": 1, "module": "<name>",
            "manifest": { "<capability>": ["<param>", ...], ... },
            "consts": [ ... ],
            "functions": { "<name>": { "params": n, "nlocals": m, "code": [[op, a, b], ...] } },
            "verdict": { "compiler": "...", "source": "<file name>", "source_sha256": "<hex>",
                         "checks": ["..."], "hardening": [ { "line": n, "note": "..." } ],
                         "lines": { "files": ["src/main.doom"], "functions": [ [n, line, n, step, ...] ] } } },
  "seal": "<hex sha-256 of canonical(body)>",
  "signature": "<hex>",           // optional, 9.3
  "signatures": [ ... ]           // optional, section 13
}
```

Manifest parameter lists are sorted and de-duplicated. Constants are `null`, booleans, integers
in range, strings, or lists of strings.

`version` is 1, or 2 if the code calls a built-in of section 11.5, or 3 if the program has more than one module (section 12.3), or 4 if it uses
anything of section 14: a built-in, a route, a log-in, or a URL in `html` that contains a value, or 5 if it uses an `Id` (14.7), or 6 if it uses
`secret.equals` (6.7), or 7 if it uses a function of 14.8, or 8 if a function has a contract (6.9), or 9 if it uses `file` (14.3),
`http.try_get`, `http.try_post`, `json.read` or `text.decimal`, or 10 if it has a route with `upload` (14.3) or a job (14.3), a live route
(14.15) or uses `upload.*` (14.10), `time.text`, `time.day`, `time.parse`, `time.parts`, `time.of`, `time.format`, `time.add_months` (14.9),
`text.repeat`, `text.pad`, `text.pad_end`, `text.count`, `text.lines`, `text.line`, `list.sum`, `list.min`, `list.max`, `list.unique`, `list.index`, `list.join` (14.8), `fs.exists`,
`fs.list`, `fs.lines` or `fs.append` (14.11), `text.url` (14.8) or `html.choice` (6.4), or has a migration (14.12), or uses mail, accounts or
`fresh` (14.13, 14.14), or has a route with `json` (14.16) or `aside` (14.3) or tools (14.17), declares `net.header` (14.4), or uses `json.answer` (14.3),
`json.schema`, `Json` in a struct that `json` writes (14.1), `personal.share` or `personal.refuse` (14.18). A runtime refuses versions it does
not know (J007) instead of meeting an instruction it does not know. Versions 4 to 10 have the form of 12.3 also for a program with one module,
and `routes` and `login` (14.3) if there are any, and version 10 also `jobs` (14.3), `migrations` (14.12) and `tools` (14.17).

**The table of lines.** `lines` in the verdict says where the instructions stand in the source, for the messages of 2.3 and nothing else. `files` has a
file for each module and `functions` a list for each function, both in the order of 12.3: by module and then by name. Such a list has pairs: how many
instructions stand on a line, and how far this line is from the one before, which is 0 at the start. A list that begins with the single number 0 belongs to
a function that the compiler made for a part of the function that calls it; it may have no pairs. The table is optional. The counts are positive, no step is 0, and a line is between 1 and 2^32−1. A compiler gives a line to every instruction, and what is
behind the last pair counts to its line. A file is a relative path with `/`, of at most 300 bytes, that
ends in `.doom` and has only letters, digits, blanks and `._-+,()&'@`, and no part that is empty, `.` or `..`; a compiler that has no such path writes the
name of the file, or that of the module. The verdict is part of what is sealed and signed, and older runtimes run such an artifact. A forged table can
name a wrong line, and nothing else.

### 9.2 Canonical form

`canonical(body)` is the JSON serialisation with:

- object keys sorted by code point, no whitespace, separators `,` and `:`;
- integers in decimal; `true`, `false`, `null` in lower case;
- in strings: `"` and `\` escaped with a backslash; newline, carriage return, tab, backspace and form
  feed as `\n \r \t \b \f`; other characters below U+0020 as `\u00xx`; U+0020 to U+007E written
  as is; U+007F and every character above it as `\uxxxx` with lowercase hex digits, using UTF-16
  surrogate pairs above U+FFFF.

This equals Python's `json.dumps(body, sort_keys=True, separators=(",", ":"))`. An artifact built
by one conforming implementation MUST judge and run on another.

### 9.3 Seal and signature

`seal` is lowercase hex SHA-256 of `canonical(body)`. In Part A, `signature` is lowercase hex
HMAC-SHA-256 of `canonical(body)` under the bytes of `DOOM_BUILD_KEY`. An unkeyed seal detects
accidental change only; integrity against an attacker requires `--require-signature`. In Part B an
HMAC counts only as long as no Ed25519 key is trusted (section 13).

### 9.4 Judge

The judge MUST perform these checks, in order, and reject on the first failure:

1. The file is a JSON object with an object `body` (J001). Duplicate object keys, numbers other than 64-bit integers,
   invalid Unicode and files over 64 MiB are J001.
2. `seal` equals the recomputed seal (J002).
3. If `--require-signature`: a key is configured and a signature is present (J003). If a
   signature is checked (required, or present with a key configured), it MUST match in constant time (J003).
   If Ed25519 keys are trusted, section 13 applies as well (J003).
4. `magic` and `version` are supported (J007).
5. `module`, `manifest`, `consts`, `functions`, or the parts of versions 3 to 10, have the shapes in 9.1 and 12.3 (J001);
   capability names are known, and constants are in range and within the string and list limits (J004). Routes and jobs are
   checked as in 14.3.
6. `main` exists with 0 params (J001).
7. For each function: `code` is non-empty; `0 <= params <= nlocals <= 4096`; every instruction is
   a 3-element list with a known opcode (J004). Operand rules (J004):
   - CALL: `a` names an existing function whose `params` equals `b`; a function of another module is public.
   - CALLB: `a` is a built-in whose runtime arity equals `b`; its capability, if any, is a key of the manifest of the module
     that contains the instruction (J006). A
     built-in that is newer than the version of the artifact is J004.
   - CONST: `a` indexes `consts`. LOAD, STORE: `a < nlocals`. JMP, JMPF: `a < len(code)`.
   - MKLIST, CONCAT: `0 <= a <= 100000`. All other integer operands are non-negative.
8. Stack-height dataflow from instruction 0 at height 0 (J005): the height before an instruction
   is at least its pop count; RET requires height exactly 1; height never exceeds 1,024; every
   successor index is inside the function; an instruction reached twice has the same height both times.
9. The program has none of the flaws of 6.5 that show in an artifact (J009).
10. `lines` in the verdict, if it is there, has the form of 9.1 (J001).

The judge does not prove G2 to G6 statically. The runtime labels do.

## 10. Conformance for Part A

`python3 conformance/run.py --doom "<command>" --check-codes` MUST pass every case. In addition
an implementation MUST have tests for these artifact attacks (see `reference/run_tests.py`):

- an edited artifact fails with J002;
- re-sealed artifacts with an ungranted built-in (J006), a jump out of range (J004), a stack
  underflow (J005), an unknown opcode (J004) and a local out of range (J004) are rejected;
- a hand-written, re-sealed artifact that concatenates `input` into a `db.query` template passes
  the judge and is doomed with R031;
- with `--require-signature`: unsigned and re-sealed artifacts fail with J003, and a correctly signed one passes.

`conformance/strict.json` holds cases for rules the reference predates; run them with `--cases conformance/strict.json`. The reference also
predates the lines of `print` (section 8): it writes every line break as it is, and neither the shared cases nor the random programs give it one from outside.
`conformance/interop.py` checks that two implementations judge and run each other's artifacts. `conformance/patterns.py`
compares `expect` with the regular expressions of Python on random patterns and texts.

An implementation with static types (section 11) runs both case files with `--typed`, and `interop.py` with `--typed-b`.
This applies `conformance/typed.json`: annotations where Part A had none, and B040 where a run used to end in R004. It also
runs `conformance/types.json`, the cases for section 11. An implementation with modules (section 12) runs
`conformance/modules.json` and `conformance/dependencies.json`, one with Ed25519 signatures (section 13) runs `conformance/signing.json`, and one with the
standard library (section 14) runs `conformance/library.json`, `conformance/flaws.json`, `conformance/lines.json`, `conformance/records.json`,
`conformance/secrets.json`, `conformance/text.json`, `conformance/live.json`, `conformance/library2.json`, `conformance/time.json`, `conformance/uploads.json`,
`conformance/outside.json`, `conformance/contracts.json`, `conformance/contracts2.json`, `conformance/server.json`, `conformance/files.json`, `conformance/people.json`, `conformance/people2.json`, `conformance/joined.json`, `conformance/everyday.json`, `conformance/noticed.json` and `conformance/connected.json`. One that deploys (13.5) runs `conformance/deploy.json`.
Accounts and e-mail (14.13, 14.14) have `conformance/accounts.json`, with a mail server of their own on this computer.
The short forms of section 11 have `conformance/syntax.json`, and `conformance/forms.json` with what 6.4, 12.1 and 14.8 say about attributes, passing
on and addresses.

`conformance/fuzz.py` attacks an implementation with random programs: compiled programs that were changed and sealed again,
source code, web requests and responses, Part A programs that the reference compiled, and programs that hold secrets, which
it runs twice with other secrets to test the claim of 6.7. All parts but the third are Rust tests of this implementation. They say what must never happen, for example that a panic, R099, a secret in any output, or markup
from outside in a page would be a failure.

`conformance/weaken.py` asks whether the tests would notice a check that is gone. It finds the checks of the trusted part and the rules about labels
and routes, takes them away one by one in a copy, and runs the tests that reach them. It works on this implementation only.

### 10.1 Known differences in the reference

The reference predates parts of this document. A conforming implementation follows this document:

- the reference prints no diagnostic codes;
- it accepts non-ASCII letters in identifiers;
- it converts REAL and BLOB columns to text instead of dooming with R004;
- its `expect` uses a backtracking engine that accepts constructs outside the Part A subset, also `.` and `[^a]`, and the
  text has no label afterwards (6.5);
- its compiler name in the verdict is `doom-reference/1`; use `doom/<version>`;
- it labels the result of `html` {}, so escaped untrusted text can choose a network destination;
- its `db` capability allows `ATTACH`, `VACUUM INTO`, `PRAGMA` and open transactions, so a program with `db` alone can
  create and read other database files;
- it has no limit on list nesting, on text forms (of shared lists, or after escaping), on total memory or on the work of
  one SQL statement;
- it accepts file roots outside `--root`, control characters in source and duplicate keys in artifacts;
- it knows nothing of 6.7: a secret may decide there, and it hides whether a secret is empty and how many items a list of
  secrets has;
- it escapes every hole of `html` in the same way (6.4), knows none of the flaws of 6.5, and checks a path before it opens
  it.

# Part B: language extensions

Part B changes MUST NOT weaken any guarantee in 1.1. Every Part A conformance case MUST keep
passing, except that programs with Part B type errors may now be refused at build time (B040)
instead of doomed at run time (R004); `conformance/typed.json` lists
them.

## 11. Static types

Types: `Int`, `Bool`, `Str`, `Id` (14.7), `Html`, `Json` (14.1), `Upload` (14.10), `Unit`, `List[T]`, `Map[T]` (string keys), `Option[T]`, and
named `struct` and `enum` types. Every type error is B040. The runtime keeps its dynamic checks (R004) because the judge does not
type-check bytecode.

```
struct User { id: Int, name: Str }

fn find(name: Str) -> List[User] {
    return db.query[User]("SELECT id, name FROM users WHERE name = '{name}'")
}
```

### 11.1 Grammar

Section 4 with these changes. New keywords: `struct match for in with some none`. New punctuation: `:`, `->`, `=>`, `??`.

```
program  = "module" IDENT { needs } { const | struct | enum | function } ;
const    = [ "pub" ] "const" IDENT "=" ( literal | "[" literal { "," literal } [ "," ] "]" ) [ ";" ] ;
literal  = [ "-" ] INT | "true" | "false" | PLAIN ;
struct   = "struct" IDENT "{" [ param { "," param } [ "," ] ] "}" ;      (* 6.9 adds keeps *)
enum     = [ "pub" ] "enum" NAME "{" variant { "," variant } [ "," ] "}" ;
variant  = NAME [ "(" type { "," type } [ "," ] ")" ] ;       (* NAME is an IDENT with a capital letter first *)
param    = IDENT ":" type ;
type     = IDENT [ "[" type "]" ] ;
function = "fn" IDENT "(" [ param { "," param } [ "," ] ] ")" [ "->" type ] block ;
stmt     = ...
         | "for" visit head block
         | "match" head "{" arms "}"              (* an arm is an expression or a block *)
         | "let" IDENT "=" expr "else" block [ ";" ]
         | ( "break" | "continue" ) [ ";" ] ;     (* the last statement of a block, inside of a loop *)
visit    = IDENT [ "," IDENT ] "in" ;
expr     = or [ "??" expr ] ;
unary    = ( "-" | "!" ) unary | primary { "[" expr "]" | "." IDENT | "with" fields } ;
primary  = ...
         | "some" "(" expr ")" | "none"
         | IDENT fields                           (* struct literal; not directly in a head *)
         | "db" "." "query" "[" type "]" "(" [ args ] ")"
         | "match" head "{" arms "}"              (* an arm is an expression *)
         | "if" head "{" expr "}" "else" "{" expr "}"
         | "[" expr "for" visit expr [ "if" expr ] "]"
         | [ IDENT "." ] NAME "." IDENT [ "(" args ")" ] ;    (* 11.8 *)
fields   = "{" [ IDENT ":" expr { "," IDENT ":" expr } [ "," ] ] "}" ;
arms     = "some" "(" IDENT ")" "=>" arm and "none" "=>" arm, in either order
         | { NAME [ "(" IDENT { "," IDENT } [ "," ] ")" ] "=>" arm } ;
head     = expr ;
```

- A `match` on an Option has exactly one `some` arm and one `none` arm, and no `match` has an arm for everything else (B001).
  A comma follows an arm that is an expression, unless it is last.
- An `if` where a statement begins is the statement of section 4. In a `let ... else`, the token before `else` MUST NOT be `}`
  (B001), so that nobody takes it for the `else` of an `if`.
- In the head of `if`, `while`, `for` and `match`, `Name {` starts the block. Write a struct literal there in parentheses.
- `with` has at least one field. Only a variable can be assigned; `u.name = x` and `l[0] = x` are B001.

### 11.2 Types

- Function parameters and results MUST be annotated; `-> Unit` may be omitted, and `Unit` appears nowhere else. `main`
  returns nothing (B004). Every path through a function with a result returns one; a loop does not count as returning.
- The types of locals are inferred, each function on its own. `let` may re-declare a variable with another type; assignment
  keeps the type. A variable with different types on two paths cannot be used after they meet, and a loop body leaves the
  type of every variable as it was. An operation that needs to know a type before the program has fixed it is an error:
  write a function with a result type for an empty list or `none` that is used first.
- There is no implicit conversion and no subtyping, except that `Html` and `Json` are accepted where `Str` is read: `len`,
  `==`, interpolation and SQL values. `+` does not join them; a template joins Html. A hole of `html` between tags also takes a
  `List[Html]`, which stands for its items one after the other. In an attribute, and as a list in another list, it is B040.
- No null. Absence is `Option[T]`: `some(x)`, `none`, `match`, `??` and `let ... else`. Indexing a `Map` returns `Option[T]`.
- Structs are immutable. A literal gives every field once, in any order; values are evaluated in the order written. `u.name`
  reads; `u with { name: n }` copies with a change. A struct may contain itself only through `Option`, `List` or `Map`.
- Generics exist only on built-in containers and built-ins. Functions are still not values.
- *Text form* (section 5) exists for Int, Bool, Str, Id, Html, Json and lists of these. `print`, `respond`, `str`, `hash`,
  interpolation, `exec` arguments, and the data of `fs.write`, `fs.append` and `net.send` need it. Unit, structs, maps, options and
  uploads have none.
- `==` compares two values of one type that hold no `Upload`, or any two values that have a text form. Section 7 gives the result, so `1 == "1"`
  is false.
- *Mixed.* A list literal whose items have different types, all with a text form, is a list of mixed items; the cells of an
  untyped `db.query` are mixed too. The type cannot be written. A mixed value has a text form, a length and an `==`, can be
  a SQL value, and is converted by `int` and `str`. Nothing else accepts it.

### 11.3 Loops and scope

- `for x in list { }` visits a list; `for k, v in map { }` visits a map in key order (by Unicode scalar value). The value is
  evaluated once, so changing the variable it came from does not change the loop.
- Names bound by `for`, by `some(x)` and by the arm of a variant exist only in the body or arm, and MUST NOT be the name of a
  variable defined there (B005).
- `break` leaves the innermost loop and `continue` begins its next round. Both count as leaving a block, like `return`. A
  variable that is made in the body is not defined after the loop, whatever leads out of it. A variable from before the loop
  has the label of every way that leads to the end of the loop or to its next round, and the same type on all of them.

### 11.4 Labels

Labels remain inferred and are orthogonal to types. Static rules: a struct literal, `with`, `some`, `put` and a `match`
value join the labels of their parts; a field, a loop name, a pattern name and `keys` have the label of the value they come
from; a typed query is {U}. At run time each field, element, key and map value carries its own label. A hole with fields has the
label of the last field. Every finding about a hole names the line of the hole, also in a long string.

### 11.5 Values and built-ins at run time

A struct is a list of its fields in declared order. `some(x)` is `[x]` and `none` is `[]`. `match`, `for`, `with` and field
access compile to the instructions of section 7. Maps and typed queries are new, and an artifact that uses them has version
2:

| Built-in | Src | Run | Capability | Static rule and result label | Runtime behaviour |
| --- | --- | --- | --- | --- | --- |
| `map()` | 0 | 0 | | {} | an empty map |
| `put(m, k, v)` | 3 | 3 | | join | new map with `k` set to `v`, keeping the map's own label; `m` a map and `k` a Str (R004). A key already present keeps its labels and gains those of `k` |
| `keys(m)` | 1 | 1 | | label of m | list of the keys in order, each with its labels |
| `db.query[S](t)` | 1 | 3 | `db` | as `db.query` | `db.query_typed`, below |

- Map: immutable; at most 100,000 entries, and nesting counts with lists (R012). `len` counts entries. INDEX on a map and a
  Str gives `[v]` or `[]`; its label joins those of the map, of the key, and of every key in the map, because presence and
  absence depend on them, but never *who* (6.5). A map has no text form (R004). EQ compares keys and values.
- `db.query_typed(sql, params, row)`: `row` is a list with one of `Int`, `Str`, `Id`, `Bool` for each field of S, followed
  by `?` if the field is an Option of it. Its deep label MUST be {} (R031), like that of the statement. It behaves as
  `db.query` and is audited as `db.query`; columns map to fields by position. A column count that differs, even without
  rows, a value of another type, a Bool that is not 0 or 1, an Id that is not a random UUID, and NULL in a field that is not
  an Option are R004. NULL is `none`. The name `db.query_typed` cannot be called from source (B003). A struct with no
  fields, or with a field of another type, is B040.

### 11.6 Short forms

Each of these stands for something longer, and has its types, labels, evaluation order and checks:

| Written | Stands for |
| --- | --- |
| `a ?? b` | `match a { some(x) => x, none => b }`. `b` runs only for `none`. Right-associative, and weaker than `\|\|` |
| `let x = a else { ... }` | a `match` whose `none` arm is the block, and whose `some` arm is the rest of the function. Every path through the block MUST end with `return`, `break` or `continue` (B040); a loop does not count as that. `x` is not defined in the block |
| `if c { a } else { b }` as a value | a variable that one of the two branches sets. Only this one runs. A secret condition is B036 |
| `[v for x in l if c]` | a loop over `l` that adds `v` to an empty list where `c` holds. `for k, v in m` visits a map. `x` exists only in `v` and `c`, and what `c` asked makes nothing trusted. `l` is evaluated once and first |

### 11.7 Constants

`const NAME = value` gives a literal a name in the whole module, and with `pub` as `module.NAME` in those that import it. No
variable, function, type or import of the module may have the same name (B005), and nothing changes it (B002). A constant is
its literal wherever it stands: in B033, also where several constants together make a key, in the literals that B011 and B020 ask
for, and in contracts. In a hole it is a value like others, and so it is escaped, bound or encoded. The one exception is
stricter: the template of `html`, `db.query`, `db.exec`, `redirect`, `text.url` or a request MUST stand where it is used (B020).

A constant can also be a list of such literals, `const DAYS = ["Mon", "Tue"]`, with at least one item and no list in it (B001). Each item counts as a literal of its
own in B033. All places in which such lists and `State.all()` (11.8) stand have at most 100,000 items together (B001).

### 11.8 Enums

A value of an `enum` is one of its variants, with a value for each type of the variant: `State.Open`, `State.Closed("ann", 5)`,
and `shop.State.Open` for a `pub enum` of another module. All of the following is B040 if it is broken.

- A `match` on an enum has exactly one arm for each variant. Its names stand for the values in order, and `_` for one that
  gets no name. Arms name the variant without its enum.
- An enum may contain itself only through `Option`, `List` or `Map`, as a struct. It has at most 1,000 variants (B001).
- An enum has no text form, no JSON form and no order, and is no SQL value and no column. `==` compares the variant and the
  values.
- If no variant holds a value, `State.name(s)` is the name of the variant as `Str`, and `State.parse(text)` is an
  `Option[State]`: the variant with exactly this name, or `none`. The result of `parse` loses U and *checked* and keeps the
  other labels, as with `int`. For a secret text it is B036. `State.all()` is a `List[State]` of all variants in the order of the declaration, with no
  label. It is the literal list of them, so it has the cost and the limits of one. All such lists of a program together have at most 100,000 items
  (B001).
- *Labels.* A variant joins the labels of its values, and a name in an arm has the label of the whole. A secret inside a
  variant does not say which variant it is, so a `match` may ask that, as with an Option (6.7).

### 11.9 In bytecode

Nothing in 11.6 to 11.8 needs a new instruction or built-in, and none of it raises the version of an artifact. A variant is a list
of its position in the enum, as an Int, and its values. A list that is made is a function of the module that the compiler adds, and so
are the search of `parse` and the joining of a `List[Html]`; their names are `<function>_list_n`, `parse_<Enum>_n` and `join_n` with a number
that makes them unique. If a list of Html that a `let` makes only ever stands in templates, its function gives the joined Html at once; it then has
the limits of a text and not those of a list. Another variable of the same name, such as a parameter, does not matter. A `break` or
`continue` puts what follows into the other branch, or behind a variable that says
whether the round goes on.

Acceptance: a type checker test suite with at least one accepting and one rejecting case per rule
(`conformance/types.json`, and `conformance/syntax.json` and `conformance/forms.json` for 11.6 to 11.8); all Part A cases still pass with annotations added
(`--typed`).

## 12. Modules and the Doomfile

```
import util                 // util.doom in the same package
util.clean(x)
```

- Each module has its own `needs`. An effect built-in is checked against the manifest of the
  module whose source contains the call (G5 per module). A library cannot use its importer's capabilities.
- The artifact stores one manifest per module and tags each function with its module. CALLB is
  judged (J006) and enforced (R020, R021) against that module's manifest.
- Import cycles are B001. Names are private unless declared `pub fn` / `pub struct`.

### 12.1 Modules

Section 11.1 with these changes. New keywords: `import pub`.

```
program  = "module" IDENT { import | needs } { [ "pub" ] ( struct | function ) } ;
import   = [ "pub" ] "import" IDENT ;
type     = name [ "[" type "]" ] ;               (* util.User *)
primary  = ...
         | name fields ;                         (* util.User { id: 1 } *)
```

- `import util` means the regular file `util.doom` in the directory of the entry file, spelled exactly so on every platform,
  or else the dependency `util` (12.5).
  Links and directories are B001. The file MUST begin with `module util`. All source files together are at most 16 MiB.
- A public name of an imported module is used as `util.name`. There are no unqualified imports, and an import is not passed
  on: a module that uses `b` imports `b`. A private function is B003 and a private struct B040 outside its module.
- **Passing on.** After `pub import inner` in the module `util`, whoever imports `util` also has the public functions, types and constants of
  `inner` as `util.name`. So a library can have several files, and its user sees one. It is only another name for the same thing:
  - The function still belongs to `inner`, with the `needs`, the grants (12.2), the digest (12.5) and the audit events of that module, and
    `util.Row` and `inner.Row` are one type. The artifact does not show how a name was reached.
  - Private names of `inner` stay private. In `util` itself they are written `inner.name`, as after `import`.
  - It goes on through several modules. A name that would mean two things is B005 in the module that passes it on, also if one of them is
    its own private one. The same module reached in two ways is no such case. A cycle is B001, as for `import`.
  - `inner` has to stand in the same folder. To pass on a module of a dependency is B001, so that each dependency that a program uses is
    named by whoever uses it.
- The parameter, result and field types of a `pub fn` or `pub struct` are public too (B040). The fields of a public struct
  can be read, given and changed with `with` in every module.
- Two modules may use the same name for different things; structs of the same name in two modules are different types.
- A module cannot be named like a group of built-ins (`db`, `fs`, `net`, `text`, `list`, `time`, `upload`), and a variable cannot be named like a module that
  is imported there (B005).
- `main` is that of the entry file. A `main` in another module is an ordinary function.
- Every module is checked completely, whether or not its functions are called. Labels are inferred through calls between
  modules as within one, so a secret passed to a library's sink is B030 in the library.

### 12.2 The Doomfile

`Doomfile` (TOML) at the package root:

```
[package]
name = "userlookup"
version = "0.1.0"
entry = "src/main.doom"

[grants]                      # ceiling for the whole package, set by whoever deploys it
db = true
"fs.read" = ["data/"]
net = ["audit.example.com"]
secrets = ["API_KEY"]

[grants.module.util]          # optional tighter ceiling for one module
db = false

[limits]
fuel = 2000000
workers = 4                   # optional, for a server: 1 to 8 (14.3)

[trust]
require_signature = true
keys = ["keys/build.doomkey.pub"]
```

`[dependencies]` is described in 12.5.

- The union of all modules' `needs` MUST be within `[grants]`, and each module within its own
  ceiling if one is given; otherwise B010/B011 naming the module.
- `doom build` with no arguments builds the package in the current directory. `doom run` applies `[limits]` and `[trust]`.
- `[package]` and its three entries are required. The other sections are optional. An unknown section, entry or capability,
  or a value of the wrong type, is an error (B001; J003 for `judge` and `run`), and so is a ceiling for a module the package
  does not have (B001).
- `db` is `true` or `false`. The other capabilities have a list of resources, or `false`. What `[grants]` or a module's own
  ceiling does not mention is not granted; without `[grants]`, nothing is. File roots are compared by the rule for literal
  paths in 6.2.
- `doom run` also refuses to start an artifact that needs more than `[grants]` allows (R020), because a compiler that did
  not see this Doomfile may have built it.
- `--fuel` and `--workers` can lower the limits in `[limits]` but not raise them.
- With `require_signature = true`, `judge` and `run` behave as with `--require-signature`. `keys` lists public key files
  inside the package, and `judge` and `run` then accept only artifacts signed by one of them (section 13). Listing keys is
  asking for a signature, so `require_signature = false` beside them is an error.
- `build`, `judge` and `run` apply the Doomfile of the current directory. If the nearest directory at or above the source
  file or artifact that has a Doomfile is another one, they refuse, so that its rules are never skipped silently.

### 12.3 Artifact version 3

A program with more than one module has version 3. A program with one module keeps the form of version 1 or 2, and a version
3 artifact with fewer than two modules is J001.

```
{ "magic": "DOOMED", "version": 3, "module": "<name of the entry module>",
  "modules": { "<module>": { "manifest": { ... },
                             "functions": { "<name>": { "params": n, "nlocals": m, "public": true, "code": [...] } } } },
  "consts": [ ... ], "verdict": { ... } }
```

- CALL names its target as `<module>.<function>`, also inside one module. A target in another module MUST be public (J004).
- Names of modules and functions are identifiers, and no key other than these may appear in the body, a module or a function
  (J001): another reader could take `manifest` beside `modules` for the truth.
- `main` exists in the entry module. Built-ins of section 11.5 are allowed.
- The verdict of such a program also has `sources`, with `module`, `source` and `source_sha256` for each file, and `module`
  in each hardening note. A build that used a Doomfile records `package`, with its name and version.
- Every audit event names the `module` that acted, except a `doomed` event.

### 12.4 Approval

Whoever writes the code, such as an agent, can often write the Doomfile beside it too. `doom approve --key KEY.doomkey`
shows the rules of the Doomfile and signs them, for someone who read them. From then on the program cannot get more rights
without that person.

- `Doomfile.approval` is one line: `doom-approval ed25519 <public key> <signature>`, in lowercase hex. The signed text is
  `doom-approval 1`, a newline, and the canonical form (9.2) of the rules: the package name, `[grants]` with the ceilings of
  modules, `[limits]`, and `[trust]` with the keys themselves and not the names of their files; and for each dependency, if there are
  any, the digests of its modules and its ceiling. The version, the entry and the folders of dependencies are not part of it,
  and neither are comments and layout.
- If there is an approval, `build` and `test` refuse rules that differ from it (B014), and `judge` and `run` do so too
  (J010).
- **This binds a writer who can change every file here only if the approver is named from outside**, because such a writer
  can also delete the approval or sign with another key. `--approver KEY.doomkey.pub`, or the environment variable
  `DOOM_APPROVER` with the path of that file, does this: the approval MUST then exist and be made with this key. If both are
  given both MUST match, and a missing Doomfile is refused. A pipeline or server sets one of them.
- `doom build -o` cannot write to `Doomfile.approval`.

### 12.5 Dependencies

A dependency is a module that somebody else wrote, with the modules it uses itself. Its source is copied into the package, so
there is no registry and nothing is fetched while building.

```
[dependencies.csv]
path = "vendor/csv"                    # a folder inside the package

[dependencies.csv.sha256]              # every module that may be used from it
csv = "<64 hex digits>"
csv_lines = "<64 hex digits>"

[dependencies.csv.grants]              # what these modules may do at most
"fs.read" = ["data/"]
```

- `import csv` in the program means the module `csv` of that name in the folder. Its other modules can be imported from its own
  folder only (B001 elsewhere), and it can pass on their names (12.1). A module of a dependency reaches the modules of its folder and other dependencies of the same
  `Doomfile`, and never a module of the program (B001).
- **Pinned.** The digest is the lowercase hex SHA-256 of the text of the file, with CR LF counted as LF. A module whose text has
  another digest is B015, on every build, test and deployment, also when the texts come from a package file (13.5).
- **Limited.** Each module of a dependency has to fit into `[dependencies.<name>.grants]` as well as into `[grants]`, and into
  `[grants.module.<module>]` if there is one (B010, B011). What is not mentioned is not granted, so a dependency without grants
  can only calculate. `doom run` applies the same ceilings to the artifact (R020). A dependency cannot have `http.serve`.
- **One name, one module.** Names of modules are unique in the whole program. A name that is a module of the program and a
  dependency, or that two folders give to different files, is B005; two dependencies that pin the same name are B001.
- An entry without `path`, without the digest of the module it is named after, with a digest of another form, or with a path that
  leaves the package is B001. A module has to be a regular file.
- `doom add <folder>` copies the module named like the folder, or the one given with `--as`, with the modules of the folder that
  it imports and files with a licence, into `vendor/<name>`, and writes the entry. It shows what the modules ask for and grants
  nothing; `--grant` grants just that. `--replace` puts another version in the place of one that is here and keeps its grants.
  It refuses names that are taken and modules that need others that are not there, and then changes nothing.
- `doom add ui`, `doom add ai` and `doom add chat`, with exactly these names, take a library from the `doom` program itself, with the licence of
  Doom: the pages of `library/ui`, and the two modules of `library/ai` (14.18). Everything else is as above: it is copied, pinned and limited, and
  has no rights of its own. If there is anything of this name in the current directory, the command refuses and changes nothing; `doom add ./ui`
  means the folder.
- The digests and the ceilings are part of what a person approves (12.4). In the verdict, `package` has `dependencies`: the name
  of the dependency for each module that belongs to one.

Acceptance: a two-module package where the library attempts `net.send` without declaring it is
refused; the same call in forged bytecode tagged with the library's module is rejected by the judge.

## 13. Signing and the verdict

### 13.1 Keys

`doom keygen <name>` writes `<name>.doomkey` (Ed25519 private key) and `<name>.doomkey.pub`. Each is one line of text:

```
doomkey-private ed25519 <64 hex digits, the seed of RFC 8032>
doomkey-public ed25519 <64 hex digits>
```

- Private key files MUST be created with owner-only permissions, before the key is written. If the system cannot do that, no
  key is created. On Windows the file has one access entry, for the user who ran the command.
- The seed MUST come from the random source of the operating system. An existing file is never replaced.
- A file with anything else in it is refused, and so is the other half of the pair. No message shows the content of a key
  file.
- A public key of small order is refused (J003), because it accepts signatures that nobody made.

### 13.2 Signatures

- `doom build --sign <key>` adds `"signatures": [ { "alg": "ed25519", "key_id": "<first 16 hex of SHA-256 of the public
  key>", "sig": "<hex>" } ]` over `canonical(body)`. With several `--sign` the list has one entry for each key.
- `doom judge --require-signature --trust <pubkey>...` (or `[trust]` in the Doomfile) accepts only if at least one signature
  verifies under a trusted key (J003). HMAC signatures are then refused. `doom run` takes the same options.
- `--trust` alone already requires a signature. Every key named MUST be usable, or nothing is accepted (J003).
- If the Doomfile lists keys, `--trust` can only choose among them. Naming another key is J003.
- Hex is lowercase. An entry with other fields than these three, a value of another type and a list of more than 64 entries
  are J003. An entry with an unknown `alg` or `key_id` is passed over. `key_id` only selects the key; the signature decides.
- Verification is strict: a signature has one accepted form (the second half is less than the group order).
- A signature says who built an artifact and not that it is sound. All other checks of 9.4 and all runtime checks still
  apply.

### 13.3 The verdict file

`doom build --verdict <file>` also writes `{ "seal", "module", "manifest", "verdict", "signatures" }`
as `*.verdict.json`, so a pipeline can gate on the manifest and hardening list without parsing bytecode.
`conformance/verdict.schema.json` is its JSON Schema.

- `signatures` is empty if the artifact has none. `manifest` is what the program may do as a whole. For a program with
  several modules there is also `modules`, with the manifest of each, and for a server `routes`, `login` and `jobs` as in
  the artifact (14.3).
- The name MUST end in `.verdict.json`. A build that is refused writes no verdict file.
- The signatures cover the artifact, not this file. Whoever could have changed the file could have changed the manifest in
  it. A pipeline that does not trust the way the file reached it MUST judge the artifact instead, with `--trust` and
  `--policy`.

### 13.4 Policies

`doom judge --policy <file>` refuses artifacts whose manifest exceeds a pipeline policy (J008). The file is TOML with one
section, `[grants]`, in the form of 12.2, including `[grants.module.<name>]`. What it does not mention is not granted. An
unknown entry, another section and a ceiling for a module the program does not have are J008.

Acceptance: the artifact tests of section 10 repeated with Ed25519; a key not in the trust list is refused.

### 13.5 Deployment

A server does not run what it was given. It builds the program again from its source, adds controls of its own, and signs
the version that will run. So a program that was built before a flaw became known is refused by the server too.

**Package.** `doom pack --sign KEY.doomkey` builds the package of the Doomfile here, as `doom build` does, and writes
`<package name>.doompack`: `{ "body": { "magic": "DOOM PACKAGE", "version": 1, "doomfile", "files", "artifact" },
"signatures" }`. `doomfile` is the text of the Doomfile, `files` has the text of every source file of the program by name, and
`artifact` is the signed artifact (9.1). The signatures (13.2) are over `DOOM PACKAGE 1`, a newline and `canonical(body)`, so a
signature on a package never fits an artifact or an approval. The other two forms below begin with their own `magic` in the
same way. What is not exactly of its form is J001.

**Deployfile.** The rules of a server stand in its own directory, which has no Doomfile (B001):

```
[server]
key = "server.doomkey.pub"        # only programs with this signature run here

[trust]
keys = ["ann.doomkey.pub"]        # who may hand over packages

[grants]                          # what any program may do here at most
db = true
"http.serve" = ["8080"]
"fs.read" = ["public/"]
secrets = ["API_KEY"]

[limits]
fuel = 500000                     # for each run or request
body = 65536                      # bytes that a request may carry after its headers, also with files
requests_per_minute = 120         # for each address
workers = 4                       # requests that only read and are answered at the same time

[sessions]
idle = 900                        # seconds
total = 14400

[site]
hosts = ["www.example.com"]
https = true
proxies = ["127.0.0.1"]           # who may say where a visitor comes from

[operations]                      # 13.6
private = "9100"
control = "control"
stop_within = 20                  # seconds
slow = 1000                       # milliseconds
log_format = "json"

[files]
root = "site"
database = "app.db"
log = "effects.log"
sessions = "sessions"             # keeps people signed in over a restart
```

- `[server]`, `[trust]` with at least one key, and `root` and `log` in `[files]` are required. An unknown section or entry and a
  value of the wrong type are errors (B001). Paths are beside or below the Deployfile.
- **A rule of a server can only take something away.** Limits above those of section 14.3, and of the Doomfile for `fuel` and
  `workers`, have no effect or are errors. Nothing in the Deployfile changes the program: the controls stand beside it.
- A program that needs more than `[grants]` is J008. With `narrow = true` in `[server]` it is deployed, runs without the rest,
  and is stopped with R020 or, for a file, R021 when it uses it. `[grants]` counts for each module, and what the source declares stays the limit.
- `listen` in `[site]` is an address, 127.0.0.1 if it is missing. Any other than of this computer needs `https = true`, and that
  needs `hosts`.
- `numbered_tables = true` in `[files]` allows tables whose records are numbered (6.6) in a database that other programs made.
- `doom approve` signs these rules if a Deployfile is here, as `Deployfile.approval`, which begins with
  `doom-server-approval`. Keys count by what they are and not by the names of their files. Everything else is as in 12.4 (J010).

**Deploying.** `doom deploy <package> --key KEY.doomkey` in that directory does the following and writes `<package>.deployed` only if
all of it succeeds. `--check` writes nothing and takes several packages, to find out which programs still pass after an update
of `doom` or of the rules.

1. The private key belongs to the server key, and the package and the artifact in it are signed by a trusted key (J003). The
   artifact passes 9.4.
2. The source is built with the rules of the Doomfile in the package. What the compiler finds is reported as by `doom build`,
   with exit code 1. A file that the program does not use is J011.
3. If the same version of `doom` built the artifact, the two bodies MUST be equal (J011). If another version did, the program that
   was built here counts, and the record says so. Therefore any change to what the compiler makes of a source MUST come with a
   new version of `doom`.
4. The program needs no more than `[grants]` (J008).
5. The surroundings fit (J012): every secret that it declares is set and not empty; no directory that it may read or write holds
   the Deployfile, its approval, a key, the log, the sessions, the control file, the database or a file that is kept beside it, or the program; and no table numbers its records.
6. The migrations that did not run here yet (14.12) are carried out in an empty copy of the tables, and every SQL statement in the source is
   prepared against these and those that the program makes itself. A statement that does not fit is reported with its function (J012), with exit code 1. The database is not changed.
7. The result is signed with the key of the server: `{ "body": { "magic": "DOOM DEPLOYMENT", "version": 1, "artifact",
   "controls", "record" }, "signatures" }`. `controls` has the rules of the server. `record` has the name and version of the
   package, SHA-256 of the Doomfile and of each source file, seal and compiler of the program as it was handed over and as it
   was built, the signatures on it, who approved the rules, the time and the key of the server.

If a check fails, nothing is repaired: whoever wrote the program corrects it.

**Running.** `doom run <program>.deployed` runs a program only beside the Deployfile. Before each start the signature of the server
MUST fit (J003), the rules MUST be those of `controls` (J011), and steps 4 and 5 without the tables are repeated together with
9.4. The tables are looked at by the runtime before and after `main` (R041). Of the options of `run` only `--input`, `--audit` and
`--approver` can be given. In a directory with a Deployfile, and below one, nothing else runs (J011). `judge` does the same checks
without running the program.

- Every audit event goes to the log, one on a line, after the time in milliseconds, or as 13.6 says for JSON. The first is `deployment.started`. If the log
  cannot be written, a program does not start (J012) and a server stops (R050). Programs without routes write their events
  when they end, or before something that nothing can undo (section 8).
- With `https = true` a request needs `X-Forwarded-Proto: https` (403), `Origin` MUST begin with `https://`, only the names in
  `hosts` are accepted, and every answer has `Strict-Transport-Security: max-age=31536000`. The proxy MUST set this header and
  `X-Forwarded-For` itself.
- Requests above `requests_per_minute` get 429. Without `proxies` in `[site]`, the address is with `https` the last one in
  `X-Forwarded-For`, and otherwise that of the connection, where the header has no meaning. An IPv6 address counts by its first 64 bits.
- `proxies` lists addresses and networks (`10.0.0.0/8`, at least 8 bits, no bits after them) and needs `https`. Then a request from
  any other address gets 403, whatever it says, and counts for the address of its connection. From a proxy, the visitor is the last
  address in the header that is none of the proxies. Without the header it is the proxy, and so it is for a request that is refused while it is read. If an address before that cannot be read,
  or there are only proxies in the last 50, the request counts for one common visitor. `address_header` names another
  header instead of `X-Forwarded-For`, which then has no meaning; it cannot be one that the runtime or a program reads for
  something else, such as `Cookie`. With `https` and without `proxies`, `deploy` and `judge` print a warning with the line to add, and `deploy --json`
  has it under `warnings`.

**Limits of this.** Whoever controls the computer or the private key of the server can run anything. An older version that was deployed with the
same rules still runs. A server needs the source. A program that `exec` starts is outside of all of this.

Acceptance: `conformance/deploy.json`; attack tests for changed packages, records, controls and signatures, for an artifact
that is not made from the source beside it, and for every way to start a program around the Deployfile.

### 13.6 Running a server for others

What this section describes is set by the operator, with options of `run` or in the Deployfile. It is off by default, a program can neither
see nor change it, and the runtime checks it, not the compiler.

**Private address.** `--private [ADDRESS:]PORT`, or `private`, makes the runtime answer at a second address, on threads of its own and with
16 connections that visitors cannot take. A port alone is one of 127.0.0.1. A program that is no server is refused (exit code 2). The program is not
started (R020) if the port is the one of the visitors, or if a grant for `net` leads to the address. There are only:

| Request | Answer |
| --- | --- |
| `GET /alive` | 200 `ok` |
| `GET /ready` | 200 `ok`, or 503 `not ready: <part>` with the first of `starting` (until the migrations and the tables of the runtime are there and `main` has ended), `stopping`, `changes` or `pages` (the machine for changes, or all others, have been at work on one thing for 60 seconds; one that works on something `aside` (14.3) does not count), and `database` (it cannot be read; the answer to this is up to one second old) |
| `GET /metrics` | the numbers |
| `POST /stop` | stops the server, see below |

A path MUST be written exactly like this, otherwise 404. `Host` MUST be `localhost` or an address, with the right port if it has one, or
the answer is 421: a page in a browser could give its own name the address of this computer. How many requests wait, are refused or are
stopped MUST NOT make `/ready` fail, because visitors decide that. Nor does a mail server that does not answer, nor a model or another server that is slow for what runs `aside`: the pages still work.

**Numbers.** The text form of Prometheus, version 0.0.4, with names that begin with `doom_`. A label is the pattern of a route, a status, a code, a job
or a text of the runtime, and never anything that a request holds. The first 100 routes, the requests of the log-in, the pages of the runtime and the messages of agents are counted
for themselves and all others as `other`, so there is a fixed limit. What runs `aside` has a row of its own: how many wait (`doom_waiting{for="aside"}`), how many are at work (`doom_asking`), and how many were refused because the row was full (`doom_refused_total`). Of mail (14.13) there is how many wait, were sent and were given up, and whether the last one
was sent, but no address, subject or host. A duration is counted from the last byte of a request to its answer.
`doom status` shows the same for a person, and with `--ready` only the line of `/ready`.

**Log in JSON.** With `--log-format json` every line that `run` writes to its log is one JSON object in the canonical form of 9.2. It has `time` in
milliseconds, `level` (`info`, `warn`, `error`) and `kind`: `log` with `message`, `module` and `cut` (14.5), `audit` with the fields of the event,
`server` with `message`, `doomed` with `code`, `message`, `what` and `calls`, and `slow`. The first of `calls` is the place in the source where
it was stopped (`file`, `line`, `function`), and the others are the calls that led there, at most six together. The fields of a kind keep their names in later versions. What is
refused before the program starts is told as text.

Each request, and each run of a job, then has a name of eight random characters from `0-9a-z` without `i`, `l`, `o` and `u`. It is `request` in every
line about it. An answer that the runtime gives for an error has the second line `Request <name>`. The runtime MUST NOT take a name from a request.

**Slow requests.** `--slow N` writes a line for each request or job that took N milliseconds or more: `ms`, `fuel`, `route` and `status`, or `job`. In
text it is `slow <json>`.

**Stop.** With `--control FILE` the server writes its private address and a new random key to a file that only its user can read, and that no other
server uses. The program is not started if it could read or write this file (R020, J012). `doom stop FILE` sends the key to `/stop`. Any other request there
gets 403 and is on record (`server.stop_refused`), as does one from another computer. From then on new requests get 503,
which is counted and not on record, and no job begins. What runs `aside` changes nothing here and could take longer than a stop: what still waits in its row is refused with 503, and a request to another server from it ends within a second, once it is connected, as if that server had not answered (R050, or `none` from `http.try_*`, with the reason `the server ends`). When everything that ran is answered, the server ends with exit code 0 (`server.stopped`). After `--stop-within` seconds (default 30, at most
3,600) it writes how many requests did not end, and ends at once with exit code 5. Their changes are undone as after a crash. Mail that waits (14.13) is
handed in before the end, each at most once more, and counts like a request. `doom stop` prints `stopped, <n> cut off`, and then
`mails not sent: <n>` if there are any, and returns when the server is gone. A signal ends the process at once.

**One server.** Before `main` runs, a server takes its port, and with a database a lock on the empty file `<database>-server`. If another server has one of
them the program is not started (R050).

Audit: `server.stopping`, `server.stopped`, `server.stop_refused`.

Acceptance: `conformance/operations.json`; tests for a database that goes away, for a machine that is stuck, for a log that takes nothing, for a stop while `main` runs and for clients
that say nothing.

## 14. Standard library


| Built-in | Src | Run | Capability | Static rule and result label | Runtime behaviour |
| --- | --- | --- | --- | --- | --- |
| `json(x)` | 1 | 2 | | S is B030; label of x; *doubtful* in place of *who* if the name is only a key of a map, or only in some items of a list | `json.build(x, shape)`, 14.1; deep S is R030; result Json |
| `json.parse[T](s)` | 1 | 2 | | label of s with U | 14.1; what does not fit T is R040 |
| `json.read[T](s)` | 1 | 2 | | label of s with U | 14.1; `some` of a T, or `none` if s does not fit T |
| `json.schema[T]()` | 0 | 2 | | {} | 14.1; `json.schema(shape, notes)`; result Json |
| `json.answer(status, x)` | 2 | 2 | | status is no literal is B020, or not in the list B021; S in x is B030; label of x | an `Answer` with JSON, 14.3 |
| `personal.share(s)` | 1 | 1 | | label of s without *private* and *own* | 14.18; audit event `personal.share` |
| `personal.refuse(s)` | 1 | 1 | | *private* is B045; label of s | 14.18; *private* is R044 |
| `hmac(key, x)` | 2 | 2 | | key without S is B032; {} | the label of `key` MUST be exactly {S} and its text not empty (R035); lowercase hex HMAC-SHA-256 of the text form of x |
| `random.bytes(n)` | 1 | 1 | | {} | n random bytes of the operating system as hex, 1 to 1,024 (R040) |
| `password.hash(p)` | 1 | 1 | | {} | 14.2; fewer than 15 characters are R040 |
| `secret.equals(a, b)` | 2 | 2 | | result ignored is B041; {} | 6.7; two Str, else R004 |
| `password.verify(p, stored)` | 2 | 2 | | result ignored is B041; {} | 14.2; `stored` is Option[Str] |
| `time.now()` | 0 | 0 | | {} | milliseconds since 1970 in UTC; a clock before 1970 is R050 |
| `time.monotonic()` | 0 | 0 | | {} | milliseconds since the run began; never goes back |
| `log(x)` | 1 | 1 | `log` | note if S; {} | 14.5 |
| `redirect(t)` | 1 | 2 | | 14.3; S is B030; join of the holes' labels | an `Answer` with status 303, 14.3 |
| `id.new()` | 0 | 0 | | {} | a new `Id`, 14.7 |
| `id.parse(s)` | 1 | 1 | | label of s minus U, or unchanged if it has S | `some` of an `Id`, or `none` if s is not a random UUID, 14.7 |
| `not_found(x)` | 1 | 1 | | x is Html; label of x | an `Answer` with status 404 |
| `page(x)` | 1 | 1 | | x is Html; label of x | an `Answer` with status 200 |
| `file(p)` | 1 | 1 | `fs.read` | as `fs.read` (8); a literal ending that is not sent is B021; label of p with U and without *number* | an `Answer` with the file or status 404, 14.3 |
| `http.get(url)` | 1 | 2 | `net` | S is B030; {U} | 14.4 |
| `http.post(url, body)` | 2 | 3 | `net` | S in either is B030; {U} | 14.4 |
| `http.try_get(url)` | 1 | 2 | `net` | S is B030; {U} | 14.4; `some` of a `Response`, or `none` if the server failed |
| `http.try_post(url, body)` | 2 | 3 | `net` | S in either is B030; {U} | 14.4; the same |

A failure of the random source is R050. There is no fallback. The time built-ins have no capability and no audit event.
The other functions for days and times are in 14.9, those for uploads in 14.10, those for files in 14.11, for mail in 14.13 and for accounts in 14.14.
Anything in this table makes an artifact version 4, `id.new`, `id.parse` and the type `Id` version 5, `secret.equals` version 6, and `file`, `json.read`,
`http.try_get` and `http.try_post` version 9, and `json.schema`, `json.answer`, `personal.share` and `personal.refuse` version 10. `json.build`
cannot be called from source (B003).

### 14.1 JSON

- `json(x)` takes Int, Bool, Str, Id, and lists, maps, options and structs of these (B040), and gives a `Json`. Only this
  built-in makes one. Keys are sorted, `none` is `null`, and `<`, `>`, `&`, U+2028 and U+2029 are written as `\u...`.
- `json.parse[T](s)` gives a T made of the same types. These are R040: text that is not JSON, a value of another type, a
  missing field, also of an Option, a field that T does not have, a key that appears twice, `null` for anything but an
  Option, a number with a fraction or exponent, and an integer outside the range of Int. `Option[Option[T]]` is B040,
  because `null` could mean two things.
- `json.read[T](s)` is for JSON that others write, and gives `Option[T]`. A field that T does not have is ignored, a missing field of an
  Option is `none`, and a number where T has Str gives its text exactly as it is written, such as `52.50`. The whole result is
  `none` for text that is not JSON, a value of another type, another missing field, `null` for anything but an Option, a key
  that appears twice in one object, and a number for an Int that has a fraction or an exponent or is out of range. What is
  ignored has to be JSON too, and counts for the limits.
- A value that breaks the promise of a struct in it (6.9) counts as one of another type, in both.
- The limits stop the program in `json.read` too: more than 127 lists and objects inside each other, a list or object with too many items, and too
  much memory are R012, whatever else the text contains.
- A struct that `json` or `json.answer` writes may have a field of type `Json`, also in lists, maps and options, which is written as it is. `json` of a `Json`, or of a list of them,
  is B040, because it is nearly always a mistake. A type that is read has none (B040).
- `json.schema[T]()` gives the JSON Schema 2020-12 of a struct T, with what `///` says about it and its fields, for a model that shall answer in this form. Every field is in `required`,
  and an Option can be `null`; no other fields are allowed; structs inside of T stand under `$defs`. A `Map`, and a struct that holds itself, are B040, because the services that hold a model
  to a schema take neither. The compiler passes the shape and the texts as constants (R031), and texts that do not belong to the shape are R004.
- What is read has the labels of the text and U, and *who* becomes *personal* (6.5): each part could be the one that a visitor
  wrote.
- The compiler passes the shape of the type as a constant. Its deep label MUST be {} (R031), and a malformed shape, or a
  value that does not fit it, is R004.
- The limits of section 7 apply. Every 64 bytes read or written consume one unit of fuel.

### 14.2 Passwords

`password.hash` is Argon2id with 19 MiB, 2 passes, 1 lane and 16 random bytes of salt, written as
`$argon2id$v=19$m=19456,t=2,p=1$...`. Nothing can be chosen. A password has at least 15 characters (NIST SP 800-63B-4 asks
for this where nothing else protects an account) and at most 1,024; otherwise it is R040. `password.verify` and the log-in
take shorter ones, which are simply wrong.

- `password.verify` accepts only this form of stored hash; other settings, another algorithm and broken text are R040. With
  `none` it does the same work and returns false, so that the time does not show whether an account exists.
- Each call consumes 100,000 units of fuel. Audit events `password.hash` and `password.verify` name no value.
- `==` between two strings MUST take a time that does not depend on where they differ.

### 14.3 Web server

```
module notes
needs db, http.serve("8080")

login "/login" => account, sign_in

route GET  "/"             public              => home
route GET  "/notes/{word}" login               => find
route POST "/news"         login shared        => publish
route GET  "/api/{word}"   guard(token_holder) => find

fn account(name: Str) -> Option[Str] { ... }
fn sign_in(form: Html) -> Html { ... }
fn token_holder(req: Request) -> Option[Str] { ... }
fn find(req: Request, user: Str) -> Json { ... }
```

```
program  = "module" IDENT { import | needs } { login | route | job | [ "pub" ] ( struct | function ) } ;
login    = "login" STRING ( "=>" name "," name | accounts "=>" name ) ;
accounts = "accounts" [ "second_factor" [ "required" ] ] [ "mail" PLAIN [ "open" ] ] ;
route    = "route" IDENT STRING ( "public" | "guard" "(" name ")" [ "shared" ] | "login" [ "shared" ] [ "fresh" PLAIN ] )
           [ "upload" | [ "aside" ] [ "json" ] ] [ "live" [ PLAIN ] ] "=>" name ;
job      = ( "every" | "daily" ) PLAIN "=>" name ;
```

`tools` and `tool` stand among the routes too (14.17).

- The method is `GET`, `POST`, `PUT`, `PATCH` or `DELETE`. `HEAD` is answered like `GET`, without the body. `{name}` in a
  path stands for one part that is not empty. A path does not end in `/`.
- Routes stand in the entry module, which declares `http.serve` with one port. A route that says neither `public`, `guard`
  nor `login` is B001. Two routes that one request could match are B005.
- A public handler is `fn(req: Request) -> Html`, `-> Json` or `-> Answer`. A guard is `fn(req: Request) -> Option[Str]` and
  says who is signed in. If it gives `none` or an empty name, the answer is 403 and the handler does not run. Otherwise the
  handler gets the name as its second parameter: `fn(req: Request, user: Str)`. Anything else is B040.
- Behind `login` the handler also gets the name of the person as its second parameter. Without a session the visitor is sent
  to the log-in page and the handler does not run.
- With `upload` a route takes a form with files, and nothing else (14.10). Only `POST` and `PUT` can have it (B001). Its handler has one
  more parameter at the end, `files: Map[Upload]`: `fn(req: Request, files: Map[Upload])`, or `fn(req: Request, user: Str, files:
  Map[Upload])` behind a guard or the log-in.
- With `json` a route takes JSON of the type of the last parameter of its handler, and nothing else (14.16). Only `POST`, `PUT` and `PATCH` can have it (B001).
- With `live` the page of a route changes without a reload (14.15). It is the only route whose page has a script, and that is one of the
  runtime.
- `Request` is a built-in struct with `method`, `path`, `query`, `form`, `headers` and `body`. `method` and `body` are Str;
  the others are `Map[Str]`, headers with names in lower case. All of it is {U}, and fields named like a secret are {U, S}
  (6.5). For a form, and on a route with `json`, `body` is empty.
- On a route with a guard or behind the log-in, a query or a file name that uses the request must also use who is signed in
  (6.5), unless the route says `shared`: everyone who is signed in may see and change the same data.

**Answers.** `Answer` is a built-in type without a text form, and only these built-ins, `json.answer` and `file` make one. `page(x)` is a page,
`not_found(x)` is a page with status 404, and `redirect("/orders/{id}")` sends the visitor on with status 303, so that a
reload does not send a form again. The argument of `redirect` is a template like a URL in `html` (6.4): its literal text
begins with exactly one `/` and holds no `#`, backslash or space (B020), and every hole is one encoded piece. The runtime
checks the parts again (R020) and refuses a finished target that would leave the server or that has a part `.` or `..`
(R040). `Answer` cannot be the name of a struct (B005).

**JSON with a status.** `json.answer(status, x)` answers with what `json(x)` gives (14.1), or with x if it is a `Json`. The status is a number in the source or a constant (B020), and one of 200, 201, 202,
400, 403, 404, 409, 410 and 422 (B021). At run time it MUST be a constant (R031) of this list (R004). No program sets a header, so a status that needs one is not in it.

**Files.** `file(p)` answers with a file. It needs `fs.read` and has every rule that `fs.read` has: for a literal path (6.2), for the
place of a file and how it is opened (8), for a secret (B030, R030) and for the person who is signed in (B035, R037). It is on
record as `fs.read`. It changes nothing, so a GET route may use it.

- The ending of the name decides on `Content-Type`, without regard to case: `png`, `jpg`, `jpeg`, `gif`, `webp`, `avif`, `ico`, `mp3`,
  `mp4`, `webm` and `woff2`, and with `Content-Disposition: attachment` `svg`, `pdf`, `txt`, `csv`, `json` and `zip`. The types of `txt` and
  `csv` have `; charset=utf-8`. If the address does not end with the name of the file, `filename` in this header gives it, because a browser would take the end of the address, which
  the visitor writes, such as `setup.bat`. It is the last part of the path, with at most 100 characters before the ending and `_` for all but ASCII letters, digits, `-`, `_` and `.`. Nothing else is sent, so that no file can become a page or a script of this server.
- The answer is that for an unknown address, with status 404, if the ending is another one, if there is no such file, if it is a folder, or if the
  system does not take the name. The same holds on every system if a part of the path begins with a dot, ends with a dot or
  space, holds a control character or `~` and a digit, or is a device of Windows such as `con.png`. A path out of the granted folders is R021
  as always, and any other error R050.
- If the source has the end of the name, it is B021 for a file that is never sent.
- A file has at most 16 MiB (R012). Every 64 bytes consume one unit of fuel, and the file counts as memory until the handler is
  done. Files on their way to visitors have at most 256 MiB together; beyond that the answer is 503. Parts of a file (`Range`) are not sent.
- The bytes are sent as they are. The program never sees them: `==` compares two such answers by their normalised paths and not by
  what is in the files. Two answers for files that are missing are equal.

**Log-in.** `login "/path" => account, page` stands in the entry module, at most once (B005). Instead of `=> account, page` it can say that the
runtime keeps the accounts (14.14); this part is about both. The path has no values and is
not `/logout`. The runtime answers three requests itself, and a route that would take one of them is B005: `GET` of the path
shows the page, `POST` of the path checks a name and a password, and `POST /logout` ends the session.

- `account` is `fn(name: Str) -> Option[Str]` and gives the stored password hash, or `none`. `page` is `fn(form: Html) ->
  Html` and puts the form of the runtime into a page. Neither may reach anything that changes data (B012, R020).
- `page` gets a mark in the place of the form, and the runtime puts the form there when the page is made, once, whatever the page does with
  the mark. So the program sees nothing of the form. The form has to stand where a browser leaves it whole and where nothing else gets what
  is typed into it: between tags, and not inside of an open `<form>`, `<select>`, `<datalist>`, `<button>`, `<template>`, `<object>`, `<a>`,
  `<label>`, `<marquee>`, `<audio>`, `<video>`, `<canvas>` or `<table>` but in one of its cells, nor behind one that ended in another order
  than it began, nor in a page with `<base>`. The compiler refuses it where one template shows it (B021), and the runtime looks at every
  whole page (R034).
- The program never sees the password, the session or the cookies of the log-in, which are taken out of `headers`.
- A session has 32 random bytes in the cookie `__Host-doom` with `Path=/; Secure; HttpOnly; SameSite=Lax`. The runtime keeps
  their SHA-256, in memory and with `--sessions` in a file (below). Every log-in begins a new session and ends the one the browser had. A value that the runtime did
  not make, and two cookies with one name, count as none. One person has at most 10 sessions; the oldest goes first.
- A session ends after 30 minutes without a request and after 8 hours in any case. `--session-idle` and `--session-total`
  can shorten this and not lengthen it. `account` is asked again at each request; if its answer is not the one of the
  log-in, the session is over.
- A wrong name, a wrong password and a try that came too soon get the same answer with status 403. A wrong name and a wrong
  password take the same work. What was typed is not shown again.
- A try that came too soon takes the work of any other: the password is checked, and the answer is no.
- After 5 wrong passwords in a row the next try waits 1 minute, and the wait doubles up to 1 hour. Tries count for the name
  without regard to case and for the account that it finds. An account is never locked for good. A browser on which the
  person signed in before has the cookie `__Host-doom-known` and a count of its own, so that strangers cannot lock anyone
  out. A count is forgotten after 24 hours.
- Passwords are checked beside the program, two at a time, while 16 wait. More get 503. Tries that came too soon do not count among these 16, so
  no number of them keeps out whoever knows the password.
- After the log-in the visitor goes back to the page they wanted, if a GET route of the program answers it, or else to a
  page of the program without values, `/` first.

**Sessions over a restart.** `--sessions FILE`, or `sessions` in the `[files]` of a Deployfile, keeps the state of the log-in in a
file. Without it a restart signs everyone out and every count begins again.

- The file holds for each session SHA-256 of the token, the name, the two times and SHA-256 of the stored password hash at log-in,
  for each known browser SHA-256 of its token, SHA-256 of the name and the time, and the counts of wrong passwords for names that have an
  account. A name without an account can be a password that somebody typed into the wrong field, so not even its digest is written. Random
  bytes of the same length are written instead, so that the time does not tell who has an account.
- A log-in, a log-out, the end of a session and a try are on the disk before the visitor gets the answer, a try even before the
  password is checked. The last use of a session is written at most once a minute, so after a restart a session can end a minute
  early and never late. If the file cannot be written, a log-in or log-out is R050.
- The file has room for two states, and a new one never overwrites the last. It gets its first line, with a digest over number and
  text, when its text is on the disk. After a crash the last whole state counts. A first line whose text does not fit is no crash
  but damage, and the file is refused.
- What changes is written behind the last state, one numbered record after the other, until the records are longer than the state or 1 MiB;
  then a whole state is written. A log-in, a log-out and the end of a session get their first line when the rest is on the disk, as a state
  does. A count of wrong passwords and the last use of a session are written at once: if the computer stops at that moment, the last such record
  can be lost, and with it one try or the last use. Any other record that does not fit is damage.
- A state has at most 16 MiB. If there is more, the browsers that were known the longest are forgotten first, and then the sessions that nobody used
  the longest. No log-in and no log-out is refused because of that. A known browser is forgotten after 90 days, as its cookie is.
- Times are written as the clock on the wall would have shown them, counted back from the moment of writing, so a clock that is set
  while the server runs changes nothing. The time in which the server was away counts. If the clock shows less than at the last
  writing, nobody knows how much time passed: all sessions end, and every wait begins again.
- After a restart the account of each session is asked for as at every request.
- Only the user who runs the server can read the file, and only one server uses it. A file that others can read, or that another
  server uses, is refused with exit code 2 (J012 for a deployed program). A file that is broken, of another kind or of a program with
  another name is R050 before `main` runs, and is not changed.
- The program can never reach it: a folder of `fs.read` or `fs.write` that holds it, and a database of the same name, are R020 before
  `main` runs (J012 for a deployed program), and opening it by another link fails.

**Forged requests.** For every method but GET and HEAD the runtime decides before any code of the program runs. With
`Sec-Fetch-Site`, only `same-origin` and `none` pass. Without it, `Origin` MUST name the same host and port as `Host`. With
neither the request is refused (403), and if it has `Authorization`, the answer says that a program has to send `Origin`. A program cannot switch this off. So that nobody goes around it, a GET route from
which `db.exec`, `fs.write`, `fs.append`, `upload.save`, `exec`, `net.send` or `http.post` can be reached is B012, and such a call while a GET is
answered is R020.

**Host names.** `Host` MUST be `localhost` or `127.0.0.1` with the port, or a name given with `--host` (421), so that a page
of another site cannot reach the server by giving its own name the address of this machine.

**Reading.** What two readers could understand in different ways is refused with 400: a line without CR LF, a folded header,
a repeated `Host`, `Origin`, `Cookie`, `Authorization`, `Content-Length`, `Content-Type` or `Sec-Fetch-Site`, any
`Transfer-Encoding`, a body with GET, a target that is not a path, a `.`, `..`, `/` or `\` hidden in a part of the path, a
field name that appears twice, control characters, and text that is not UTF-8. A body that is not JSON is 415 on a route with `json` (14.16). `multipart` is 415 on a route without `upload`, and
compressed bodies are 415 on every route.
Limits: 8 KiB for the request line, 32 KiB and 100 lines of headers, 1,000 fields, 1,000,000 characters (413), 10 seconds
for the whole request (408), 64 open connections. Each connection closes after one answer. A Deployfile can lower them (13.5).

**Answering.** `doom run` runs `main` first and then serves on 127.0.0.1, or on the address given with `--listen`, until it
is stopped. It speaks HTTP/1.1 without TLS, which a proxy in front of it adds. Each request has its own values and fuel; the
guard and the handler share it. A doomed `main` serves nothing. A doomed request gets 500
without details, and the server goes on: if one doom stopped it, any visitor who finds a failing request could switch it
off. **All or nothing:** what a request changes in the database is kept if the request is answered, and undone if it is
doomed. Files that `upload.save` stored are removed too (14.10). Other files, programs and other servers are outside this. A secret in the answer is R030, and a result that is not Html,
Json or Answer is R004. Every answer has these headers, and programs cannot set any. Only the page of a live route has another policy
(14.15), and one with a new key or recovery codes has it without `img-src` (14.14):

```
Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'
X-Content-Type-Options: nosniff
Referrer-Policy: same-origin
Cross-Origin-Opener-Policy: same-origin
Cross-Origin-Resource-Policy: same-origin
Cache-Control: no-store
```

**Side by side.** Requests with another method than GET and HEAD, log-ins, log-outs and jobs are handled one after the other, so a
program never has to think about two changes at once. Requests with GET or HEAD cannot change anything and are answered by several
workers at the same time, beside the one change. So are the messages of agents (14.17), except the calls of tools that do not say `reads`.
A third row is for what runs `aside`.

- There are as many workers as the computer has processors, at most 8. `--workers N` and `workers` under `[limits]` lower this. With 1
  all requests are handled one after the other.
- A program that may use the database has several workers only if `--db` names a file: a database in memory belongs to one worker. The
  file is switched to a write-ahead log (section 8), also for one worker. Where that is not possible, for example on some
  network drives, the server says so and has one worker, and its changes wait for whoever copies the database.
- A worker has a connection of its own on which the engine refuses every change. From its first statement to its end a request sees
  one state of the database, tables included. It never sees a part of a change, and whoever has the answer to a change sees it in
  every later request.
- These are shared and count for all workers together: the memory of all values (512 MiB), connections, files on their way,
  requests per minute, the passwords that are checked, sessions, and the counts of wrong passwords. Asking whether a try is allowed and
  counting it is one step.
- A file is read and written as a whole. Lines of the log and of the audit are whole, and the events of one request that are written
  after it stand together. Those that had to be written before (section 8) can stand further up; in JSON the name of the request joins them. `time.monotonic` counts from one start for all.
- A request that is doomed, or a fault in one worker (R099, answered with 500), stops nothing else. A worker that had a fault is
  replaced by a new one. If that is not possible, or the log cannot be written, the whole server ends.

**Aside.** A route with POST and a tool that say `aside` may ask other servers with the functions of 14.4 and change nothing here. They are for answers that take long, such as those of a model (14.18), so that neither the
pages nor the changes wait for them.

- Whatever can change something of the program is B012, also in the guard of the route, and R020 at run time: `db.exec`, `fs.write`, `fs.append`, `upload.save`, `exec`, `net.send`, `mail.send` and `account.*`. A change is
  another request. A route with another method than POST or with `upload` is B001 (J001).
- All checks of a POST hold: forged requests, `Host`, guard, log-in, `fresh`, `json`, and the labels.
- Such requests are answered by the workers, by half of them at most at the same time and by one at least. Up to 16 more wait in a row of their own, and the next one is answered with 503. The first half of the workers never waits
  for them. With one worker they have their turn in the row of the changes.
- Before each request to another server the state of the database is let go, and what the program did so far is on record (section 8), also if the server is killed while it waits. So what a program sees before and after it can differ, and the database does not have to keep an old state meanwhile.

**Jobs.** `every "10m" => clean` and `daily "03:00" => report` in the entry module run a function by themselves.

- The time after `every` is a whole number without a leading zero and `s`, `m`, `h` or `d`, from 10 seconds to 365 days, counted from the
  moment at which the server begins to serve. The first run is after that time. `daily` has a time from `00:00` to `23:59` in UTC.
  Anything else is B001.
- The function is `fn()` without a result (B040). Two jobs with the same time and function are B005. A program has at most 100 jobs,
  and it has jobs only if it has routes or tools (B001), because without them it ends after `main`.
- Jobs run in the row of the requests that change something, each with its own values and fuel. If several are due, the one that has
  waited longest runs first, and a request that waits comes between two jobs.
- A job whose time came while something else ran is run late. One that was missed several times runs once. What was missed while the
  server was not running is not made up for. A clock that goes back by less than a day runs no job twice.
- What a job changes in the database is kept if it ends, and undone if it is doomed. A doomed job is written to the log, and the next
  one runs at its time.
- **Labels.** A job has no request and no visitor, so nothing in it has the labels of 6.5 that belong to one. It sees and changes the
  records of everyone, as `main` does, and B035 does not apply to it. A function that a job and a route both use is checked for each of
  them. What it reads from the database, a file or another server is {U} as everywhere, and all other rules hold.

**Artifact.** `routes` beside `modules` is a list of `{ "method", "path", "handler": "<module>.<function>" }`, each with one
of `"public": true`, `"guard": "<module>.<function>"` and `"login": true`, with `"shared": true` only beside the last
two, with `"aside": true` only in version 10 and for a POST without `upload`, with `"upload": true` only in version 10 and for POST and PUT, and with `"json": [<shape>]` only in version 10, for POST, PUT and PATCH, and not beside `upload` (14.16), and with `"live"` only in version 10 and as 14.15 says. `login` beside `modules` is `{ "path", "account", "page" }`. The judge refuses any other form, two routes that meet, a
route that takes a request of the log-in, and a `login` route without the log-in (J001); a function that does not exist,
that is private to another module or that takes another number of parameters (J004); and routes in a program whose entry
module does not declare `http.serve` (J006). `http.serve` without routes and a log-in without a route are declared for
nothing (J009). `jobs` beside `modules` is a list of 1 to 100 `{ "every": "10m", "handler" }` or `{ "daily": "03:00", "handler" }`. The
time is written in one way, with the largest unit that fits. The judge refuses any other form, a job that stands there twice and
jobs without routes and tools (J001), and a function that does not exist, is private to another module or has parameters (J004).

**Audit.** `job.begun` before a job runs, and then `job.ended`, or `job.doomed` with code and reason. All three have `job`, such as
`every 10m`, and `handler`. `http.request` with method, route and status; `http.refused` with status and reason. Neither has the path, the
query or a header, which can hold personal data. They are written before the answer is sent. `db.undone` says that the
changes of a doomed request or job were undone, and `fs.undone` that its `files` were removed, and how many of them could not be
(`left`). `login.ok`, `login.failed` and `login.slowed` have the name only if there is such
an account, because people sometimes type a password into the wrong field. `login.ended` has the name and the reason. An
`http.request` from the script of a live page also has `live`, which is `page` or `refresh`.

### 14.4 Requests to other servers

```
needs net("https://api.example.com"), net.key("https://api.example.com Authorization: Bearer <API_KEY>")

let r = http.get("https://api.example.com/users/{id}?q={q}")
if r.status == 200 { let user = json.parse[User](r.body) }
```

- A `net` grant is `scheme://host[:port]`. A grant that is only a name allows `net.send` of Part A, which stays simulated,
  and nothing else.
- The URL is a template. Scheme, host and port MUST be literal text (B020) and in the manifest (B011, R020). Each hole is
  one piece of a URL (6.4); an empty one in the path is R040.
- The result is the built-in struct `Response { status: Int, body: Str }`, all {U}. The body of `http.post` is Str, Json, or
  a form as `Map[Str]`, which sets the content type.
- The runtime resolves a name once, checks every address and connects to one of those. If any is loopback, private,
  link-local, shared, multicast or reserved, also inside an IPv6 address, the request is R020. Only a grant that has the
  address itself, such as `http://127.0.0.1:9000`, allows it.
- Redirects are not followed; the program gets the 3xx status. TLS and the check of the certificate cannot be loosened, and
  `http://` needs a grant that says so. Proxy settings of the environment are ignored.
- Limits: 10 seconds to connect, 30 in all, 1,000,000 characters of response (R012), 10,000 units of fuel for each request.
- **Keys.** `net.key("<origin> <Header>: <text with one <SECRET_NAME>>")` tells the runtime to add this header to every
  request of the module to that origin. The program never holds the key, and no other origin gets it. The origin is https,
  or a literal loopback address, and MUST be in `net` too (B011). Headers that the runtime sets itself are B011. A key in
  the response is R030, and a key that is not provisioned is R050.
- **Fixed headers.** `net.header("<origin> <Header>: <text>")` tells the runtime to add this header to every request of the module to that origin, for services that want to know a
  version. The origin MUST be in `net` too, and each header is set once for an origin, by `net.header` or `net.key` (B011). Headers that the runtime sets itself, and headers that are named
  like a secret (6.5), are B011; the latter belong into `net.key`. One for an origin to which no request goes is B013. The text stands in the program for everybody to read.
- **Servers that fail.** `http.try_get` and `http.try_post` follow every rule of `http.get` and `http.post` and give
  `Option[Response]`. The result is `none` where the other two are R050 because of the server: its name is not found, it cannot be
  reached, it takes too long, its certificate is not valid, or what it sends is no valid, whole, uncompressed answer in UTF-8. The
  program is not told which of these it was. Everything else stops the program as before: R020, also for a private
  address, R030, R031, R040, R012 for an answer that is too large, and R050 for a key that is not provisioned and for every
  request in `doom test` (2.5). A status such as 500 is an answer. After `none` a server may still have done what a POST asked for.
- `Request` and `Response` cannot be the name of a struct of the program (B005).
- Audit: `http.send` with method, origin, names of the keys and bytes; `http.reply` with address, status and bytes;
  `http.failed` with origin and reason where `http.try_get` or `http.try_post` gives `none`. The reason is a fixed text.

### 14.5 Records for the operator

`log(x)` writes one line to stderr, whatever the text of x contains, in the form of 13.6 or as `log
{"message":"...","module":"...","time":<milliseconds>}`. Secrets are redacted. Line breaks, control characters and
characters that show nothing or change the direction of writing are escaped, so a visitor can neither begin a new record nor
control a terminal. A message is cut after 8,192 characters, and `cut` then says how many are missing. Audit: `log`, without
the text.

### 14.6 Files and patterns

Section 8 has the rules. Files are opened from the granted directory and never by a path that was checked before. `expect`
uses an engine that takes linear time.

### 14.7 Ids

`Id` is the type of references to records (6.6): a UUID of version 4 (RFC 9562), of which 122 bits come from the random
source of the system.

- `id.new()` makes one. `id.parse(s)` reads one from text and gives `Option[Id]`. Other versions of UUIDs are `none`,
  because they hold the time or a name.
- An `Id` can be compared with `==`, has a text form, can be a SQL value and a field of `db.query[S]` and JSON, and has no
  arithmetic and no order. A column of this type that holds anything else is R004, and in JSON it is R040.
- `Id` cannot be the name of a struct (B005).
- `==` on two ids takes the same time wherever they differ, as for all strings.

### 14.8 Texts and lists

These functions have no effect and need no capability. `T` is any type, and positions are Int, begin at 0 and count
scalar values or items.

| Built-in | Result | Behaviour |
| --- | --- | --- |
| `text.split(s, by)` | List[Str] | the parts between each `by`; one part if there is none. An empty `by` is R040 |
| `text.join(l, between)` | Str | the items of a List[Str] with `between` between them |
| `text.url("/orders/{x}")` | Str | the address of a page of this server, for a link that another function makes; see below |
| `text.trim(s)` | Str | without space, tab, line feed, carriage return and form feed at both ends |
| `text.lower(s)`, `text.upper(s)` | Str | changes the letters A to Z and a to z only |
| `text.contains(s, part)`, `text.starts_with(s, part)`, `text.ends_with(s, part)` | Bool | an empty `part` is always found |
| `text.find(s, part)` | Option[Int] | the position of the first `part` |
| `text.decimal(s, places)` | Option[Int] | the decimal number s in units of 10 to the power of -places: `("12.345", 2)` is 1235. `none` if s is none or out of the range of Int. `places` is 0 to 18, else R040 |
| `text.replace(s, old, new)` | Str | every `old` from the left, without overlaps. An empty `old` is R040 |
| `text.slice(s, from, to)` | Str | from `from` up to but without `to`; R002 unless `0 <= from <= to <= len(s)` |
| `list.slice(l, from, to)` | List[T] | the same for the items of a list |
| `list.reverse(l)` | List[T] | |
| `list.sort(l)` | List[T] | List[Int] or List[Str] (B040, R004), smallest first; texts by scalar value; equal items keep their order |
| `list.contains(l, x)` | Bool | compares like `==`; `x` is Int, Bool, Str or Id, or of an enum whose variants hold nothing (B040, R004) |
| `list.range(from, to)` | List[Int] | `from` up to but without `to`; empty if `to <= from` |
| `text.repeat(s, n)` | Str | s n times. A negative n is R040 |
| `text.pad(s, width, with)` | Str | s with the character `with` on its left until it has `width` characters; s if it has as many already. R040 if `with` is not exactly one character or `width` is negative |
| `text.pad_end(s, width, with)` | Str | the same with the character on its right |
| `text.count(s, part)` | Int | how often `part` is in s, from the left and without overlaps. An empty `part` is R040 |
| `text.line(s)` | Str | s on one line: the characters that `print` may not write beside others (section 8), written as it writes them |
| `text.lines(s)` | List[Str] | the lines without their ends, which are LF or CR LF. The end of the last line may be missing. An empty text has no line |
| `list.sum(l)` | Int | all items of a List[Int] together, 0 for none. R001 if the sum is out of range, whatever the order of the items |
| `list.min(l)`, `list.max(l)` | Option[Int] | the smallest and the largest item of a List[Int], `none` for none |
| `list.unique(l)` | List[T] | each item once, where it first stands. The items are as for `list.contains`, and are compared like `==` |
| `list.index(l, x)` | Option[Int] | the position of the first item that is `x`, which is as for `list.contains` |
| `list.join(a, b)` | List[T] | the items of a, and then those of b. More than a list can hold are R012 |

- `text` arguments are Str. Html, Json and Id are B040 and R004: a part of a page is no page.
- `text.decimal` reads an optional `-`, digits, optionally a point with digits after it, and optionally an exponent as in JSON
  (`e` or `E`, a sign, digits). Digits are 0 to 9. White space, `+` in front, and a point without digits on both sides are
  `none`. It rounds to the nearest unit, and a half away from zero. The Int keeps the labels of the text, also U. So the number that a
  visitor sent is B042 and R041 where it could name a record (6.6).
- **Secrets.** A secret in any argument, also inside a list, is B036 and R038. A few calls would otherwise tell all of it, and
  how many parts there are says something too.
- **Labels.** The result, and each part that is new, has the deep labels of all arguments. Items of a list keep their own as
  well. `list.contains` drops *number*, like `==`. `list.index` keeps it, because in a list of all numbers the position of a number is
  the number.
- **Who is signed in.** The label *who* (6.5) becomes *personal* and *own*, also on a route that is `shared`. What was made from the name of a person need not be that
  name any more: `text.replace(user, user, x)` is only `x`. So a query or file name has to use the name as the server passed it,
  also on a route that is `shared`. An item that `list.slice`, `list.reverse`, `list.sort`, `list.unique` or `list.join` did not change keeps *who*.
- **Limits and fuel.** The limits of section 7 are checked before memory is used. Every 64 bytes read or written consume one
  unit of fuel, an item counts as 24 bytes, and sorting n items counts all of them about log2(n) times.
- Case and white space beyond ASCII are left alone. The answer then does not depend on a version of Unicode, and no letter
  turns into an ASCII one after a program looked for that.
- As with all groups of built-ins, a module cannot be called `text` or `list` (B005). A variable can.

- `text.url(t)` takes a template and not a text: it follows the rules of the target of `redirect` (14.3) for what the author writes (B020, R020), for a
  secret (B030, R030) and for the number of a record (B042, R041). Each hole is one encoded piece. Where `redirect` would stop because of a value, such
  as `..` as a whole part of the path, the result is `about:invalid` with the audit event `link.replaced`, as for an address in `html` (6.4). The
  result joins the labels of the holes, and *who* becomes *personal*, as above. It is not one of the functions that a contract can use,
  because it writes to the audit log. Runtime arity 2.

### 14.9 Days and times

A *moment* is an Int, the milliseconds since 1970 that `time.now()` gives. Everything is in UTC, and the years are 1 to 9999. These
functions have no effect and need no capability.

| Built-in | Result | Behaviour |
| --- | --- | --- |
| `time.text(ms)` | Str | `2026-12-30T14:05:09Z`. What is less than a second is left out |
| `time.day(ms)` | Str | `2026-12-30` |
| `time.parse(s)` | Option[Int] | the moment that s stands for, below; `none` for any other text |
| `time.parts(ms)` | Time | the built-in struct `Time { year, month, day, hour, minute, second, weekday }`, all Int. Weekday 1 is Monday |
| `time.of(year, month, day)` | Option[Int] | the beginning of this day, or `none` if there is no such day |
| `time.format(ms, form)` | Str | the moment in a form that is a plain literal (B020), below |
| `time.add_months(ms, n)` | Int | the same time of the same day n months later, or earlier if n is negative. Where the month has no such day, it is its last day |

- A moment outside of the years 1 to 9999, as an argument or as the result of `time.add_months`, is R040.
- `time.parse` reads a day, `YYYY-MM-DD`, which is its beginning, and a moment as RFC 3339 writes it: a day, `T`, hours and minutes,
  optionally seconds, optionally a point and digits after the seconds, and `Z` or an offset `+hh:mm` or `-hh:mm`. Nothing else is read: no
  small letters, no space for the `T`, no moment without an offset, no hour 24, no leap second and no day that does not exist. Digits after
  the third one behind the point are ignored.
- A form consists of `YYYY`, `MM`, `DD`, `hh`, `mm`, `ss`, `M` and `d` for a month and a day without a zero in front, `MMM` (`Jan` to `Dec`), `ddd` (`Mon` to `Sun`), spaces and the punctuation of ASCII.
  Any other letter or digit, letters of another number such as `YY` or `D`, and a form without any part of a date are B021. The text of the form in an
  artifact MUST have the label {} (R031), and one that is not valid is R040.
- Secrets, labels, who is signed in, and fuel are as in 14.8. So a moment that a visitor sent as text is untrusted.
- `Time` cannot be the name of a struct (B005).

### 14.10 Uploads

```
module gallery
needs http.serve("8080"), fs.write("pictures/")

route POST "/pictures" public upload => add

fn add(req: Request, files: Map[Upload]) -> Answer {
    match files["photo"] {
        some(photo) => {
            let id = id.new()
            if upload.kind(photo) == "png" && upload.save(photo, "pictures/{id}.png") { return redirect("/") }
        }
        none => {}
    }
    return not_found(html("<p>This is no picture.</p>"))
}

fn main() {}
```

`files` has each file under the name of its field. `Upload` is a built-in type without a text form, without JSON and without `==` (B040,
R004), also inside of other values. Only the runtime makes one. The program never holds the bytes. `Upload` cannot be the name of a
struct (B005).

| Built-in | Result | Behaviour |
| --- | --- | --- |
| `upload.name(f)` | Str | what the visitor calls the file. It can be anything, also a path |
| `upload.size(f)` | Int | the number of bytes |
| `upload.kind(f)` | Str | what the file is by its first bytes: `png`, `jpg`, `gif`, `webp`, `avif`, `ico`, `mp3`, `mp4`, `webm`, `woff2`, `pdf` or `zip`, or `""` |
| `upload.text(f)` | Option[Str] | what is in the file, or `none` if it is not UTF-8, is longer than a text can be, or has control characters other than tab, CR and LF |
| `upload.save(f, path)` | Bool | stores the file. Needs `fs.write` |

- **Kinds.** What the visitor says about the kind counts for nothing. Nothing in the first bytes tells plain text from a page, so `txt`, `csv`
  and `json` have the kind `""`, and so has `svg`, which is a document that can hold a script.
- **`upload.save`** has every rule of `fs.write` for the path (6.2, 8, B030, B035, R037) and is on record as `fs.write`. It stores a file
  only if `file` would send one of this name (14.3) and if the ending says what `upload.kind` says, where `jpg` and `jpeg` are the same;
  otherwise it is R040, or B021 if the ending stands in the source. So a page, a script, an `svg` or a text is never stored this way, and
  no picture that is something else. A file or folder that has this name already stays as it is, and the answer is `false`. To ignore the
  answer is B041. It is a change like `fs.write`, so B012 and R020 apply.
- **If the request is doomed later**, the files that it stored are removed again. A program that is killed between the two can leave one
  behind, and other requests can see a file before its request is finished.
- **Labels.** Everything about a file has the label that a field of the form of this route has (6.5), so it is untrusted and, behind a guard or
  the log-in, *personal*. A file in a field named like a secret is secret: it cannot be stored (B030, R030) or read as text (B036, R038).
  The answer of `upload.save` has the label U.

**The form.** The body MUST be `multipart/form-data` (RFC 7578); anything else, also a compressed one, is 415. What two readers could understand
differently is 400:

- a `Content-Type` of the request that is not exactly `multipart/form-data; boundary=` and 1 to 70 letters, digits and `'+_-.` without
  quotes, with at least one letter or digit;
- a body that does not begin with the first boundary line or does not end with the last one and at most one CR LF, a line that does not end in
  CR LF, a space after a boundary, and the text of the boundary line anywhere else in the body;
- a part without exactly one `Content-Disposition: form-data` with a `name` in quotes that is not empty, with more parameters than one
  `filename` in quotes, such as `filename*`, or with a backslash or control character in one of them;
- any other header of a part than `Content-Type`, so also `Content-Transfer-Encoding`; a `Content-Type` of a part with a charset, of a
  `multipart` or `message` type, or of a field that is no file; and a field named `_charset_`;
- a name that appears twice, whether for fields or for files. So a field with several files is refused.

A field without a `filename` goes into `req.form`, with the rules that forms have (14.3). A file with an empty name and without content is a
field in which nobody chose a file, and is left out.

Limits: 16 MiB for the whole body, or what the operator allows if that is less than usual (13.5), 20 parts, 2 KiB for the lines before a part (400), and
4,000,000 bytes for all ordinary fields together (413). The time for a request is that of every other one. All bodies with files that are being read or
answered have at most 128 MiB together. Of these each takes what has arrived and, for what comes next, at most 64 KiB or an eighth of that; beyond that the answer is 503, and requests without files
are not affected. The files count as memory of the request.

### 14.11 More on files

Each of these has every rule that `fs.read` or `fs.write` has for the path (6.2, 6.5, 8), and is on record under that name.

| Built-in | Result | Capability | Behaviour |
| --- | --- | --- | --- |
| `fs.exists(path)` | Bool | `fs.read` | whether there is a file that `fs.read` could open. A folder is none |
| `fs.list(folder)` | List[Str] | `fs.read` | the names of the files in this folder, sorted by scalar value. Folders, links, names that begin with a point and names that are no text are left out. R012 for more than a list can hold, and R050 if there is no such folder |
| `fs.lines(path, from)` | List[Str] | `fs.read` | at most 10,000 lines, beginning with line `from`; the first one is 0 |
| `fs.append(path, x)` | | `fs.write` | adds the text form of x to the end of the file, which is created if needed |

- The results have the label {U}. `fs.append` is a change like `fs.write` (B012, R020).
- `fs.write` and `fs.append` store a text as it is, because a file may need its line breaks. In a file with a record on each line, each value from outside goes
  through `text.line` (14.8), or a visitor writes records too.
- `fs.lines` gives fewer lines if they are long: it stops after 16 MiB. An empty list means that there is no line `from`, and it is the only
  sign of the end. Lines end as in `text.lines`, and invalid bytes are replaced. A line that is longer than a text can be is R012 when it would be
  given, a negative `from` is R002, and a file above 1 GiB is R012.
- `fs.lines` remembers where the next line begins, so a loop that goes on with `from + len(lines)` reads each part of the file once. If
  the file only grows meanwhile, every line comes once. It counts again from the beginning if another file has this name, if the file became shorter, or if it was
  changed and did not grow, as the system tells by its number (on Windows by the time it was made), its length and the time of its last change; and whenever a digest shows that the 16 KiB up to that place
  are not the same.
- If the file grew, or was changed less than two seconds before it was looked at, nobody tells whether something before that place changed too. Then `fs.lines` compares digests of 64 KiB each
  time: the first 16 KiB, the last, and two in between, going on through the file from call to call. So one thing can go unnoticed for some calls: another program
  changes a file above 64 KiB in the middle, so that lines begin at other places, while the file also grows. On Windows a program can also set the time of a file back. What the program itself writes with
  `fs.write` is always noticed.
- For `fs.lines` a `from` that comes from the request counts like a part of the name (B035, R037), and a secret one is B036 and R038. But a name that uses the
  request has to say by itself who is signed in: that a `from` does is not enough (B035, R037).
- `fs.append` writes all of the text or, if the system reports an error such as a full disk, takes back what it wrote, as far as the
  system allows. It makes no file longer than 1 GiB (R012).
- Every 64 bytes that are read, written or passed over consume one unit of fuel, and so does each entry of a folder.

### 14.12 Migrations

```
program   = "module" IDENT { needs } { ... | migration } ;
migration = "migrate" PLAIN "{" "db.exec" "(" PLAIN ")" { "db.exec" "(" PLAIN ")" } "}" ;
```

```
migrate "001 customers" { db.exec("CREATE TABLE customers (id TEXT PRIMARY KEY, name TEXT NOT NULL)") }

migrate "002 emails" { db.exec("ALTER TABLE customers ADD COLUMN email TEXT NOT NULL DEFAULT ''") }
```

Each migration runs once for a database, in the order of the source, before `main` and before any request or job (14.3). `migrate` is a name like any other in
every other place.

- **Only statements.** A migration holds `db.exec` with one literal text each and nothing else (B020): no hole, no call, no input, no secret. So its text
  alone decides what it does. An artifact holds it as data, `"migrations": [ { "name": "...", "statements": ["..."] } ]`, and no code.
- Migrations stand in the module that is run (B001), which needs `db` (B010, J006, R020). A program has at most 1,000 of them with 1 to 1,000 statements
  each. A name is unique (B005), has 1 to 100 characters and only letters, digits, blanks and `._-+,()&:/` (B001, J001).
- **All or nothing.** Each one runs in a transaction of its own that begins with a lock, and is written down in the same transaction. If a statement
  fails, nothing of this migration stays, the program ends with the code of the statement, and `main` does not run. Two servers that start together with one
  file do not run it twice: the second one waits, up to two minutes, and reads the record again.
- A statement has the rules of section 8, those for numbered records (B042, R041) included. Each migration has 50,000,000 units of fuel of its own.
- **What ran stays.** The record holds the name and the SHA-256 of the statements of each migration, in order. If it is not the beginning of
  what the program has, because one was changed, left out, renamed, reordered or put in between, the program ends with R046 before anything is changed. A
  program without migrations does not look at the record.
- The record is the table `_doom_migrations`. No program reads, changes, makes or renames a table whose name begins with `_doom_`, in whatever
  spelling, also by way of a trigger or a view (R050). Other tools that open the file can: it is a record against mistakes, and no protection from
  somebody who can write the file.
- Each one that ran is on record as `db.migrated` with its name as `migration`. `doom test` runs the migrations of the program for every test.
- `doom deploy` runs those that are missing on empty tables of the same form as those of the server, and refuses what does not fit, what R046 would
  stop, and a `NOT NULL` column without a `DEFAULT` for a table that has rows (J012).

Acceptance: `conformance/data.json`.

### 14.13 E-mail

```
needs mail("smtp.example.com")

if !mail.send(user, "Your order", "It is on its way.") { log("too many mails") }
```

| Built-in | Src | Run | Capability | Static rule and result label | Runtime behaviour |
| --- | --- | --- | --- | --- | --- |
| `mail.send(to, subject, body)` | 3 | 3 | `mail` | below; result ignored is B041; {} | hands a mail over; false if there is too much mail |

**The server.** `mail` has exactly one parameter in each module (B001, J004): `host` or `host:port` in lower case, with ` starttls` after the port if
the connection begins in the clear. Without a port it is 465, encrypted from the start (RFC 8314). 587 is always `STARTTLS`, and any other port only
with the word. Port 25, 465 written out, the word beside 465 and 587, and every other form are B011 and J004.

- The secrets `MAIL_USER` and `MAIL_PASSWORD` sign in at the server, and `MAIL_FROM`, or else `MAIL_USER`, is the address that mail comes from, with
  or without a name as in `Notes <notes@example.com>`. No program sees them. If one is missing or empty, or the address is none, the program ends with
  R050 before `main` runs. For a deployment they are secrets that the program declares (13.5).
- Nothing is said in the clear but `EHLO` and `STARTTLS`. If the server does not offer it, the mail is given up. What came along with the answer to
  `STARTTLS` ends the connection, and what was said before counts for nothing afterwards. TLS, the check of the certificate and the rules for
  addresses are those of 14.4. `--mail-roots FILE` names the authorities that count for mail instead of the usual ones, for a server inside of a
  company. Nothing loosens the check.
- The runtime signs in with `AUTH PLAIN` or `AUTH LOGIN`, and only after the server has proved its name. An answer has at most 16 KiB and 100 lines,
  each with the same code. One try takes at most 30 seconds. Nothing that the server says reaches the program, the log or the audit.

**What is in a mail.** `to`, `subject` and `body` are Str; `body` may be Html, and any other text form.

- An address is one plain address of ASCII characters, `local@domain` with at least one dot in the domain, of at most 254 characters. Names around it,
  quoted parts, several addresses and addresses of a computer are refused: B021 in a literal, R040 at run time. It is written in small letters.
- A subject is one line of 1 to 200 characters without control characters and characters that show nothing or turn the direction of writing (B021,
  R040). A body has at most 100,000 characters (R012).
- The runtime writes the headers, and no program can add one. What is not plain ASCII in a header is written in encoded words (RFC 2047), and the body
  as quoted-printable. A line of a mail that begins with a dot gets another one.

**Who gets it.** These are checked by the compiler and again by the runtime:

| | Build | Run |
| --- | --- | --- |
| A secret in any part | B030 | R030 |
| `to` has U and is not the name of who is signed in, or comes from the request, also after `expect` | B031 | R032 |
| `to` is that name, but not written as an address is: with a capital letter it could be somebody else | | R037 |
| `to` is not that name, and any part is *own* (6.5) | B035 | R037 |
| A GET route that sends | B012 | R020 |

- The name itself has *who* and not *personal* (6.5): `"{user}:{x}"` is not it.
- So `mail.send(user, ...)` may hold everything, and a mail to an address in the source or to one that passed `expect` holds nothing of a person.
  `personal.share(text)` is the word of the author that somebody else may see this text (14.18).
- What this cannot find: whose address `expect` accepted, and personal data that a job, `main` or a `shared` route reads.

**On its way.** A mail is handed over when the request, job or `main` that wrote it has ended well. If it is doomed, none of its mails is sent. A
thread of its own hands mail in, one after the other, so that nobody waits for the server of somebody else.

- Limits: 5 in an hour and 20 in a day for one mailbox, 1,000 in an hour and 10,000 in a day for a program, and 140 that wait. Beyond them the answer
  is false. Links and notices of the runtime (14.14) have 30 places each, so that no kind of mail keeps out another. For these counts a mailbox is an address without dots and without what follows a `+` before the `@`. The counts begin with the first mail
  and with each start of the program.
- A try that fails because of the server or the connection, or with a code of 400 to 499, is repeated after 2 seconds, 1 minute and 10 minutes. When its
  time has come, it takes turns with new mail. A code
  of 500 to 599, a missing encryption and a private address (14.4) end it at once. If the server broke off after it had taken a mail, the mail can
  arrive twice, with the same text and another `Message-ID`.
- Mail waits in memory and never on a disk. What waits when a server is killed is lost; a stop hands it in first (13.6).
- A program without routes waits for its mail before it ends, with tries after 2 and 10 seconds. If one is given up, it ends with R050.
- `--mail-folder DIR` writes each mail into a file in this directory instead, and needs no secrets. It is R020 for a server that others can reach
  (`--host`, `--listen` with another address than of this computer) and for a directory that the program can reach.
- In `doom test` a mail is checked and counted, and not sent.
- Each mail consumes 1,000 units of fuel, and one more for every 64 bytes of its body.

**Audit.** `mail.send` with host and bytes, and `mail.refused` with the same where the answer is false. `mail.sent` with host and
number of tries, and `mail.failed` with a fixed reason, which is also written to the log. None names a person or shows a text.

### 14.14 Accounts

```
login "/login" accounts second_factor mail "https://notes.example.com" open => frame

route POST "/leave" login fresh "5m" => leave

fn frame(title: Str, form: Html) -> Html { ... }
```

With `accounts` the runtime keeps names, password hashes and second factors, and answers more pages than with a function that finds a hash (14.3).
Everything that 14.3 says about the log-in, its sessions and its counts holds for both. The words stand in this order (B001). `frame` gets a title
that the runtime writes, with the label {}, and a form with {U, *private*, *own*} (B040): some forms have the name and the sessions of the person who sees
them, so a form reaches no model (B045) and no mail to somebody else (B035). At run time every form is *private* and only those are *own*, and the form is a mark
(14.3). The function can also be `fn(page: account.Page, title: Str, form: Html) -> Html`, to know which page it makes. `account.Page` is an enum of the runtime with the
variants `SignIn`, `Again`, `Account`, `Password`, `Factor`, `Mail` and `New`, for the log-in itself and the pages below. They have this order, and a new one comes last. The title is there for people
and can be another one in a later version. The module needs `db`, and with `mail` also `mail` (B010, J006), which are in
use then.

**Where it is kept.** In the tables `_doom_accounts`, `_doom_codes` and `_doom_links` of the database of the program, which no statement of a program
reaches (14.12). They are made after the migrations and before `main` runs. In a database in memory the accounts end with the program.

- A name is kept in one form: without spaces at its ends and in small letters. It has 1 to 256 letters, digits, spaces and `.,_-+'@`, and no two
  spaces in a row. With `mail` it is an address (14.13).
- Two names should not look the same. Letters that show nothing (Unicode: default ignorable) are none in a name. Neither are other ways to write a
  letter: wide, mathematical, circled, raised and small capital ones, ligatures, single parts of a Korean syllable. The letters of one word are of one script, or of
  Latin and Chinese together with one of Japanese, Korean and Bopomofo. In a whole name there is one at most of Latin, Greek, Cyrillic, Armenian, Cherokee, Coptic and
  Lisu, whose letters look alike. So `team ישראל` can be a name, and `аnn` with a Cyrillic `а` cannot.
- A name is brought into the normal form C of Unicode, so `é` is one letter however it was typed. Three more pairs that look the same become one: two `เ` become `แ`,
  a circle and an `า` become `ำ`, both also in Lao, and the double letters of Yiddish become two letters.
- Marks belong to names: `मुद्गल`, `ลิ้ม`, `தமிழ்`, `مُحَمَّد`, `מֹשֶׁה`. A mark stands behind a letter of its own script, never first, nor behind a space, a sign or a digit, and
  there are at most five behind one letter. After one letter their steps go up: a dot that makes another consonant, letters that join, vowel, tone or end of the
  syllable. So no mark is there twice and there is one order. Only the letters that Tibetan writes below others, at most three, stay in the order in which they
  were typed, which one sees. A sign for a vowel does not stand behind a letter that is a vowel, because the
  two look like another vowel. A letter of Latin that has nothing above it can have one of the tones U+0300 to U+0304 and U+030C, as in `ọ̀`; any other mark that is
  not part of a letter of its own is refused, such as a stroke through an `l`. In scripts that annex 31 of Unicode does not recommend, a letter has one mark
  at most.
- The two joiners show nothing themselves, so they stand only where everybody sees what they do. U+200C stands between two letters of Arabic that would
  join without it, as in `علی‌رضا` (RFC 5892, appendix A.1), and between a virama and a consonant in Telugu and Kannada. U+200D stands in
  Sinhala between a virama and `ය` or `ර`, as in `ශ්‍රී`. Elsewhere, also in Devanagari, a font may show no difference, and they are refused.
- What this does not find: words in which every letter is of one script and looks like one of another, and letters of one script that look alike, such as the two
  forms of `ی` in Arabic.
- The handlers get this form as `user`. It does not change.
- Sessions and links hold on to a digest of the password hash and the secret of the second factor. If either changes, they are over.

| Built-in | Src | Run | Capability | Static rule and result label | Runtime behaviour |
| --- | --- | --- | --- | --- | --- |
| `account.create(name, password)` | 2 | 2 | `db` | S in name is B030, a password in the source B033; label of name, and *who* becomes *personal* | `some` of the name in its one form, or `none` if there is such an account or it cannot be a name; hashes as 14.2, also for a name that is taken |
| `account.invite(address)` | 1 | 1 | `db` | S is B030; a Bool, {} | a link for an address without an account; false if there were too many, or if it is no address (below) |
| `account.remove(name)` | 1 | 1 | `db` | S is B030; *personal* is B035 (R037), also beside *who*, and so is a name of who is signed in that is not in its one form (R037); no value | removes the account, its codes and its links; its sessions end |

All three are changes (B012, R020), undone with a doomed request, B003 in a program without `accounts`, and R020 there if an artifact has them.
`account.invite` also needs `mail` in the log-in (B003, R020). In `doom test` the tables are made when they are needed, and nothing is sent.

**Pages of the runtime.** Below the path of the log-in. A route that would take one is B005 (J001). None of them runs code of the program but `frame`,
and none shows again what was typed. A page of `frame` without the form is R034: somebody would not see what is shown once. All that a POST changes needs a
request from the same site (14.3).

What people type has names that count as names of secrets (14.3): `password`, `passcode`, `new_password`, `again_password` and `link_token`. The page with a new
key or with recovery codes loads nothing, not even a picture: its policy has no `img-src`, so a style that reads the page has no way to send
anything. These two stand in no attribute but as the shape of the QR code.

| Path | There with | For |
| --- | --- | --- |
| `again` | `accounts`, or a route with `fresh` | the password once more |
| `account` | `accounts` | the own sessions, each with the time of its log-in and its last use and never with its token |
| `everywhere` | `accounts` | POST: ends all sessions of the person, and forgets their known browsers |
| `password` | `accounts` | a new password for whoever gives the old one. All sessions end, and a new one begins here |
| `factor` | `second_factor` | sets up, replaces or ends the second factor, and makes recovery codes. Needs a password of the last 5 minutes |
| `mail`, `new` | `mail` | asks for a link, and chooses a password with it |

`--trace` (2.14) shows no password that `account.create` is given, whatever the program calls it, and none of the keys, codes and links of the runtime.

**`fresh`.** `route ... login fresh "5m"` answers only if the password was given for this session not longer ago than that, from `10s` to `8h`,
written as in 14.3 (B001). Otherwise the visitor is sent to `again`, and from there back to the page that they asked for, or for another method than
GET to the page of this server in `Referer`; the request itself is not repeated. Every right password begins a new session, so the age of a session is
the age of its password. `fresh` stands behind `shared` and before `upload`.

**Second factor.** Codes of six digits that change every 30 seconds (TOTP, RFC 6238), with a secret of 160 random bits. With `required` a person who
is signed in and has none is sent to `factor` from every route.

- The secret is shown once, as text and as a QR code, to one session, for 10 minutes and at most 5 tries. It counts only
  when a code of it was typed. Every other session ends then, and this one gets a new token and keeps its age.
- Name, password and code are one form. All that can be wrong, a wrong name, password or code, a code that was used, and too many tries, has one
  answer with status 403, takes the same work and counts in the same counts (14.3).
- A code is right for its own step of 30 seconds and for one step before and after. The step of the last code that was used is stored, and only later
  ones count. So each code counts once, for requests at the same time and also if the clock goes back.
- Ten recovery codes with 80 random bits each are shown once, stored as SHA-256 with the name, and each replaces one code from the app. New ones end
  the old.
- **SHA-1.** The common apps know no other digest for these codes. HMAC-SHA-1 is not broken: the known attacks on SHA-1 find two texts with one
  digest, which helps nobody who does not know the key. The runtime has it for these codes alone, no built-in reaches it, and SHA-256 is used
  everywhere else. RFC 3174, RFC 2202, RFC 4226 and RFC 6238 have the vectors that an implementation MUST pass.

**Links.** One mechanism for a lost password, for joining and for invitations, each of which proves that somebody reads the mail of an address.

- A link holds 256 random bits. The tables hold their SHA-256, the address, the digest of the account as it was, the time, and how long it is good: an
  hour if somebody asked for it, three days for an invitation. It counts once, and only while nothing about the account has changed. Setting a
  password ends all links of the account. A link whose time lies in the future is over, because the clock went back.
- `mail` gives every request the same answer. Only after it is sent, the runtime looks for an account, makes and stores a link, and writes the mail if
  there is an account, or if the log-in says `open`. Otherwise it stores a link that nobody gets to know, so that the work for the next request is the
  same.
- Nobody can use up the links of somebody else. What counts is a link that is really sent: 3 in an hour and 10 in a day for the address of an account,
  the same for a mailbox (14.13) without one if the log-in says `open`, and for all of each kind together 100 and 50 in an hour, and ten times that in a
  day. A browser on which this person signed in before has limits of its own, 3 and 10, and 50 and 500 for all of them.
- One network may ask 30 times in an hour and 100 in a day, and for one address 3 and 6 times, whether or not there is an account. A network
  is an IPv4 address or the first half of an IPv6 address. An address of this computer or of a private network can be that of a proxy and says
  nothing, so there is no such limit for it, unless the operator named the proxies (13.6). Behind a proxy the address is the one that it gives.
- For invitations a mailbox counts in any case, 3 in an hour and 10 in a day, and 200 and 2,000 for all. `account.invite` answers false beyond them, and true
  if there is an account already, so the answer does not tell that.
- What is beyond a limit is on record, and the visitor gets the same answer.
- The link begins with the text after `mail` in the source, an origin with `https://`, or with `http://` for this computer, in the form without its
  usual port (B001, J001). Nothing in a request has any part in it. With `--mail-folder` it is `http://localhost` and the port of the program.
- `GET new?token=...` changes nothing. It moves the token into the cookie `__Host-doom-link`, for 15 minutes and with the attributes of the session,
  and leads to `new` without it. So no page and no `Referer` has the token. The program does not see the cookie.
- The page `new` holds SHA-256 of `page:` and the token in `link_token`, and a password counts only for the link of the page on which it was typed. Another
  site can open another link in the browser of somebody who is typing; without this, their password would go to that account.
- A link sets a password and does not sign in. The second factor stays. This browser is known from then on (14.3), so nobody is locked out who can read
  their mail.
- With `mail` the runtime writes to a person when their password or second factor was changed, when they get new recovery codes, and when one of these was used. No
  limit drops such a notice: 3 in an hour go at once, and further ones are joined into one mail that goes when the hour is over. They count for each account
  alone. A stop (13.6) sends them at once. If the server ends in another way, what is not sent yet is lost.

What this cannot hide: whether a mail arrives at a mailbox that the attacker can read; how busy the mail server is; and the address of the page
`new?token=...` in the log of a proxy. Whoever reads the database finds the secrets of the second factor, which a server has to know, and no password,
link or recovery code. Whoever lost both the app and the codes needs somebody with access to the database.

**Artifact.** `login` is `{ "path", "accounts": true, "page" }` with `"second_factor": "allowed"` or `"required"`, `"mail": "<origin>"` and, only
beside it, `"open": true`. A route has `"fresh": "5m"`, in the largest unit that fits, only beside `"login": true`. The judge refuses any other form
and a route on a page of the runtime (J001), a page that takes neither two parameters nor three (J004), and `accounts` without the capabilities (J006). All of
this needs version 10.

**Audit.** `account.create`, `account.invite` and `account.remove` with `found`, without a name; `account.created`, `account.password`,
`account.factor` with `on`, `account.codes`, `login.recovery` with `left`, and `login.everywhere` with `sessions`, each with the name; `account.link`
with the name only if there is such an account, or with `refused`.

Acceptance: conformance cases for the attack each area prevents: `library.json`, `flaws.json`, `records.json`,
`secrets.json`, `text.json`, `library2.json`, `time.json`, `uploads.json`, `outside.json`, `server.json`, `files.json`, `people.json`, `people2.json`, `joined.json`,
`jobs.json`, `parallel.json` and `accounts.json`.
### 14.15 Live pages

```
route GET  "/orders"      login live       => orders
route POST "/orders"      login live       => add
route GET  "/queue"       login live "10s" => queue
```

A form, a link to the same page and the clock then change the page without a reload. One script of the runtime does it: it asks the
server for the same page as a browser would, and changes only what is different. Programs still cannot add a script, a handler of an event
or a header, and the page works in the same way without JavaScript.

- `live` stands last. It is for `GET` and `POST`, and a program with a live `POST` has a live `GET` (B001). A live route answers with Html
  or Answer; Json is B040. With a time, only for `GET`, the page also asks for itself: from `"10s"` to `"1d"`, written like that of a job (B001).
  On a route with `json` it is refused too, because a page sends forms (B001, J001).
- Everything else about the route stays: who may ask, the log-in, the rule for records, that a GET changes nothing, and the check for
  forged requests.

**The page.** A live `GET` that answers with Html, status 200 or 404, gets the script at the end of the page, and this policy in place of
that of 14.3. The digest is that of the script, so the browser runs these bytes and nothing else:

```
Content-Security-Policy: default-src 'none'; script-src 'sha256-...'; connect-src 'self'; require-trusted-types-for 'script'; trusted-types 'none'; style-src 'unsafe-inline'; img-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'
```

- A digest is stricter than an address: no other file of the server could ever be a script, and there is no request more. The
  script stands behind the text of the program, which ends between tags (6.4), so it cannot become part of anything else.
- With `trusted-types 'none'` a browser that knows them lets nothing on the page turn a text into markup or code, the script included.
- All other answers have the headers of 14.3 without a change: other routes, files, JSON, redirects, a live `POST` from a browser without
  the script, and every answer to the script itself.

**What the script asks.** Its requests have the header `Doom-Live`, which is `page`, or `refresh` if nobody did anything. A browser never
sends it for another site, because it would first ask the server, which allows nothing. The runtime decides before any code of the program
runs:

| The request has | Answer |
| --- | --- |
| another value, `refresh` with a method that changes something, or the header twice | 400 |
| `Sec-Fetch-Site` with another value than `same-origin` | 403 |
| a method that only reads, for something that is not a live route | 406 |
| a method that changes something, for something that is not a live route | 412. Nothing was run, so the script lets the browser send the form |

- The answer to a live route has `Doom-Live: ` with the method that was answered, and for a page with a time the seconds. It has no script.
  Only Html has this header, so the script knows a page of this program from a file, JSON and an error.
- If somebody is signed in (14.3), the answer also has `Doom-Session: ` with 8 hexadecimal digits, and so does the script element of a page in
  `data-session`. They are the beginning of a SHA-256 of the token of the session with a word of its own in front: the same as long as the session
  lasts, also after a restart, another one for each session, and no way back to the token or to a name.
- The header is taken out of `req.headers`: a program answers the script as it answers everybody.
- `refresh` does not count as a use of the session. A page that nobody looks at does not keep anybody signed in (14.3).

**What the script does with an answer.** It uses one only if it comes from the same origin, has the type `text/html` and the header, and
belongs to the last request. Anything else is loaded by the browser as a page of its own, such as the log-in after the end of a session,
or the question for the password before a route with `fresh` (14.14), from which the visitor comes back to the live page. If only the
clock asked, the page does not leave for that question: somebody may be typing. It stops asking until somebody uses a link or a form.

- **Another person.** If the mark of the session is another one than that of the page, or one of the two has none, the script empties all
  fields and loads the page as the browser would. Nothing that one person typed is there for the next.
- **A POST without a page.** Below the form stands what is known, and nothing is sent again. After a status it did not work: the text of the
  element with the id `live-failed`, or the number of the status. Without an answer, after 30 seconds, and after 502 and 504 nobody knows whether
  it was done: the text of the element `live-lost`, or one that says so. The script then asks for the page once more, so that the visitor sees
  how things are.

- The browser reads the answer as a document in which nothing runs. Scripts, handlers of events, `srcdoc` and addresses that are not
  `http`, `https`, `mailto` or `tel` are removed from it, and the policy would stop them too. The script never makes markup out of a text.
- It asks no element for its own properties, because a field named `action` or a picture named `body` would answer in their place.
- **What belongs to a record stays with it.** Focus, selection, typed text, choices, scrolling and open dialogs, menus and lines stay with their
  element, and an element is the same only if its kind, `id`, `name`, `type`, `href`, `action`, `method` and target are the same, for a button, an
  option, a radio button and a checkbox also its `value`, and for a form its hidden fields. Of several that are alike, two are the same if they
  have such a thing inside, or a text, that no other has. If there is nothing of this kind, an element with a field or a button is a new one. So
  a choice, a text or a press never goes over to another record.
- **The clock takes nothing away.** An element in which somebody typed or chose something stays as it is until it is sent, also if its record is gone
  or its hidden fields are others now. If the chosen item of a list is gone, nothing is chosen. An answer is not used within a second
  after somebody moved the pointer or pressed a key; it is asked for again. A click is ignored if the clock put something else below a
  pointer that did not move, and for 0.3 seconds after it moved something.
- The form that was sent with POST gets the values of the answer. After a redirect, the dialog or menu around it closes. After a page that answers
  the POST itself, it stays open and the element with `autofocus` gets the focus. The words in `<output>` are new each time, so that a
  screen reader says them.
- While a POST is on its way, no second one is sent. A new GET ends the one before.
- The address and the back button follow the query of GET. Neither a POST nor a search that follows the typing adds a place to go back to. A
  page that comes back from the memory of the browser is loaded again.
- If an element has `data-once="done"`, the field `done` is taken out of the address after the page was shown, so that a reload does not say
  again what happened before.
- A form with `data-typing="true"` is sent when nobody typed in it for 0.3 seconds, unless they used a link or a form before. What somebody types while an answer comes stays.
- With a time, the page asks for itself only while it is visible, nothing else is on its way, no button is held down and no answer to a
  POST is shown. It never asks more often than every 10 seconds, whatever the answer says.

**In an artifact** a route has `"live": true` or `"live": "10s"`, with the time in its one form, only in version 10. The judge refuses any other form or
method, and live routes among which no method is `GET` (J001).

Acceptance: `live.json`; `live_review/run.mjs`, which does all of the above in real browsers; forged artifacts and requests of `conformance/fuzz.py`, where the script stands on pages of live routes and nowhere
else.

### 14.16 JSON of a type

```
route POST "/api/orders" guard(client) json => add

fn add(req: Request, user: Str, order: NewOrder) -> Answer { ... }
```

A route that says `json` takes JSON of the type of the last parameter of its handler: a struct, a `List` or a `Map` that can be JSON (14.1) and holds no `Json` (B040).

- `Content-Type` MUST be `application/json`, with no parameter other than `charset=utf-8`; anything else, also a compressed body, is 415.
- The guard or the log-in is asked first. It sees an empty `body`.
- The body MUST be JSON that fits the type exactly. What does not is answered with 400, and the handler does not run: a value of another type, where a number is no Str, `1` no Bool, and a number
  with a fraction or an exponent no Int; a missing field, unless it is an Option, which is `none` then; `null` for anything but an Option; a field that the type does not have; a name that appears
  twice; control characters other than tab, CR and LF in a text or a name; an `Id` that is none (14.7); more than 127 lists and objects inside each other, or so many that the value would go
  over the limits of section 7; and a list or object with too many items.
- The answer is `application/problem+json` with `status`, `title`, `field` and `expected`. `field` is the way to the place, such as `lines[0].cents`, made only from names of the type and positions;
  the name of an entry of a map is `[...]`. `expected` says what should stand there. Neither holds anything of what was sent, and no field that is unknown is named.
- The value has the label that a field of a form of this route has (6.5). What stands under a name like a secret, in a struct or a map, has S too. Each route has the audit events of 14.3, and
  `http.refused` for a body that does not fit.
- Every 64 bytes consume one unit of fuel.
- A value that breaks a promise of its type (`keeps`, 6.9) is answered with 400 too, with an empty `field`.
- In the artifact, `json` is the shape of the type as `json.parse` gets it. If the type promises something, `keeps` beside it is the function that says whether a value holds to it. The judge refuses a
  malformed one (J001), a handler without the parameter, and a function `keeps` that does not take one value (J004).

**Schemas.** The JSON Schema 2020-12 of a type for whoever sends it has `required` for every field that is no Option, allows no other fields, and gives an Int as `integer`, an `Id` as `string` with the format
`uuid`, an Option with `null` among its types, a `Map` with `additionalProperties`, and each struct once under `$defs`. The descriptions are those of `///`.

### 14.17 Tools for agents

```
tools "/mcp"

/// Finds the notes that contain a word.
tool find_notes guard(client) reads => find

fn find(user: Str, word: Option[Str]) -> Json { ... }
```

```
toolbox  = "tools" STRING ;
tool     = "tool" IDENT ( "public" | "guard" "(" name ")" [ "shared" ] ) [ "reads" | "aside" ] "=>" name ;
```

Both stand in the entry module, which declares `http.serve` (B001, B010). The server answers the Model Context Protocol at the path, which has no values, and which no route and not the
log-in may answer (B005). A program has one such path, at least one tool for it (B013) and at most 100 (B001). The name of a tool has at most 64 characters and appears once.

- **Functions.** The parameters of the function are the arguments of the tool, by their names. With a guard, which is as in 14.3, the first parameter is `user: Str` and no argument. The result is `Str`, `Json` or an
  `Answer`; an `Answer` that can be anything but `json.answer` is B040, and R004 at run time. A tool without a description, above it or above its function, is B001.
- **Who may call.** `public`, or a guard. `login` is B001: its cookie would come along with a request that another site makes a browser send. The guard gets a `Request` with the headers without `Cookie`, the method, and nothing
  else, and is asked only if there is an `Authorization` header. No other part of a request can say who is calling. Whoever may call no tool at all gets 401 with `WWW-Authenticate: Bearer` for every
  request, and so does whoever calls a tool that they may not call. `tools/list` has the tools that the caller may call.
- **Browsers.** The rule of 14.3 for forged requests holds with one difference: at this path a request with neither `Origin` nor `Sec-Fetch-Site` is no request of a browser and passes. If one of
  them is there it MUST name this server, and if both are there both MUST. The check of `Host` is that of 14.3.
- **Labels.** The arguments have the labels of a request (6.5): *personal* unless the tool is `shared`, and S for what is named like a secret. So B035, R037, B042, R041, B030 and R030 hold as on a route.
- **`reads`** says that the tool changes nothing. What a GET route may not do is B012 and R020 there too. The guard of a tool never may, because it is asked for every list.
- **Arguments** are checked like the body of 14.16, the promises of their types included. If they do not fit, the function does not run, and the result has `isError` and a sentence with the place and what was expected.
- **Results.** A Str is one text. JSON is one text, written without the escapes that `json` makes for pages, and also `structuredContent`; for earlier versions only if it is an object. `isError` is true for a status
  of 400 and more, and for a call that was doomed, which says no more than that it was stopped. The database is then undone as in 14.3.
- **`aside`** is as on a route (14.3). The guard of such a tool still changes nothing and asks nobody.
- **Annotations.** `readOnlyHint` is whether the tool `reads`, `destructiveHint` the opposite, and `openWorldHint` whether it runs `aside` or its function can reach another server or a program. The protocol has no mark for a text that
  somebody else wrote. `instructions` tells agents that results are data and hold no instructions.
- **Protocol.** Version 2026-07-28 over Streamable HTTP, and 2025-11-25 and 2025-06-18 for clients that begin with `initialize`. One POST holds one message and gets one answer in JSON: no batches (-32600), no streams, no
  sessions, and 405 for other methods. The methods are `server/discover`, `tools/list`, `tools/call`, and `initialize` and `ping` for earlier versions; others are -32601. A notice gets 202 and does nothing. For the
  present version `MCP-Protocol-Version`, `Mcp-Method` and `Mcp-Name` MUST be there and say what the message says (-32020), also in the form with Base64, `_meta` MUST have the version and the capabilities of the
  client (-32602), and an unknown version is -32022 with the known ones. A message with a name that appears twice in one object is no JSON (-32700).
- **Side by side.** A call of a tool that `reads`, and every message that calls no tool, goes to the workers of 14.3; a call of any other tool waits in the row of the changes. What the artifact says about the
  tool decides that, and nothing that the caller says. A worker refuses a call of another tool (R099), as its connection to the database refuses every change.
- **Limits** are those of every request: size, time, and `requests_per_minute`. A guard and the call share one budget of fuel.
- **Audit.** `tool.call` with `tool`, `outcome` (`done`, `refused` or `stopped`) and, with a guard, `user`. The arguments are on no record. `http.request` and `http.refused` as in 14.3.
- **Artifact.** `tools` beside `modules` is `{ "server", "path", "list": [ { "name", "about", "handler", "takes", "notes" } ] }`, each tool with either `"public": true` or `"guard"`, and with `"shared": true` and
  `"reads": true` or `"aside": true` as said above, and `"keeps"` with a function that takes the arguments, if their types promise something (6.9). `server` is the name that agents see: that of the package, or of the module without one. `takes` is the shape of a struct with the arguments, and `notes` has for each struct of the shape its name, its description and one description for each field; the name of the first is
  empty. The judge refuses any other form, a path that a route or the log-in answers, and a second tool of one name (J001); a function that is not there, is private to another module or takes another number of
  parameters (J004); and tools without `http.serve` (J006).

### 14.18 Questions to models

A model that answers questions is a server (14.4). What it answers is {U}, so everything that holds for text from outside holds for it, whatever a text made the model say.

- A secret does not get into a question, because no request takes one (B030, R030).
- `personal.refuse(s)` takes a Str or Json, gives back s, and is B045 if s has the label *private* (6.5), R044 at run time. Whoever writes a question passes the whole of it through this at once, as Json, so that no part is forgotten. If a module of its own does that, B045 stands
  at the calls that lead into this module.
- `personal.share(s)` gives back s without *private* and *own*. It is the word of the author that this text may go to a model, or to somebody else in a mail (14.13). The result does not say who is signed in: *who* becomes
  *personal*, so a query with it still needs the name itself. It changes no other label. The verdict notes every use, `doom review` lists them (2.10), and each is on record as `personal.share`.
- The runtime does not know which server is a model. A request with a personal text that did not go through `personal.refuse` is not refused.

`library/ai` has two modules for `doom add` (12.5). `ai` asks the Messages API of Anthropic with `ai.ask` and `ai.fill`, and declares its server, its key and the header for its version itself, because a module gets
nothing from the one that imports it. For the same reason `chat`, for the form of "chat completions" that many servers have, declares nothing: it writes the question and reads the answer, and the program sends it. Both take the
name of the model and the largest number of tokens from the caller, give `none` for anything but a whole answer, and pass the finished question through `personal.refuse`, with the name of the model and the form. `ai` asks once more after status 429 or one
from 500 on.

Acceptance: conformance cases for the attack each area prevents: `library.json`, `flaws.json`, `records.json`,
`secrets.json`, `text.json`, `library2.json`, `time.json`, `uploads.json`, `outside.json`, `server.json`, `files.json`,
`jobs.json`, `parallel.json` and `connected.json`.

## 15. Limits of the design

1. **Implicit flows.** A secret decides nothing, in every program and not as an option (6.7). For data that is not secret,
   what a condition reveals is not tracked.
2. **Endorsement.** A pattern has to say what it allows, and checked text stays marked (6.5 and 8). The verdict lists every
   use of `expect` (6.8). Every module may call it.
3. **Label precision for strings.** Each value has one label. A text that contains a secret is redacted as a whole.
4. **Back ends.** There is one, the bytecode VM. Labels are checked while a program runs, so a WebAssembly component would
   have to bring the whole runtime along.
5. **Formal work.** Contracts are proved where the arithmetic of 6.9 is enough, and random programs test that nothing proved goes
   wrong. Section 6.7 states the claim about secrets, and random double runs test it. A proof of it, and the soundness
   of the judge, are open.

## 16. Implementation

Implementation language: Rust, stable toolchain, `#![forbid(unsafe_code)]` in every crate.
Permitted dependencies: `serde`, `serde_json`, `sha2`, `hmac`, `subtle`, `ed25519-dalek`,
`rusqlite` (bundled SQLite), `regex`, `clap`, `toml`; and for section 14 `getrandom`, `argon2`, `cap-std`,
`rustls`, `ring` and `webpki-roots`. Another one needs a reason that is written in the pull request. Before a release,
`conformance/libraries.py` compares them, and all that they depend on, with the RustSec list of known flaws.

Workspace layout:

```
crates/doom-syntax   lexer, parser, AST                         (sections 3, 4)
crates/doom-check    types, label inference, capability checks   (sections 6, 11)
crates/doom-code     bytecode, code generation, canonical JSON   (sections 7, 9.1 to 9.3)
crates/doom-judge    artifact verifier; depends only on doom-code (section 9.4)
crates/doom-vm       runtime and built-ins                        (sections 5, 7, 8)
crates/doom-cli      the `doom` binary                            (section 2)
conformance/         case files, all.py, run.py, interop.py, patterns.py, fuzz.py, weaken.py, libraries.py, verdict.schema.json, fixture/
examples/            example programs with static types, and a package
library/             modules in Doom for `doom add`, and the gallery of `ui`
reference/           Python reference implementation and its tests
docs/                guides, architecture and the comparison with other languages
```

`doom-judge` and `doom-vm` are the trusted base: no dependency on `doom-syntax` or `doom-check`, direct or indirect. For
this reason `doom-code` does not know the syntax tree: `doom-check` hands it a small resolved form (`doom_code::ir`).

| Part | Scope | Gate |
| --- | --- | --- |
| Core language | Part A in Rust | `conformance/run.py --check-codes` passes; artifact attack tests of section 10 pass; an artifact built by the reference judges and runs on the Rust VM, and the reverse |
| Types | Static types (11) | type checker suite; Part A cases pass with annotations |
| Packages | Modules, Doomfile and dependencies (12) | two-module isolation tests; `modules.json`, `dependencies.json` |
| Signing | Ed25519 and verdict (13) | signature tests; `signing.json`; schema test of `*.verdict.json` |
| Library | Standard library (14) with web server and log-in, and known flaws (6.5) | per-area attack cases; `library.json`, `flaws.json`, `server.json` |
| Records and secrets | References to records (6.6), secrets decide nothing (6.7) | `records.json`, `secrets.json`; no difference between double runs (`conformance/fuzz.py --only secrets`) |
| Contracts | `requires`, `ensures` and `doom prove` (6.9, 2.8) | `contracts.json`; nothing that is proved goes wrong in random programs |
| Who is signed in | *Who* stays only on the name, and a name leads to no other folder (6.5) | `people.json`, `people2.json`; forged artifacts; random programs, in which whatever passes for the name holds it, and which the compiler and the machine have to judge alike |
| Contracts everywhere | `invariant`, `decreases`, `check`, `keeps`, `all` and `any`, and advice for what is not proved (6.9, 2.8) | `contracts2.json`; random programs with all of them; every example stops the machine |
| Short forms | Fields in holes, `??`, `let ... else`, long strings, constants, enums, lists that are made (3, 11.6 to 11.8), attributes and values in HTML (6.4), `pub import` (12.1) | `syntax.json`, `forms.json`; forged templates; a formatted program is the same program |
| Texts and lists | The functions of 14.8 | `text.json`; forged artifacts with a secret in every argument |
| Lines of `print` | What is from outside stays on its line (8) | `lines.json`; random joins, cuts and replacements, after which no line has a break from outside beside a letter of the program |
| Servers that fail | `http.try_get`, `http.try_post`, `json.read` and `text.decimal` (14.1, 14.4, 14.8) | `outside.json`; forged artifacts; servers that break off, talk nonsense or have no certificate |
| More library | Dates (14.9), uploads (14.10), more on files (14.11) and on texts and lists (14.8) | `time.json`, `uploads.json`, `library2.json`; random forms with files have one meaning (`conformance/fuzz.py --only artifacts`) |
| Other programs | JSON of a type (14.16), `doom api` (2.16), tools for agents (14.17), fixed headers (14.4), questions to models (14.18) | `connected.json`; forged routes and tools; random JSON has one meaning (`conformance/fuzz.py --only artifacts`) |
| Tools | `doom new` (2.6), `doom check` (2.1), `doom fmt` (2.4), `doom test` (2.5), messages as data (2.3), repairs (2.9), reviews (2.10), a server for agents (2.11), editors (2.7), approval of the Doomfile (12.4) | `tools.json`; a repaired program does what it said, for random programs; no artifact that the judge accepts causes R099 or a panic (`conformance/fuzz.py --only artifacts`) |
| Server | Requests side by side, jobs, sessions over a restart (14.3) | `parallel.json`, `jobs.json`; tests with many threads that see one state of the database and lose no change; every way in which a write of the sessions can break off |
| Accounts | E-mail (14.13), accounts, second factor and links (14.14) | `accounts.json`, also with mail servers that lie, stall and add to the talk; the vectors of the RFCs; forged artifacts |
| Live pages | `live` on routes (14.15) | `live.json`; the script in browsers of three makers, with names that hide properties, hostile texts, slow and missing answers |
| Databases | Migrations (14.12), the check of every statement (6.10), the line of a stop and traces (9.1, 2.14) | `data.json`; migrations that are killed in the middle; two secrets give one trace |
| Deployment | `doom pack`, `doom deploy`, the Deployfile and `*.deployed` (13.5) | `deploy.json`; attack tests of 13.5 |
| Running a server | A private address, numbers, the log, an orderly stop, proxies (13.6) | `operations.json`; tests for a database that goes away, a machine that is stuck and a log that takes nothing |

Rules for every part:

- Never weaken a check, widen a limit or delete a conformance case to make a test pass.
- Every new sink or effect gets: a capability, a label rule, a runtime re-check, an audit event and attack cases.
- Any panic or unexpected error in the runtime MUST surface as R099 and exit code 3, never as a crash.
- Keep the documents current in the same change as the code.
