<p align="center">
  <a href="https://doom-lang.com/"><picture><source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/head.jpg" /><img src="docs/assets/head.webp" alt="Insecure code is doomed. The programming language with built-in security." width="100%" /></picture></a>
</p>

<p align="center">
  <a href="https://github.com/doom-lang/doom/releases"><img src="https://img.shields.io/github/v/release/doom-lang/doom?style=flat-square&labelColor=24292f&color=1f6feb" alt="The newest release" /></a>
  <a href="#start"><img src="https://img.shields.io/badge/runs_on-Linux_%7C_Windows_%7C_macOS-8250df?style=flat-square&labelColor=24292f" alt="Runs on Linux, Windows and macOS" /></a>
  <img src="https://img.shields.io/badge/conformance-4%2C151_cases-2ea043?style=flat-square&labelColor=24292f" alt="4,151 conformance cases" />
  <img src="https://img.shields.io/badge/unsafe_Rust-forbidden-b7410e?style=flat-square&labelColor=24292f&logo=rust&logoColor=white" alt="Unsafe Rust is forbidden" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-57606a?style=flat-square&labelColor=24292f" alt="Apache 2.0 license" /></a>
</p>

<p align="center">
  <a href="https://doom-lang.com/#try"><img src="https://img.shields.io/badge/Break_it_in_your_browser-b4ff00?style=for-the-badge" alt="Break it in your browser" /></a>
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

## Start

```sh
curl -fsSL https://raw.githubusercontent.com/doom-lang/doom/main/install.sh | sh    # macOS and Linux
irm https://raw.githubusercontent.com/doom-lang/doom/main/install.ps1 | iex         # Windows, in PowerShell
```

Ready to run on Linux and Windows with x86-64. On a Mac and on ARM it [builds from source](docs/getting-started.md#build-it-from-source), with Rust and a C compiler.

Or let your coding agent do it. Paste this:

```text
Set up Doom from https://github.com/doom-lang/doom and read its skill.
```

### Your first program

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

### With an agent, and in a pipeline

An agent learns the language from [one page](docs/short.md), gets every error at once with its fix, and can repair what has one right answer. `doom review` shows
you what the program may do, and what became wider. [More for agents.](docs/agents.md)

[setup-doom](https://github.com/doom-lang/setup-doom) checks each pull request in GitHub Actions:

```yaml
- uses: doom-lang/setup-doom@v1
  with: { version: 0.2.0, check: true, test: true, fmt: true }
```

### Attack it

The examples contain no security code. `python3 examples/attack.py` attacks all of them, in about three seconds:

<img src="docs/assets/attack.svg" alt="24 of 24 attacks stopped" width="100%" />

The same 20 mistakes, written in seven languages, built with default settings and then attacked:

<img src="docs/assets/flaws.svg" alt="Flaws stopped, of 20: Doom 20, Python 5, Rust 4, Java 3, C# 3, C 1, C++ 0" width="100%" />

[Run the comparison yourself.](docs/compare/README.md)

### Speed

<img src="docs/assets/speed.svg" alt="Time for five small tasks in seven languages, the fastest first in each" width="100%" />

[How this was measured.](docs/performance.md)

## What is in it

| | |
| --- | --- |
| **[Web programs](docs/web.md)** | Routes that must say who may call them, uploads, jobs, and pages that change without a reload. Many visitors at once, without locks |
| **[Pages with `ui`](docs/ui.md)** | Tables, forms, dialogs and charts without HTML by hand, and without a script |
| **[Accounts](docs/accounts.md)** | One line: joining by e-mail, codes from an app, lost passwords, sessions |
| **[Data](docs/database.md)** | SQLite, tables that change with the program, and wrong SQL found before it runs. A page that opens a record by its id and forgets whose it is does not compile |
| **[APIs, agents and models](docs/api.md)** | JSON checked against a type, OpenAPI, functions that AI agents may call, and [questions to models](docs/ai.md) without a way for a secret into them |
| **[Contracts](docs/contracts.md)** | What must hold, checked in every call, and proved where it can be |
| **Sealed artifacts** | Only judged bytecode runs. Ed25519 signatures, a record of every repair, builds repeated on the server |

[What is new in 0.2](CHANGELOG.md), and [what comes next](ROADMAP.md).

## Learn more

| | |
| --- | --- |
| **New to Doom** | [Beginner's guide](docs/beginners-guide.md) ([PDF](docs/pdf/beginners-guide.pdf)), [Getting started](docs/getting-started.md), [Cookbook](docs/cookbook.md) |
| **The language** | [On one page](docs/short.md), [in full](docs/language.md), [contracts](docs/contracts.md), [error codes](docs/errors.md), [specification](SPEC.md) |
| **Making things** | [Web programs](docs/web.md), [`ui`](docs/ui.md), [data](docs/database.md), [accounts](docs/accounts.md), [APIs](docs/api.md), [AI models](docs/ai.md) |
| **Working with it** | [Tools](docs/tools.md), [editors](docs/editors.md), [packages and deployment](docs/packages.md), [running a server](docs/running.md) |
| **Why it holds** | [Security model](docs/security.md), [the paper](docs/paper.md) ([PDF](docs/pdf/doom-paper.pdf)), [architecture](docs/architecture.md), [questions](docs/questions.md) |

To build along: [seven guides](https://github.com/doom-lang/doom-guides). To read and run: [five working apps](https://github.com/doom-lang/doom-apps). For your agent:
[the knowledge base](https://github.com/doom-lang/doom-knowledge).

Attacks are the most welcome contribution. [CONTRIBUTING.md](CONTRIBUTING.md) has the rules and the commands, and [SUPPORT.md](SUPPORT.md) says where to ask.
Please report a hole in private, as [SECURITY.md](SECURITY.md) says.

<!-- more of doom: doom-lang/art/more.py writes this part -->

## More of Doom

<p>
  <a href="https://github.com/doom-lang/doom"><img src="https://raw.githubusercontent.com/doom-lang/doom-lang/main/art/repositories/doom.svg" alt="doom: the language" width="246" /></a>
  <a href="https://github.com/doom-lang/doom-apps"><img src="https://raw.githubusercontent.com/doom-lang/doom-lang/main/art/repositories/doom-apps.svg" alt="doom-apps: five working apps" width="246" /></a>
  <a href="https://github.com/doom-lang/doom-guides"><img src="https://raw.githubusercontent.com/doom-lang/doom-lang/main/art/repositories/doom-guides.svg" alt="doom-guides: seven guides" width="246" /></a>
  <a href="https://github.com/doom-lang/doom-knowledge"><img src="https://raw.githubusercontent.com/doom-lang/doom-lang/main/art/repositories/doom-knowledge.svg" alt="doom-knowledge: notes for agents, in Obsidian" width="246" /></a>
  <a href="https://github.com/doom-lang/setup-doom"><img src="https://raw.githubusercontent.com/doom-lang/doom-lang/main/art/repositories/setup-doom.svg" alt="setup-doom: a GitHub Action" width="246" /></a>
  <a href="https://github.com/doom-lang/doom-audit"><img src="https://raw.githubusercontent.com/doom-lang/doom-lang/main/art/repositories/doom-audit.svg" alt="doom-audit: checks any app for known flaws" width="246" /></a>
</p>

<p>
  <a href="https://doom-lang.com/"><img src="https://img.shields.io/badge/Website-doom--lang.com-2f8034?style=flat-square&labelColor=24292f&logo=googlechrome&logoColor=white" alt="Website: doom-lang.com" height="24" /></a>
  <a href="https://doom-lang.com/docs/"><img src="https://img.shields.io/badge/Docs-doom--lang.com/docs-0a7ea4?style=flat-square&labelColor=24292f&logo=readthedocs&logoColor=white" alt="Documentation: doom-lang.com/docs" height="24" /></a>
  <a href="https://www.youtube.com/@Doom-lang"><img src="https://img.shields.io/badge/YouTube-@Doom--lang-ff0033?style=flat-square&labelColor=24292f&logo=youtube&logoColor=white" alt="YouTube: @Doom-lang" height="24" /></a>
  <a href="https://x.com/doom_lang"><img src="https://img.shields.io/badge/X-@doom__lang-536471?style=flat-square&labelColor=24292f&logo=x&logoColor=white" alt="X: @doom_lang" height="24" /></a>
  <a href="https://www.instagram.com/doom.lang/"><img src="https://img.shields.io/badge/Instagram-@doom.lang-d62976?style=flat-square&labelColor=24292f&logo=instagram&logoColor=white" alt="Instagram: @doom.lang" height="24" /></a>
</p>

### Developed by Anahat Mudgal

<p>
  <a href="https://anahatmudgal.com"><img src="https://img.shields.io/badge/Portfolio-anahatmudgal.com-796eb3?style=flat-square&labelColor=24292f&logo=googlechrome&logoColor=white" alt="Portfolio: anahatmudgal.com" height="24" /></a>
  <a href="https://github.com/AnahatM"><img src="https://img.shields.io/badge/GitHub-AnahatM-1f6feb?style=flat-square&labelColor=24292f&logo=github&logoColor=white" alt="GitHub: AnahatM" height="24" /></a>
</p>

### Licence and name

[Apache License 2.0](LICENSE). Doom is an early preview and has not been audited.

<sub>*Doom* is used in its old sense of a judgment. This project is not affiliated with, sponsored by or endorsed by id Software, ZeniMax Media or Microsoft.
DOOM is a registered trademark of its owner for video games. The project uses the ordinary English word and does not use the game's logo, artwork, file formats
or terminology.</sub>

<!-- end of more of doom -->
