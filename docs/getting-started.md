# Getting started

After this page you have Doom on your computer, a program of your own with a test, and an idea of what happens when you write something that
is not allowed.

## Install it

On macOS and Linux:

```
curl -fsSL https://raw.githubusercontent.com/doom-lang/doom/main/install.sh | sh
```

On Windows, in PowerShell:

```
irm https://raw.githubusercontent.com/doom-lang/doom/main/install.ps1 | iex
```

`doom --version` says whether it worked. Where there is no download for your kind of computer, the installer builds Doom from its source, which
needs what is said [below](#build-it-from-source). Colours and errors while you type come with [an extension for your editor](editors.md).

## Write a program

```
doom new hello
cd hello
doom dev --input name=Ann
```

`doom new` makes a package that works: a program in `src/main.doom`, its tests, and a `Doomfile` that says what the program may do. `doom dev` checks,
tests and runs it, and does it again whenever you save a file. Leave it running, and change `return "Hello, {name}!"` into something else.

Now add a line to `main`:

```
    print(fs.read("notes.txt"))
```

The program does not run any more, and the last good one stays:

```
src/main.doom:12: error[B010]: 'fs.read' needs capability 'fs.read', which this module does not declare
```

It would read a file, and nobody said that it may. `doom explain B010` tells you why there is such a rule, and what to write.

## Run it

```
$ doom build
built hello.doomed  signed=no  capabilities: none

$ doom run hello.doomed --input name=Ann
Hello, Ann!
```

Source never runs. `doom build` makes a sealed artifact, and `doom run` judges it again before the first instruction.

## Choose what you want to make

| For | Begin with | Then read |
| --- | --- | --- |
| a page with a form and a database | `doom new board --web` | [Web programs](web.md), [Pages with `ui`](ui.md) |
| a site with accounts | `doom new notes --login` | [Accounts and e-mail](accounts.md) |
| JSON for other programs, and tools for AI agents | `doom new tasks --api` | [JSON, OpenAPI and tools for agents](api.md) |
| a command that reads files and writes a report | `doom new sales --tool` | [The language](language.md), [Cookbook](cookbook.md) |

Each of them has a README that says how to start it. If you have never programmed, take the [beginner's guide](beginners-guide.md) first. If a coding
agent writes for you, [set it up](agents.md).

## Examples

They are in the repository, in [`examples/`](../examples). `doom build examples/hello.doom` writes `examples/hello.doomed`.

| Example | Shows |
| --- | --- |
| [`hello.doom`](../examples/hello.doom) | functions, lists, a loop |
| [`userlookup.doom`](../examples/userlookup.doom) | careless code that is safe anyway: string-built SQL, raw output, a printed secret |
| [`exfiltrate.doom`](../examples/exfiltrate.doom) | hostile code. It does not compile |
| [`report.doom`](../examples/report.doom) | JSON and maps, and files in two folders and nowhere else |
| [`access_log.doom`](../examples/access_log.doom) | text functions, counting and sorting: a report from the log of a web server |
| [`members.doom`](../examples/members.doom) | a list from a spreadsheet, with a message for each line that cannot be used |
| [`bank.doom`](../examples/bank.doom) | contracts on accounts, all of them proved |
| [`poll.doom`](../examples/poll.doom) | a poll with buttons and bars |
| [`guestbook.doom`](../examples/guestbook.doom) | a public page that shows what strangers write |
| [`notes.doom`](../examples/notes.doom) | private records, and a log-in with a table of the program itself; [`notes_test.doom`](../examples/notes_test.doom) tests it |
| [`webhook.doom`](../examples/webhook.doom) | signed messages from another service |
| [`package/`](../examples/package) | two modules with different permissions |
| [`dependency/`](../examples/dependency) | a module that somebody else wrote, pinned and without permissions |
| [`server/`](../examples/server) | the rules of a server that builds and signs what it runs |
| [`running/`](../examples/running) | a unit for systemd, a container and a proxy for such a server |

`python3 examples/attack.py` attacks all of them and says what happened.

## Build it from source

You need stable Rust 1.94 or later and a C compiler, which builds the SQLite that is part of Doom.

```
git clone https://github.com/doom-lang/doom
cd doom
cargo build --release
```

| System | C compiler |
| --- | --- |
| Linux | `gcc` or `clang`, for example from `build-essential` |
| macOS | `xcode-select --install` |
| Windows | Visual Studio Build Tools, or the `x86_64-pc-windows-gnu` toolchain with WinLibs GCC |

The command is `./target/release/doom`, on Windows `doom.exe`. Put its folder on your path. `doom icons` shows the files of Doom with
[their icons](editors.md#icons) in your file manager; the installer does that by itself.

Next: [the language](language.md).
