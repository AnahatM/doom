# Doom language specification

Version 0.1 (draft). Status: normative for implementers. Licence: Apache-2.0.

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
| G6 | Untrusted data never chooses a network destination or program | compiler, runtime labels |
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
doom new     <name>
doom add     <folder> [--as NAME] [--grant] [--replace]
doom check   [<source.doom>] [--json] [--approver KEY.doomkey.pub]
doom keygen  <name>
doom approve --key KEY.doomkey
doom fmt     [<source.doom>]... [--check]
doom test    [<file_test.doom>]... [--runs N] [--seed N] [--json] [--approver KEY.doomkey.pub]
doom explain [<code>] [--json]
doom guide   [<topic>]
doom lsp     [--stdio]
doom prove   [<source.doom>] [--json]
doom build   [<source.doom>] [-o <out.doomed>] [--sign KEY.doomkey]... [--verdict FILE.verdict.json]
                        [--json] [--approver KEY.doomkey.pub]
doom pack    --sign KEY.doomkey [-o <out.doompack>] [--approver KEY.doomkey.pub]
doom deploy  <package.doompack>... --key KEY.doomkey [-o <out.deployed>] [--check] [--json]
                        [--approver KEY.doomkey.pub]
doom judge   <artifact> [--require-signature] [--trust KEY.doomkey.pub]... [--policy FILE]
                        [--approver KEY.doomkey.pub]
doom inspect <artifact>
doom run     <artifact> [--input NAME=VALUE]... [--root DIR] [--db PATH]
                        [--fuel N] [--audit] [--require-signature] [--trust KEY.doomkey.pub]...
                        [--listen ADDRESS] [--host NAME[:PORT]]...
                        [--session-idle SECONDS] [--session-total SECONDS]
                        [--approver KEY.doomkey.pub]
```

- `keygen`, `--sign`, `--trust`, `--verdict` and `--policy` belong to Part B (section 13), `approve` and `--approver` to
  12.4, `fmt` to 2.4, `test` to 2.5, `new` to 2.6, `lsp` to 2.7, `prove` to 2.8, `add` to 12.5, and `pack`, `deploy` and files ending in `.deployed` to 13.5.
- `explain` says what a code of 2.3 means, why it is a problem and how to solve it, with a wrong and a right example for
  every build error. Without a code it lists all codes.
- `guide` prints one of the guides that belong to this version, or lists them.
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
  `--audit` prints one `audit <json>` line per audit event to stderr after execution, and for a server after each request.
  `--listen`, `--host`, `--session-idle` and `--session-total` are for programs with routes (14.3).
- `judge`, `inspect` and `run` MUST refuse a path ending in `.doom` with exit code 2. Source is never executed directly.
- Secrets come only from environment variables named `DOOM_SECRET_<NAME>`.

### 2.2 Exit codes

| Code | Meaning |
| --- | --- |
| 0 | success |
| 1 | build refused, no artifact written; no key pair created; `pack` or `deploy` found something to correct in the program |
| 2 | judgment failed, or usage error for `judge`/`inspect`/`run`; `deploy` refused the package |
| 3 | doomed at run time |

### 2.3 Diagnostics

Messages go to stderr. A conforming implementation other than the reference MUST include the code:

```
<file>:<line>: error[B030]: secret value flows into net.send()
build refused: no artifact was produced
judgment failed[J002]: seal mismatch
DOOMED[R021]: path escapes the roots granted to fs.read
```

With `--json`, `doom build` and `doom check` write one JSON object to stdout instead of these messages and notes, whether it succeeds or
not:

```
{ "ok": false,
  "findings": [ { "file": "...", "line": n, "code": "B030", "title": "...", "message": "...", "fix": "..." } ],
  "rules": { "B030": { "code": "B030", "title": "...", "why": "...", "fix": "...", "cwe": ["CWE-200", ...],
                       "example": { "wrong": "<program>", "right": "<program>" } } } }

{ "ok": true, "findings": [], "artifact": "app.doomed", "signed": "no", "capabilities": "db",
  "hardened": [ { "file": "...", "line": n, "message": "..." } ],
  "contracts": { "proved": n, "checked": n } }      // only if a function has a contract (6.9)
```

`doom check` leaves out `artifact` and `signed`. `findings` has everything that was found, not only the first, and `rules` has each broken rule once. Neither repeats a
secret that was found. The examples are programs that a test compiles. There is no comment, option or setting that switches
a rule off, and no message suggests one.

Message wording is not normative. Codes are. Program output written before a doom stays written.

| Code | Build error |
| --- | --- |
| B001 | syntax error, unknown capability name, program over a machine limit; missing module, cycle of imports, error in the `Doomfile`; a route that says neither `public`, `guard(...)` nor `login`; a `login` route without the log-in it needs; a route or log-in outside the entry module |
| B002 | variable not defined on every path to its use; assignment to an undeclared variable |
| B003 | unknown function, or one that is private to another module; wrong number of arguments |
| B004 | missing `main`, or `main` has parameters or a result; a test that has the wrong form (2.5) |
| B005 | duplicate function, parameter, struct or field; redefinition of a built-in; a `for` or `match` name that is already a variable; a module imported twice or named like a group of built-ins; a variable named like an imported module; two routes that one request could match; a second log-in, or a route that takes a request of the log-in |
| B010 | effect used without declaring its capability; capability not granted by the `Doomfile` |
| B011 | literal resource (host, path, program, secret name) not covered by the manifest; resource in `needs` not covered by the `Doomfile` |
| B012 | something that changes data can be reached from a GET route or from a function of the log-in (14.3) |
| B013 | a capability, a key or the log-in is declared and never used |
| B014 | the rules of the `Doomfile` are not the ones that were approved (12.4) |
| B015 | a module of a dependency is not the one that the `Doomfile` pins (12.5) |
| B020 | a code position requires a literal (SQL or HTML template, program name, pattern, secret name, the origin of a request, the start of a redirect) |
| B021 | interpolation inside a quoted SQL fragment, or where HTML is not safe (6.4); a file that `file` does not send (14.3); an `expect` pattern that is invalid or does not say which characters it allows |
| B022 | a shell in `needs exec(...)`, or text from outside in the arguments of an interpreter, also after `expect` |
| B030 | secret flows into a sink |
| B031 | untrusted value chooses a network destination |
| B032 | the key of `hmac` is not a secret |
| B033 | a key or password is written in the source |
| B034 | `hash` of a password or token from outside |
| B035 | a query or a file name uses a request but not who is signed in |
| B036 | a secret decides what the program does (6.7) |
| B040 | type error (section 11) |
| B041 | the answer of a password check or of `secret.equals` is ignored |
| B042 | records are numbered, and the number is used as a reference (6.6) |
| B043 | a call always breaks a `requires`, or a function never keeps an `ensures` (6.9) |
| B044 | a contract does something, or needs the function that it belongs to (6.9) |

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
| R020 | capability not granted, or resource not allowed by it; a request to a private address; a change while a GET request is answered; a redirect to another server; also before the start, if the artifact needs more than the `Doomfile` grants |
| R021 | path escapes the granted roots |
| R030 | secret reached a sink |
| R031 | non-constant value used as code, or text from outside in the arguments of a program that runs text as code, also after `expect` |
| R032 | untrusted value chose a network destination |
| R033 | program argument from outside begins with `-`, also after `expect` |
| R034 | a value stands where HTML is not safe (6.4) |
| R035 | the key of `hmac` is not a secret |
| R036 | `hash` of a password or token from outside |
| R037 | a query or a file name uses a request but not who is signed in |
| R038 | a secret was about to decide what the program does (6.7) |
| R040 | validation failed (`expect`, `int`, `json.parse`, a URL of a request or redirect, a password too short to be stored, a stored password hash) |
| R041 | the number of a record is used as a reference to it (6.6) |
| R042 | a function was called in a way that its `requires` forbids (6.9) |
| R043 | a function did not keep its `ensures` (6.9) |
| R050 | external failure: database rejected the statement, file unreadable or unwritable, program could not run, secret not provisioned, server not reachable or its certificate not valid |
| R099 | internal fault (any unexpected runtime error MUST map here and fail closed) |

| Code | Judgment failure |
| --- | --- |
| J001 | malformed artifact or body, or a malformed or ambiguous route or log-in |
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

So the indentation always shows what belongs together, and nothing can stand unseen far to the right.

### 2.5 Tests

`doom test` runs the tests in files named `*_test.doom`: those that are named, or all beside the entry of the package. Such
a file is a module without `main`, routes and log-in, and imports what it tests.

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
- A test with parameters can have a contract (6.9). Values that its `requires` does not allow, or for which it cannot be
  worked out, are passed over. At most ten times `--runs` values are made, and a test for which none was allowed fails.
- **Functions with contracts are tried without a test**, also `--runs` times and with values from the seed. These are the
  functions of the modules that the tests import, and of the test files themselves, that have a contract and at least one
  parameter and that only look at values (6.9). Their parameters are Int, Bool, Str, and lists, options and structs of these, at
  most four deep. Functions with other parameters, tests, modules of dependencies, and functions that do not compile with text from
  outside are left out. Half of the values are near to the numbers and texts that stand in the function and in what it calls.
- Such a function fails if it is stopped after its own `requires` held: by its `ensures` (R043), by the `requires` of a function
  that it calls (R042), or by anything else. If its `requires` allows none of the values, it is `untried`, which is no failure.
  All that kept their contracts share one line. In `--json` they are in `contracts`, in the form of a test and with the name
  `module.function`; `runs` is 0 for one that is untried.
- Each test is a program of its own that is compiled and judged like any other, with the ceilings, limits and approval of
  the `Doomfile`. Routes and the log-in of imported modules are left out; tests call the functions behind them.
- **Tests have no effect outside of themselves.** Files are in a new directory with the granted roots, which is removed
  afterwards; the database is in memory; secrets are invented; `input("x")` is the untrusted text `x`. Starting a program, a
  request to a server and serving are R050, after every check of the rule was made. So running the tests of code that nobody
  has read yet gives it nothing.

### 2.6 A new package

`doom new <name>` creates a directory of this name with a `Doomfile` that grants nothing, `src/main.doom`, `src/main_test.doom`
and a `.gitignore` for artifacts and private keys. The package builds, passes its tests and has the usual layout. A name has at
most 64 letters, digits, `-` and `_` and begins with a letter. If there is anything of this name already, nothing is changed.

### 2.7 Editors

`doom lsp` is a language server: it speaks the Language Server Protocol 3.17 over stdin and stdout. It shows the findings of
`doom check` for each open file while it is written, and as hints each automatic repair and whether each contract is proved (6.9); it formats (2.4), explains codes and
names, finds definitions, outlines a file and completes names.

- A file is checked with the rules of the nearest `Doomfile` at or above it. A module that the package uses is checked with the
  whole package, and any other file by itself; a missing `main` is then no finding.
- It MUST NOT run a program, write a file or use the network, so opening a folder that nobody has looked at is safe.
- A message that is not JSON, that is no request, or that asks for something unknown gets an error, and the next one is read. A
  message is at most 32 MiB. A header without a usable length ends the server with exit code 1, and so does the end of its input
  without `shutdown`.

### 2.8 What is proved

`doom prove` lists each contract (6.9), each calculation that could leave the range of Int, each division and each index of a
list, `text.slice` and `list.slice` included, one on a line:

```
bank.doom:19: proved   overflow  a.cents + cents
bank.doom:32: checked  requires  open(from) && open(to)
14 proved, 1 checked at run time
```

`proved` means that it cannot go wrong, `checked` that the runtime will see, and `fails` that it goes wrong whenever the program
gets there. The exit code is 1 if there is a `fails` or if the program has an error, and otherwise 0. With `--json` it is one
object with `ok`, `proofs` (`file`, `line`, `function`, `kind`, `what`, `found`) and the three counts. A calculation inside a
contract has no line of its own; the contract is `proved` only if nothing in it can stop the program either.

# Part A: core language (validated by the reference)

## 3. Lexical structure

- Whitespace (space, tab, carriage return) and newlines separate tokens and are otherwise insignificant. `//` starts a
  comment to end of line.
- Bidirectional control characters, and control characters other than tab, carriage return and newline, are B001 anywhere in
  source, including comments and strings: they can make source display differently from what it means. For the same reason a
  carriage return is only allowed right before a newline.
- Identifiers: `[A-Za-z_][A-Za-z0-9_]*`.
- Keywords: `module needs fn let if else while return true false`. Sections 11 and 12 add more. `route`, `public`, `guard`,
  `shared` and `login` mean something only at the start of a program (14.3).
- Integers: decimal digits; the value MUST NOT exceed 9223372036854775807 (B001). There are no negative literals; `-` is an
  operator.
- Punctuation: `( ) { } [ ] , . = < > + - * / % ! ;` and `== != <= >= && ||`.
- Strings: double-quoted, on one line. Escapes: `\n \t \" \\`; any other escape is B001.
  - `{name}` is an interpolation hole; `name` MUST be an identifier.
  - `{{` and `}}` are literal braces. A single `}` is B001.
  - A string is a sequence `lit, hole, lit, ..., lit` with n holes and n+1 literal parts (parts may be empty).
  - A *plain literal* is a string with no holes.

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
- Capability names: `db`, `fs.read`, `fs.write`, `exec`, `net`, `secrets`, and those of section 14: `log`, `net.key`,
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
| string with holes | join of the hole variables' labels |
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
| anywhere else | B021, R034 |

- *Anywhere else* is: unquoted attributes, names of tags and attributes, comments, `<script>`, `<style>`, `<iframe>`,
  `<noscript>`, `<svg>` and `<math>`; the attributes `on...`, `style`, `srcdoc`, `srcset`, `imagesrcset`, `ping` and
  `attributionsrc`; and every attribute of `<script>`, `<link>`, `<base>`, `<meta>`, `<object>`, `<embed>` and `<iframe>`.
- An attribute holds a URL if it is `action`, `formaction`, `cite`, `poster`, `background`, `longdesc` or `manifest`, or if
  its name contains `url`, `uri`, `src` or `href`, such as `data-url`.
- A template begins and ends between tags, so that joining two pieces cannot move a hole to another place. It need not close
  every element, except `<svg>`, `<math>` and `<noscript>`.
- What browsers could read in different ways is refused also without a hole: a `<` that begins no tag, an attribute without
  a space before it, a comment that a browser ends early, `/>` on an element that needs an end tag, a doctype other than
  `<!DOCTYPE html>`, and the obsolete elements `plaintext`, `xmp`, `noembed`, `noframes`, `frameset`, `frame` and `applet`.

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
| A capability or a key in `needs`, or a log-in, that nothing uses | B013 | J009 | |
| A GET route that changes something | B012 | | R020 |
| A query or a file name that takes something from a request but not who is signed in | B035 | | R037 |
| A redirect that could lead to another server (14.3) | B020 | | R020 |
| A password of fewer than 15 characters (14.2) | | | R040 |

- *Named like a secret*: the name ends in `password`, `token`, `api_key`, `secret` or one of the other words in
  `doom_code::flaws`, without regard to case, `_`, `-`, `.` and spaces. `input` of such a name, and a field of a request
  with such a name or with the names `Authorization` and `Cookie`, have the label {U, S}. `password.verify`, `password.hash`
  and `hmac` accept them.
- The program names count as the system reads them: without the directory, `.exe` or a version, so `python3.12` is `python`.
- **Records.** On a route with a guard or behind the log-in that is not `shared` (14.3) the request also has the label
  *personal*, and the second parameter of the handler has the label *who*. Both follow a value as U does, and stay on the
  results of `expect`, `int`, `hash`, `hmac` and `password.hash`; `len` and `password.verify` keep *personal*. A statement
  of `db.query` or `db.exec` whose values are *personal* and among which no value is *who* is refused, and so is the name of
  a file in `fs.read` or `fs.write` that is *personal* and not *who*. A name that has both may not contain a part `.` or
  `..`, which could lead from the files of one person to those of another (R037). What a permitted query or file returns is
  the program's own data and has neither.

- **Checked text.** `expect` is the author's word that a text has a certain form. It is no longer untrusted then, and gets
  the label *checked*, which follows a value as U does and ends at `int`, `id.parse`, `hash`, `hmac`, `len` and
  comparisons. Checked text may choose a server among those in `needs`. It is still text that somebody outside wrote: it
  may not be in the arguments of an interpreter (B022, R031), and as an argument of another program it may not begin with
  `-` (R033), also not as part of `--name={text}`; an option and its value are two items of the list. The runtime also remembers for a number or id made from such text that it is no constant, so that nothing
  from outside is ever a statement, a pattern, a part of a page or the name of a program, whoever compiled the artifact.

What this cannot find: a secret under a harmless name or in disguise; whether a query compares the person with the right
column, or a file name puts them in the right place; and what a condition reveals about data that is not secret (1.2). It can refuse good code: `let
token = "word"` in a program about words is B033, and another name solves it.

### 6.6 References to records

Whoever sees record 17 knows that there is a 16. If one check is missing somewhere, a short script then reads them all. So
references to records are random. This is a second protection and does not replace the rule for records in 6.5.

An `Id` (14.7) is a random UUID, version 4. These are B042 in the compiler and R041 in the runtime:

| What | Seen by |
| --- | --- |
| `CREATE TABLE` or `ALTER TABLE ... ADD` with a key that is a whole number, or a column named like a record that is a number or has no type | the text of the statement |
| The number of a record in an attribute or URL of `html`, in `redirect`, or in a JSON answer of a route | the label *number*, below |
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
holes escaped, URL holes encoded, `print` and `log` of a secret redacted, `respond` of a non-`html()` expression escaped,
dynamic file path confined, untrusted `exec` arguments passed as argv. Notes go to stdout and into the verdict.

`expect` is no automatic control but the word of the author, so the verdict lists every use separately: `accepted` has the
`line` and the `pattern`, and the `module` in a program with several. Whoever reviews a program finds there all places where
it vouches for text from outside. The list is missing if there are none.

### 6.9 Contracts

```
function = "fn" IDENT "(" ... ")" [ "->" type ] { contract } block ;
contract = ( "requires" | "ensures" ) head ;
```

```
fn withdraw(balance: Int, amount: Int) -> Int
    requires amount > 0 && amount <= balance
    ensures result == balance - amount
{
    return balance - amount
}
```

A function MAY have any number of them, in any order. `requires`, `ensures` and `result` are names like others in every other
place. Contracts need the types of section 11.

- **Meaning.** A `requires` holds when the function is called. An `ensures` holds when it returns, and calls the returned value
  `result`; a function without a result has no `result` there (B002). In both, a parameter has the value that the caller gave,
  also if the body changed it. Names that a `match` in a contract binds belong to the contract. A parameter named `result` in a
  function with an `ensures` is B005.
- **A contract only looks.** It is a Bool (B040) made of operators, literals, `match`, struct fields and calls of functions
  whose result depends on their arguments alone: `len`, `str`, `int`, `push`, `map`, `put`, `keys`, `hash`, `hmac`, `id.parse`,
  `json`, `json.parse`, `json.read`, the functions of 14.8, and functions of the program that call nothing else. Anything else, and a
  contract that needs the function it belongs to, also by way of others, is B044.
- **The machine checks.** The compiler puts the built-in `fn.requires` at the beginning of the function, for each `requires` in
  order, and `fn.ensures` before every return, for each `ensures` in order. So they are checked for every call, from every
  module, by a route, a guard or a test, and also if they are proved. Nothing switches this off. A false `requires` is R042
  before any of the body runs, and a false `ensures` is R043 before the caller gets the result. The messages are fixed texts.
  The checks consume fuel like all instructions. Both built-ins take one Bool (else R004), give `none`, and appear in artifacts
  of version 8 and later. No source can call them, because `fn` is a keyword.
- **Labels.** A contract changes no label: text that passed a `requires` is as untrusted as before. A condition with the label S is
  B036 and R038, because whether the program goes on would tell something about the secret (6.7).
- **Size.** All `ensures` of a program, counted once for every return of their function, have at most 1,000,000 parts (B001).

**What is proved.** The compiler tries to show that a contract cannot fail. It follows each function along its paths, with unknown
values for parameters and for everything from outside. It understands sums, differences, products with a constant, division and
`%` by a constant, comparisons, booleans, the lengths of texts, lists and maps, struct fields, Options, and calls of functions
with contracts, whose `requires` it asks for and whose `ensures` it then relies on. A loop forgets the values of the variables that
it changes. Two unknown numbers multiplied give an unknown number with a known sign at most. The texts themselves are not looked into.

- `requires` is *proved* if it holds at every call in the program. If the server or the runtime calls the function, or nobody
  does, it is not. `ensures` is proved if it holds at every return.
- What is proved relies on the runtime: behind a check, the check has passed. It is a statement about the program and not
  about the compiler, the runtime or the computer, and no check is left out because of it.
- A call that breaks a `requires` whenever it is reached, and a function that breaks an `ensures` at every return, are B043.
- The search is bounded by counted steps and never by time, so that the same source always gives the same answer. What it does
  not reach is *checked at run time*.

The verdict has `contracts` if there are any: `line`, `function`, `kind`, `proved`, and `module` in a program with several.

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
2,000,000 for `main`, and again for each request to a server; operand stack 1,024; locals 4,096 per function. Lists nest at
most 200 deep, one `==` compares at most 10,000,000 elements, and the values of a run hold at most 512 MiB of memory; going
over any of these is R012. Text forms are bounded by the string limit even where no Str is produced (`print`, `respond`,
`hash`, `fs.write`).

## 8. Built-ins

Source arity is what authors write. Runtime arity is the `argc` of CALLB.

| Built-in | Src | Run | Capability | Static rule and result label | Runtime behaviour |
| --- | --- | --- | --- | --- | --- |
| `input(name)` | 1 | 1 | | {U}, or {U, S} if named like a secret (6.5) | Str from `--input`; missing input is `""`; label likewise |
| `secret(name)` | 1 | 1 | `secrets` | plain literal (B020) listed in manifest (B011); {S} | name in manifest (R020); provisioned (R050); label {S} |
| `print(x)` | 1 | 1 | | note if S; {} | write redacted text form and newline to stdout |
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
exactly one statement; trailing statements MUST be rejected, not ignored (R050). Any engine error is R050. `db.exec`
commits. `db.exec` returns 0 for a statement that changes no rows. `db.query` MUST reject a statement that writes (R050).
The `db` capability covers one database: `ATTACH`, `DETACH`, `VACUUM`, `PRAGMA`, explicit transactions and extension loading
are R050. While a request is answered the runtime opens a transaction of its own (14.3). Every 100 steps of the SQLite
engine consume one unit of fuel (R010). `db.query` returns at most 100,000 rows as a list of lists: INTEGER becomes Int,
NULL becomes `""`, TEXT becomes Str; REAL and BLOB columns are R004. Every cell, row and the result carry {U}.

**Files.** The path MUST be a Str without deep S (R030), and on some routes it needs who is signed in (6.5). It is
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

## 9. Artifact, seal and judge

### 9.1 Container

A `.doomed` file is a UTF-8 JSON object:

```
{ "body": { "magic": "DOOMED", "version": 1, "module": "<name>",
            "manifest": { "<capability>": ["<param>", ...], ... },
            "consts": [ ... ],
            "functions": { "<name>": { "params": n, "nlocals": m, "code": [[op, a, b], ...] } },
            "verdict": { "compiler": "...", "source": "<file name>", "source_sha256": "<hex>",
                         "checks": ["..."], "hardening": [ { "line": n, "note": "..." } ] } },
  "seal": "<hex sha-256 of canonical(body)>",
  "signature": "<hex>",           // optional, 9.3
  "signatures": [ ... ]           // optional, section 13
}
```

Manifest parameter lists are sorted and de-duplicated. Constants are `null`, booleans, integers
in range, strings, or lists of strings.

`version` is 1, or 2 if the code calls a built-in of section 11.5, or 3 if the program has more than one module (section
12.3), or 4 if it uses anything of section 14: a built-in, a route, a log-in, or a URL in `html` that contains a value, or 5
if it uses an `Id` (14.7), or 6 if it uses `secret.equals` (6.7), or 7 if it uses a function of 14.8, or 8 if a function has a contract (6.9),
or 9 if it uses `file` (14.3), `http.try_get`, `http.try_post`, `json.read` or `text.decimal`. A runtime refuses versions it does not know (J007) instead of meeting an instruction it does not
know. Versions 4 to 9 have the form of 12.3 also for a program with one module, and `routes` and `login` (14.3) if there
are any.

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
5. `module`, `manifest`, `consts`, `functions`, or the parts of versions 3 to 9, have the shapes in 9.1 and 12.3 (J001);
   capability names are known, and constants are in range and within the string and list limits (J004). Routes are checked
   as in 14.3.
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

`conformance/strict.json` holds cases for rules the reference predates; run them with `--cases conformance/strict.json`.
`conformance/interop.py` checks that two implementations judge and run each other's artifacts. `conformance/patterns.py`
compares `expect` with the regular expressions of Python on random patterns and texts.

An implementation with static types (section 11) runs both case files with `--typed`, and `interop.py` with `--typed-b`.
This applies `conformance/typed.json`: annotations where Part A had none, and B040 where a run used to end in R004. It also
runs `conformance/types.json`, the cases for section 11. An implementation with modules (section 12) runs
`conformance/modules.json` and `conformance/dependencies.json`, one with Ed25519 signatures (section 13) runs `conformance/signing.json`, and one with the
standard library (section 14) runs `conformance/library.json`, `conformance/flaws.json`, `conformance/records.json`,
`conformance/secrets.json`, `conformance/text.json`, `conformance/outside.json`, `conformance/contracts.json`, `conformance/server.json` and `conformance/files.json`. One that deploys (13.5) runs `conformance/deploy.json`.

`conformance/fuzz.py` attacks an implementation with random programs: compiled programs that were changed and sealed again,
source code, web requests and responses, Part A programs that the reference compiled, and programs that hold secrets, which
it runs twice with other secrets to test the claim of 6.7. All parts but the third are Rust tests of this implementation. They say what must never happen, for example that a panic, R099, a secret in any output, or markup
from outside in a page would be a failure.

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

Types: `Int`, `Bool`, `Str`, `Id` (14.7), `Html`, `Json` (14.1), `Unit`, `List[T]`, `Map[T]` (string keys), `Option[T]`, and
named `struct` types. Every type error is B040. The runtime keeps its dynamic checks (R004) because the judge does not
type-check bytecode.

```
struct User { id: Int, name: Str }

fn find(name: Str) -> List[User] {
    return db.query[User]("SELECT id, name FROM users WHERE name = '{name}'")
}
```

### 11.1 Grammar

Section 4 with these changes. New keywords: `struct match for in with some none`. New punctuation: `:`, `->`, `=>`.

```
program  = "module" IDENT { needs } { struct | function } ;
struct   = "struct" IDENT "{" [ param { "," param } [ "," ] ] "}" ;
param    = IDENT ":" type ;
type     = IDENT [ "[" type "]" ] ;
function = "fn" IDENT "(" [ param { "," param } [ "," ] ] ")" [ "->" type ] block ;
stmt     = ...
         | "for" IDENT [ "," IDENT ] "in" head block
         | "match" head "{" arms "}" ;            (* an arm is an expression or a block *)
unary    = ( "-" | "!" ) unary | primary { "[" expr "]" | "." IDENT | "with" fields } ;
primary  = ...
         | "some" "(" expr ")" | "none"
         | IDENT fields                           (* struct literal; not directly in a head *)
         | "db" "." "query" "[" type "]" "(" [ args ] ")"
         | "match" head "{" arms "}" ;            (* an arm is an expression *)
fields   = "{" [ IDENT ":" expr { "," IDENT ":" expr } [ "," ] ] "}" ;
arms     = "some" "(" IDENT ")" "=>" arm and "none" "=>" arm, in either order ;
head     = expr ;
```

- A `match` has exactly one `some` arm and one `none` arm (B001). A comma follows an arm that is an expression, unless it is
  last.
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
  `==`, interpolation and SQL values. `+` does not join them; a template joins Html.
- No null. Absence is `Option[T]`: `some(x)`, `none` and `match`. Indexing a `Map` returns `Option[T]`.
- Structs are immutable. A literal gives every field once, in any order; values are evaluated in the order written. `u.name`
  reads; `u with { name: n }` copies with a change. A struct may contain itself only through `Option`, `List` or `Map`.
- Generics exist only on built-in containers and built-ins. Functions are still not values.
- *Text form* (section 5) exists for Int, Bool, Str, Id, Html, Json and lists of these. `print`, `respond`, `str`, `hash`,
  interpolation, `exec` arguments, and the data of `fs.write` and `net.send` need it. Unit, structs, maps and options have
  none.
- `==` compares two values of one type, or any two values that have a text form. Section 7 gives the result, so `1 == "1"`
  is false.
- *Mixed.* A list literal whose items have different types, all with a text form, is a list of mixed items; the cells of an
  untyped `db.query` are mixed too. The type cannot be written. A mixed value has a text form, a length and an `==`, can be
  a SQL value, and is converted by `int` and `str`. Nothing else accepts it.

### 11.3 Loops and scope

- `for x in list { }` visits a list; `for k, v in map { }` visits a map in key order (by Unicode scalar value). The value is
  evaluated once, so changing the variable it came from does not change the loop.
- Names bound by `for` and by `some(x)` exist only in the body or arm, and MUST NOT be the name of a variable defined there
  (B005).

### 11.4 Labels

Labels remain inferred and are orthogonal to types. Static rules: a struct literal, `with`, `some`, `put` and a `match`
value join the labels of their parts; a field, a loop name, a pattern name and `keys` have the label of the value they come
from; a typed query is {U}. At run time each field, element, key and map value carries its own label.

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
  absence depend on them. A map has no text form (R004). EQ compares keys and values.
- `db.query_typed(sql, params, row)`: `row` is a list with one of `Int`, `Str`, `Id`, `Bool` for each field of S, followed
  by `?` if the field is an Option of it. Its deep label MUST be {} (R031), like that of the statement. It behaves as
  `db.query` and is audited as `db.query`; columns map to fields by position. A column count that differs, even without
  rows, a value of another type, a Bool that is not 0 or 1, an Id that is not a random UUID, and NULL in a field that is not
  an Option are R004. NULL is `none`. The name `db.query_typed` cannot be called from source (B003). A struct with no
  fields, or with a field of another type, is B040.

Acceptance: a type checker test suite with at least one accepting and one rejecting case per rule
(`conformance/types.json`); all Part A cases still pass with annotations added (`--typed`).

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
import   = "import" IDENT ;
type     = name [ "[" type "]" ] ;               (* util.User *)
primary  = ...
         | name fields ;                         (* util.User { id: 1 } *)
```

- `import util` means the regular file `util.doom` in the directory of the entry file, spelled exactly so on every platform,
  or else the dependency `util` (12.5).
  Links and directories are B001. The file MUST begin with `module util`. All source files together are at most 16 MiB.
- A public name of an imported module is used as `util.name`. There are no unqualified imports, and an import is not passed
  on: a module that uses `b` imports `b`. A private function is B003 and a private struct B040 outside its module.
- The parameter, result and field types of a `pub fn` or `pub struct` are public too (B040). The fields of a public struct
  can be read, given and changed with `with` in every module.
- Two modules may use the same name for different things; structs of the same name in two modules are different types.
- A module cannot be named like a group of built-ins (`db`, `fs`, `net`, `text`, `list`), and a variable cannot be named like a module that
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
- `--fuel` can lower the limit in `[limits]` but not raise it.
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
  folder only (B001 elsewhere). A module of a dependency reaches the modules of its folder and other dependencies of the same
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
  several modules there is also `modules`, with the manifest of each.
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
body = 65536                      # bytes that a request may carry after its headers
requests_per_minute = 120         # for each address

[sessions]
idle = 900                        # seconds
total = 14400

[site]
hosts = ["www.example.com"]
https = true

[files]
root = "site"
database = "app.db"
log = "effects.log"
```

- `[server]`, `[trust]` with at least one key, and `root` and `log` in `[files]` are required. An unknown section or entry and a
  value of the wrong type are errors (B001). Paths are beside or below the Deployfile.
- **A rule of a server can only take something away.** Limits above those of section 14.3, and of the Doomfile for `fuel`, have
  no effect or are errors. Nothing in the Deployfile changes the program: the controls stand beside it.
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
   the Deployfile, its approval, a key, the log, the database or the program; and no table numbers its records.
6. Every SQL statement in the source is prepared against the tables of the database and those that the program makes itself,
   in an empty copy. A statement that does not fit is reported with its function (J012), with exit code 1. The database is not changed.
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

- Every audit event goes to the log, one on a line, after the time in milliseconds. The first is `deployment.started`. If the log
  cannot be written, a program does not start (J012) and a server stops (R050). Programs without routes write their events
  when they end.
- With `https = true` a request needs `X-Forwarded-Proto: https` (403), `Origin` MUST begin with `https://`, only the names in
  `hosts` are accepted, and every answer has `Strict-Transport-Security: max-age=31536000`. The proxy MUST set this header and
  `X-Forwarded-For` itself.
- Requests above `requests_per_minute` get 429. With `https` the address is the last one in `X-Forwarded-For`, and otherwise that
  of the connection, where the header has no meaning. An IPv6 address counts by its first 64 bits.

**Limits of this.** Whoever controls the computer or the private key of the server can run anything. An older version that was deployed with the
same rules still runs. A server needs the source. A program that `exec` starts is outside of all of this.

Acceptance: `conformance/deploy.json`; attack tests for changed packages, records, controls and signatures, for an artifact
that is not made from the source beside it, and for every way to start a program around the Deployfile.

## 14. Standard library


| Built-in | Src | Run | Capability | Static rule and result label | Runtime behaviour |
| --- | --- | --- | --- | --- | --- |
| `json(x)` | 1 | 2 | | S is B030; label of x | `json.build(x, shape)`, 14.1; deep S is R030; result Json |
| `json.parse[T](s)` | 1 | 2 | | label of s with U | 14.1; what does not fit T is R040 |
| `json.read[T](s)` | 1 | 2 | | label of s with U | 14.1; `some` of a T, or `none` if s does not fit T |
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
Anything in this table makes an artifact version 4, `id.new`, `id.parse` and the type `Id` version 5, `secret.equals` version 6, and `file`, `json.read`,
`http.try_get` and `http.try_post` version 9. `json.build`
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
- The limits stop the program in `json.read` too: more than 127 lists and objects inside each other, a list or object with too many items, and too
  much memory are R012, whatever else the text contains.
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
program  = "module" IDENT { import | needs } { login | route | [ "pub" ] ( struct | function ) } ;
login    = "login" STRING "=>" name "," name ;
route    = "route" IDENT STRING ( "public" | ( "guard" "(" name ")" | "login" ) [ "shared" ] ) "=>" name ;
```

- The method is `GET`, `POST`, `PUT`, `PATCH` or `DELETE`. `HEAD` is answered like `GET`, without the body. `{name}` in a
  path stands for one part that is not empty. A path does not end in `/`.
- Routes stand in the entry module, which declares `http.serve` with one port. A route that says neither `public`, `guard`
  nor `login` is B001. Two routes that one request could match are B005.
- A public handler is `fn(req: Request) -> Html`, `-> Json` or `-> Answer`. A guard is `fn(req: Request) -> Option[Str]` and
  says who is signed in. If it gives `none` or an empty name, the answer is 403 and the handler does not run. Otherwise the
  handler gets the name as its second parameter: `fn(req: Request, user: Str)`. Anything else is B040.
- Behind `login` the handler also gets the name of the person as its second parameter. Without a session the visitor is sent
  to the log-in page and the handler does not run.
- `Request` is a built-in struct with `method`, `path`, `query`, `form`, `headers` and `body`. `method` and `body` are Str;
  the others are `Map[Str]`, headers with names in lower case. All of it is {U}, and fields named like a secret are {U, S}
  (6.5). For a form `body` is empty.
- On a route with a guard or behind the log-in, a query or a file name that uses the request must also use who is signed in
  (6.5), unless the route says `shared`: everyone who is signed in may see and change the same data.

**Answers.** `Answer` is a built-in type without a text form, and only these built-ins and `file` make one. `page(x)` is a page,
`not_found(x)` is a page with status 404, and `redirect("/orders/{id}")` sends the visitor on with status 303, so that a
reload does not send a form again. The argument of `redirect` is a template like a URL in `html` (6.4): its literal text
begins with exactly one `/` and holds no `#`, backslash or space (B020), and every hole is one encoded piece. The runtime
checks the parts again (R020) and refuses a finished target that would leave the server or that has a part `.` or `..`
(R040). `Answer` cannot be the name of a struct (B005).

**Files.** `file(p)` answers with a file. It needs `fs.read` and has every rule that `fs.read` has: for a literal path (6.2), for the
place of a file and how it is opened (8), for a secret (B030, R030) and for the person who is signed in (B035, R037). It is on
record as `fs.read`. It changes nothing, so a GET route may use it.

- The ending of the name decides on `Content-Type`, without regard to case: `png`, `jpg`, `jpeg`, `gif`, `webp`, `avif`, `ico`, `mp3`,
  `mp4`, `webm` and `woff2`, and with `Content-Disposition: attachment` `svg`, `pdf`, `txt`, `csv`, `json` and `zip`. The types of `txt` and
  `csv` have `; charset=utf-8`. Nothing else is sent, so that no file can become a page or a script of this server.
- The answer is that for an unknown address, with status 404, if the ending is another one, if there is no such file, if it is a folder, or if the
  system does not take the name. The same holds on every system if a part of the path begins with a dot, ends with a dot or
  space, holds a control character or `~` and a digit, or is a device of Windows such as `con.png`. A path out of the granted folders is R021
  as always, and any other error R050.
- If the source has the end of the name, it is B021 for a file that is never sent.
- A file has at most 16 MiB (R012). Every 64 bytes consume one unit of fuel, and the file counts as memory until the handler is
  done. Files on their way to visitors have at most 256 MiB together; beyond that the answer is 503. Parts of a file (`Range`) are not sent.
- The bytes are sent as they are. The program never sees them: `==` compares two such answers by their normalised paths and not by
  what is in the files. Two answers for files that are missing are equal.

**Log-in.** `login "/path" => account, page` stands in the entry module, at most once (B005). The path has no values and is
not `/logout`. The runtime answers three requests itself, and a route that would take one of them is B005: `GET` of the path
shows the page, `POST` of the path checks a name and a password, and `POST /logout` ends the session.

- `account` is `fn(name: Str) -> Option[Str]` and gives the stored password hash, or `none`. `page` is `fn(form: Html) ->
  Html` and puts the form of the runtime into a page. Neither may reach anything that changes data (B012, R020).
- The program never sees the password, the session or the cookies of the log-in, which are taken out of `headers`.
- A session has 32 random bytes in the cookie `__Host-doom` with `Path=/; Secure; HttpOnly; SameSite=Lax`. The runtime keeps
  their SHA-256, in memory. Every log-in begins a new session and ends the one the browser had. A value that the runtime did
  not make, and two cookies with one name, count as none. One person has at most 10 sessions; the oldest goes first.
- A session ends after 30 minutes without a request and after 8 hours in any case. `--session-idle` and `--session-total`
  can shorten this and not lengthen it. `account` is asked again at each request; if its answer is not the one of the
  log-in, the session is over.
- A wrong name, a wrong password and a try that came too soon get the same answer with status 403. A wrong name and a wrong
  password take the same work. What was typed is not shown again.
- After 5 wrong passwords in a row the next try waits 1 minute, and the wait doubles up to 1 hour. Tries count for the name
  without regard to case and for the account that it finds. An account is never locked for good. A browser on which the
  person signed in before has the cookie `__Host-doom-known` and a count of its own, so that strangers cannot lock anyone
  out. A count is forgotten after 24 hours.
- Passwords are checked beside the program, two at a time, while 16 wait. More get 503.
- After the log-in the visitor goes back to the page they wanted, if a GET route of the program answers it, or else to a
  page of the program without values, `/` first.

**Forged requests.** For every method but GET and HEAD the runtime decides before any code of the program runs. With
`Sec-Fetch-Site`, only `same-origin` and `none` pass. Without it, `Origin` MUST name the same host and port as `Host`. With
neither the request is refused (403). A program cannot switch this off. So that nobody goes around it, a GET route from
which `db.exec`, `fs.write`, `exec`, `net.send` or `http.post` can be reached is B012, and such a call while a GET is
answered is R020.

**Host names.** `Host` MUST be `localhost` or `127.0.0.1` with the port, or a name given with `--host` (421), so that a page
of another site cannot reach the server by giving its own name the address of this machine.

**Reading.** What two readers could understand in different ways is refused with 400: a line without CR LF, a folded header,
a repeated `Host`, `Origin`, `Cookie`, `Authorization`, `Content-Length`, `Content-Type` or `Sec-Fetch-Site`, any
`Transfer-Encoding`, a body with GET, a target that is not a path, a `.`, `..`, `/` or `\` hidden in a part of the path, a
field name that appears twice, control characters, and text that is not UTF-8. `multipart` and compressed bodies are 415.
Limits: 8 KiB for the request line, 32 KiB and 100 lines of headers, 1,000 fields, 1,000,000 characters (413), 10 seconds
for the whole request (408), 64 open connections. Each connection closes after one answer. A Deployfile can lower them (13.5).

**Answering.** `doom run` runs `main` first and then serves on 127.0.0.1, or on the address given with `--listen`, until it
is stopped. It speaks HTTP/1.1 without TLS, which a proxy in front of it adds. Requests are handled one at a time, each with
its own values and fuel; the guard and the handler share it. A doomed `main` serves nothing. A doomed request gets 500
without details, and the server goes on: if one doom stopped it, any visitor who finds a failing request could switch it
off. **All or nothing:** what a request changes in the database is kept if the request is answered, and undone if it is
doomed. Files, programs and other servers are outside this. A secret in the answer is R030, and a result that is not Html,
Json or Answer is R004. Every answer has these headers, and programs cannot set any:

```
Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'
X-Content-Type-Options: nosniff
Referrer-Policy: same-origin
Cross-Origin-Opener-Policy: same-origin
Cross-Origin-Resource-Policy: same-origin
Cache-Control: no-store
```

**Artifact.** `routes` beside `modules` is a list of `{ "method", "path", "handler": "<module>.<function>" }`, each with one
of `"public": true`, `"guard": "<module>.<function>"` and `"login": true`, and with `"shared": true` only beside the last
two. `login` beside `modules` is `{ "path", "account", "page" }`. The judge refuses any other form, two routes that meet, a
route that takes a request of the log-in, and a `login` route without the log-in (J001); a function that does not exist,
that is private to another module or that takes another number of parameters (J004); and routes in a program whose entry
module does not declare `http.serve` (J006). `http.serve` without routes and a log-in without a route are declared for
nothing (J009).

**Audit.** `http.request` with method, route and status; `http.refused` with status and reason. Neither has the path, the
query or a header, which can hold personal data. They are written before the answer is sent. `db.undone` says that the
changes of a doomed request were undone. `login.ok`, `login.failed` and `login.slowed` have the name only if there is such
an account, because people sometimes type a password into the wrong field. `login.ended` has the name and the reason.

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

`log(x)` writes one line to stderr, whatever the text of x contains: `log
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
| `list.contains(l, x)` | Bool | compares like `==`; `x` is Int, Bool, Str or Id (B040), and never a list or map (R004) |
| `list.range(from, to)` | List[Int] | `from` up to but without `to`; empty if `to <= from` |

- `text` arguments are Str. Html, Json and Id are B040 and R004: a part of a page is no page.
- `text.decimal` reads an optional `-`, digits, optionally a point with digits after it, and optionally an exponent as in JSON
  (`e` or `E`, a sign, digits). Digits are 0 to 9. White space, `+` in front, and a point without digits on both sides are
  `none`. It rounds to the nearest unit, and a half away from zero. The Int keeps the labels of the text, also U. So the number that a
  visitor sent is B042 and R041 where it could name a record (6.6).
- **Secrets.** A secret in any argument, also inside a list, is B036 and R038. A few calls would otherwise tell all of it, and
  how many parts there are says something too.
- **Labels.** The result, and each part that is new, has the deep labels of all arguments. Items of a list keep their own as
  well. `list.contains` drops *number*, like `==`.
- **Who is signed in.** The label *who* (6.5) becomes *personal*. What was made from the name of a person need not be that
  name any more: `text.replace(user, user, x)` is only `x`. So a query or file name has to use the name as the server passed it,
  also on a route that is `shared`. An item that `list.slice`, `list.reverse` or `list.sort` did not change keeps *who*.
- **Limits and fuel.** The limits of section 7 are checked before memory is used. Every 64 bytes read or written consume one
  unit of fuel, an item counts as 24 bytes, and sorting n items counts all of them about log2(n) times.
- Case and white space beyond ASCII are left alone. The answer then does not depend on a version of Unicode, and no letter
  turns into an ASCII one after a program looked for that.
- As with all groups of built-ins, a module cannot be called `text` or `list` (B005). A variable can.

Acceptance: conformance cases for the attack each area prevents: `library.json`, `flaws.json`, `records.json`,
`secrets.json`, `text.json`, `outside.json`, `server.json` and `files.json`.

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
conformance/         case files, all.py, run.py, interop.py, patterns.py, fuzz.py, libraries.py, verdict.schema.json, fixture/
examples/            example programs with static types, and a package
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
| Texts and lists | The functions of 14.8 | `text.json`; forged artifacts with a secret in every argument |
| Servers that fail | `http.try_get`, `http.try_post`, `json.read` and `text.decimal` (14.1, 14.4, 14.8) | `outside.json`; forged artifacts; servers that break off, talk nonsense or have no certificate |
| Tools | `doom new` (2.6), `doom check` (2.1), `doom fmt` (2.4), `doom test` (2.5), messages as data (2.3), editors (2.7), approval of the Doomfile (12.4) | no artifact that the judge accepts causes R099 or a panic (`conformance/fuzz.py --only artifacts`) |
| Deployment | `doom pack`, `doom deploy`, the Deployfile and `*.deployed` (13.5) | `deploy.json`; attack tests of 13.5 |

Rules for every part:

- Never weaken a check, widen a limit or delete a conformance case to make a test pass.
- Every new sink or effect gets: a capability, a label rule, a runtime re-check, an audit event and attack cases.
- Any panic or unexpected error in the runtime MUST surface as R099 and exit code 3, never as a crash.
- Keep the documents current in the same change as the code.
