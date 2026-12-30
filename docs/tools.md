# Tools

| Command | Does |
| --- | --- |
| `doom new name` | a directory with a `Doomfile`, a program and its test |
| `doom check [app.doom]` | finds everything that is wrong, like `doom build`, and writes nothing. Also for a file with tests |
| `doom build [app.doom]` | checks, repairs, and writes a sealed `app.doomed` |
| `doom run app.doomed` | judges the artifact and runs it. `--input NAME=VALUE`, `--db FILE`, `--root DIR`, `--audit`, `--fuel N` |
| `doom judge app.doomed` | only judges it. `--trust KEY.pub`, `--policy FILE` |
| `doom inspect app.doomed` | shows manifest, repairs and bytecode |
| `doom prove [app.doom]` | which [contracts](contracts.md) and calculations cannot fail, and which the machine has to check |
| `doom test`, `doom fmt` | see below |
| `doom add folder` | copies a module that somebody else wrote into the package and [pins it](packages.md#using-a-module-that-somebody-else-wrote) |
| `doom lsp` | serves [editors](editors.md): errors while you type, names, layout |
| `doom guide [topic]` | prints these guides, also without a network |
| `doom explain [CODE]` | what a code means, why, and a wrong and a right program |
| `doom keygen`, `doom approve`, `doom pack`, `doom deploy` | [signing and deployment](packages.md) |

Exit codes: 0 success, 1 the build was refused, 2 the judge refused the artifact, 3 the program was doomed.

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
you have not read yet. `examples/notes_test.doom` tests the notes example.

## Guides without a network

`doom guide` lists the guides that belong to this version of the command, and `doom guide language` prints one. The beginning of a
name is enough. A coding agent finds the whole language there, up to the specification.

## Errors as data

`doom check --json` and `doom build --json` report everything that is wrong at once: file, line, code, message and CWE number, and for each broken
rule the reason, the fix, and a wrong and a right program. A coding agent can correct its program from that alone. `doom explain
B042` shows the same for one rule. No comment, option or setting switches a rule off.

## The record of effects

`doom run --audit` writes one JSON line for each effect: statements, files, requests, log-ins, redactions. Secrets are never
in it.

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
| Commands | `doom new`, `doom add`, `doom check`, `doom build`, `doom judge`, `doom run`, `doom inspect`, `doom test`, `doom fmt`, `doom explain`, `doom guide`, `doom lsp`, `doom approve`, `doom keygen`, `doom pack`, `doom deploy` |
| Runtime stop | `DOOMED` |
| Environment | `DOOM_BUILD_KEY`, `DOOM_SECRET_<NAME>`, `DOOM_APPROVER` |
