<p align="center">
  <img src="docs/assets/banner.svg" alt="Doom: insecure code is doomed" width="100%" />
</p>

<p align="center">
  <img src="https://img.shields.io/badge/conformance-4%2C151_cases-b4ff00?style=flat-square&labelColor=04140b" alt="4,151 conformance cases" />
  <img src="https://img.shields.io/badge/unsafe-forbidden-b4ff00?style=flat-square&labelColor=04140b&logo=rust&logoColor=b4ff00" alt="Unsafe code is forbidden" />
  <img src="https://img.shields.io/badge/Rust-1.94+-b4ff00?style=flat-square&labelColor=04140b&logo=rust&logoColor=b4ff00" alt="Rust 1.94 or later" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-b4ff00?style=flat-square&labelColor=04140b" alt="Apache 2.0 license" /></a>
  <img src="https://img.shields.io/badge/status-research_prototype-b4ff00?style=flat-square&labelColor=04140b" alt="Research prototype" />
</p>

<p align="center">
  <a href="https://doom-lang.com/"><img src="https://img.shields.io/badge/Break_it_in_your_browser-b4ff00?style=for-the-badge" alt="Break it in your browser" /></a>
  <a href="#install"><img src="https://img.shields.io/badge/Install-2f8034?style=for-the-badge" alt="Install" /></a>
  <a href="https://doom-lang.com/docs/"><img src="https://img.shields.io/badge/Documentation-1d4f27?style=for-the-badge" alt="Documentation" /></a>
  <a href="SPEC.md"><img src="https://img.shields.io/badge/Specification-04140b?style=for-the-badge" alt="Specification" /></a>
</p>

**Doom is a programming language with built-in security, enforced at the machine level.** You write ordinary code. The compiler
repairs what it can and refuses what it cannot. Then the Doom machine labels every value and checks every effect while the program
runs, even if somebody wrote the bytecode by hand. A program that breaks the rules is *doomed*: it stops there.

- **Injection, leaked keys and broken access control do not compile.**
- **Every value is labelled** as untrusted, secret or personal, and the label decides where it may go.
- **Nothing happens without permission.** A module names the files, servers, programs and secrets it needs, and gets nothing else.
- **No off switch.** No flag, comment or setting turns a check off.

> [!NOTE]
> Doom 0.2 is an early preview and has not been audited.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/doom-lang/doom/main/install.sh | sh    # macOS and Linux
irm https://raw.githubusercontent.com/doom-lang/doom/main/install.ps1 | iex         # Windows, in PowerShell
```

Ready to run on Linux and Windows with x86-64. On a Mac and on ARM it [builds from source](docs/getting-started.md#build-it-from-source), with Rust and a C compiler.

## Your first program

```sh
doom new board --web && cd board
doom dev --db board.sqlite        # http://localhost:8080
```

That is a page with a form, a database and tests. Now write something careless, as `lookup.doom`:

```rust
module lookup
needs db, secrets("API_KEY")

struct User { bio: Str }

fn main() {
    let key = secret("API_KEY")
    print("debug: key is {key}")

    let name = input("name")
    for user in db.query[User]("SELECT bio FROM users WHERE name = '{name}'") {
        respond(html("<li title=\"{name}\">{user.bio}</li>"))
    }
}
```

SQL with a value in it, raw HTML and a printed key are three security bugs in most languages. Doom repairs what has one right answer:

```console
$ doom build lookup.doom
lookup.doom:8: hardened: print(): secret value is redacted at output
lookup.doom:11: hardened: db.query(): 1 interpolation(s) compiled to bound parameters
lookup.doom:12: hardened: html(): 2 interpolation(s) HTML-escaped by the compiler
```

And it refuses what has none. Add `net.send(name, key)` after line 10, and there is no program any more:

```console
lookup.doom:11: error[B010]: 'net.send' needs capability 'net', which this module does not declare
lookup.doom:11: error[B030]: secret value flows into net.send(); secrets may only be printed (redacted) or hashed; ...
lookup.doom:11: error[B031]: untrusted value chooses the network destination in net.send()
build refused: no artifact was produced
```

## How it works

<img src="docs/assets/pipeline.svg" alt="Source, compiler, judge, runtime" width="100%" />

## What you get

| | |
| --- | --- |
| **[Web programs](docs/web.md)** | Routes that must say who may call them, uploads, jobs, and pages that change without a reload. Many visitors at once, without locks |
| **[Pages with `ui`](docs/ui.md)** | Tables, forms, dialogs and charts without HTML by hand, and without a script |
| **[Accounts](docs/accounts.md)** | One line: joining by e-mail, codes from an app, lost passwords, sessions |
| **[Data](docs/database.md)** | SQLite, tables that change with the program, and wrong SQL found before it runs. A page that opens a record by its id and forgets whose it is does not compile |
| **[APIs, agents and models](docs/api.md)** | JSON checked against a type, OpenAPI, functions that AI agents may call, and [questions to models](docs/ai.md) without a way for a secret into them |
| **[Contracts](docs/contracts.md)** | What must hold, checked in every call, and proved where it can be |
| **Sealed artifacts** | Only judged bytecode runs. Ed25519 signatures, a record of every repair, builds repeated on the server |

[What is new in 0.2](CHANGELOG.md), [what comes next](ROADMAP.md), and [five working apps](https://github.com/doom-lang/doom-apps).

## With your agent, and in your pipeline

Paste this into your coding agent:

```text
Set up Doom from https://github.com/doom-lang/doom and read its skill.
```

It learns the language from [one page](docs/short.md), gets every error at once with its fix, and can repair what has one right answer. `doom review` shows you what the program may do, and what
became wider. [More for agents.](docs/agents.md)

[setup-doom](https://github.com/doom-lang/setup-doom) checks each pull request in GitHub Actions, on Linux and Windows:

```yaml
- uses: doom-lang/setup-doom@v1
  with: { version: 0.2.0, check: true, test: true, fmt: true }
```

## Attack it

The examples contain no security code. `python3 examples/attack.py` attacks all of them, in about three seconds:

<img src="docs/assets/attack.svg" alt="24 of 24 attacks stopped" width="100%" />

The same 20 mistakes, written in seven languages, built with default settings and then attacked:

<img src="docs/assets/flaws.svg" alt="Flaws that got through, of 20" width="100%" />

[Run the comparison yourself.](docs/compare/README.md)

## Speed

<img src="docs/assets/speed.svg" alt="Time for five small tasks in seven languages" width="100%" />

[How this was measured.](docs/performance.md)

## Documentation

| | |
| --- | --- |
| **New to Doom** | [Beginner's guide](docs/beginners-guide.md) ([PDF](docs/pdf/beginners-guide.pdf)), [Getting started](docs/getting-started.md), [Cookbook](docs/cookbook.md), [seven guides to build along with](https://github.com/doom-lang/doom-guides) |
| **The language** | [On one page](docs/short.md), [in full](docs/language.md), [contracts](docs/contracts.md), [error codes](docs/errors.md), [specification](SPEC.md) |
| **Making things** | [Web programs](docs/web.md), [`ui`](docs/ui.md), [data](docs/database.md), [accounts](docs/accounts.md), [APIs](docs/api.md), [AI models](docs/ai.md) |
| **Working with it** | [Tools](docs/tools.md), [editors](docs/editors.md), [packages and deployment](docs/packages.md), [running a server](docs/running.md) |
| **Why it holds** | [Security model](docs/security.md), [the paper](docs/paper.md) ([PDF](docs/pdf/doom-paper.pdf)), [architecture](docs/architecture.md), [questions](docs/questions.md) |

## Contributing

Attacks are the most welcome contribution. [CONTRIBUTING.md](CONTRIBUTING.md) has the rules and the commands, and [SUPPORT.md](SUPPORT.md) says where to
ask. Please report a hole in private, as [SECURITY.md](SECURITY.md) says.

## Author

[Anahat Mudgal](https://github.com/AnahatM), [anahatmudgal.com](https://anahatmudgal.com). Follow Doom: [doom-lang.com](https://doom-lang.com/), [YouTube](https://www.youtube.com/@Doom-lang), [X](https://x.com/doom_lang),
[Instagram](https://www.instagram.com/doom.lang/)

## Licence and name

[Apache License 2.0](LICENSE).

*Doom* is used in its old sense of a judgment. This project is not affiliated with, sponsored by or endorsed by id Software,
ZeniMax Media or Microsoft. DOOM is a registered trademark of its owner for video games. The project uses the ordinary English
word and does not use the game's logo, artwork, file formats or terminology.
