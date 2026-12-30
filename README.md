<p align="center">
  <img src="docs/assets/banner.svg" alt="Doom: insecure code is doomed" width="100%" />
</p>

<p align="center">
  <img src="https://img.shields.io/badge/conformance-1%2C655_cases-b4ff00?style=flat-square&labelColor=04140b" alt="1,655 conformance cases" />
  <img src="https://img.shields.io/badge/unsafe-forbidden-b4ff00?style=flat-square&labelColor=04140b&logo=rust&logoColor=b4ff00" alt="Unsafe code is forbidden" />
  <img src="https://img.shields.io/badge/Rust-1.94+-b4ff00?style=flat-square&labelColor=04140b&logo=rust&logoColor=b4ff00" alt="Rust 1.94 or later" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-b4ff00?style=flat-square&labelColor=04140b" alt="Apache 2.0 license" /></a>
  <img src="https://img.shields.io/badge/status-research_prototype-b4ff00?style=flat-square&labelColor=04140b" alt="Research prototype" />
</p>

<p align="center">
  <a href="https://doom.anahatmudgal.com/"><img src="https://img.shields.io/badge/Break_it_in_your_browser-b4ff00?style=for-the-badge" alt="Break it in your browser" /></a>
  <a href="docs/getting-started.md"><img src="https://img.shields.io/badge/Get_started-2f8034?style=for-the-badge" alt="Get started" /></a>
  <a href="docs/README.md"><img src="https://img.shields.io/badge/Documentation-1d4f27?style=for-the-badge" alt="Documentation" /></a>
  <a href="SPEC.md"><img src="https://img.shields.io/badge/Specification-04140b?style=for-the-badge" alt="Specification" /></a>
</p>

**Doom is a programming language with built-in security, enforced at the machine level.** You write ordinary code. The compiler
repairs what it can and refuses what it cannot. Then the Doom machine labels every value and checks every effect while the program
runs, even if somebody wrote the bytecode by hand. A program that breaks the rules is *doomed*: it stops there.

- **Injection, leaked keys and broken access control do not compile.**
- **Every value is labelled** as untrusted, secret or personal, and the label decides where it may go.
- **Nothing happens without permission.** A module names its files, servers and secrets, and gets nothing else.
- **No off switch.** No flag, comment or setting turns a check off.

> [!NOTE]
> Doom 0.1 is an early preview and has not been audited yet.

## Get started

Paste this into your coding agent:

```text
Set up Doom from https://github.com/AnahatM/doom and read its skill.
```

Or do it yourself:

```sh
curl -fsSL https://raw.githubusercontent.com/AnahatM/doom/main/install.sh | sh    # macOS and Linux
irm https://raw.githubusercontent.com/AnahatM/doom/main/install.ps1 | iex         # Windows, in PowerShell

doom new hello && cd hello
doom test
doom build && doom run hello.doomed --input name=Ann
```

## See it

SQL glued together from strings, raw HTML, a key printed for debugging. In most languages every one of them is a security bug:

```rust
module lookup
needs db, secrets("API_KEY")

struct User { name: Str, bio: Str }

fn main() {
    db.exec("CREATE TABLE users (name TEXT, bio TEXT)")
    db.exec("INSERT INTO users VALUES ('alice', '<b>admin</b>')")

    let key = secret("API_KEY")
    print("debug: key is {key}")

    let name = input("name")
    for user in db.query[User]("SELECT name, bio FROM users WHERE name = '{name}'") {
        let bio = user.bio
        respond(html("<li title=\"{name}\">{bio}</li>"))
    }
}
```

```console
$ doom build lookup.doom
lookup.doom:11: hardened: print(): secret value is redacted at output
lookup.doom:14: hardened: db.query(): 1 interpolation(s) compiled to bound parameters
lookup.doom:16: hardened: html(): 2 interpolation(s) HTML-escaped by the compiler

$ doom run lookup.doomed --input name=alice
[REDACTED]
<li title="alice">&lt;b&gt;admin&lt;/b&gt;</li>

$ doom run lookup.doomed --input "name=x' OR '1'='1"
[REDACTED]
```

Add `net.send(name, key)` after line 13, and there is no program any more:

```console
lookup.doom:14: error[B010]: 'net.send' needs capability 'net', which this module does not declare
lookup.doom:14: error[B030]: secret value flows into net.send(); secrets may only be printed (redacted) or hashed; ...
lookup.doom:14: error[B031]: untrusted value chooses the network destination in net.send()
build refused: no artifact was produced
```

## How it works

<img src="docs/assets/pipeline.svg" alt="Source, compiler, judge, runtime" width="100%" />

Every value remembers where it came from, also at run time, and that decides where it may go:

<img src="docs/assets/labels.svg" alt="The labels of values: untrusted, secret, personal, number" width="100%" />

## Attack it

The examples contain no security code. `python3 examples/attack.py` attacks all of them, in about three seconds:

<img src="docs/assets/attack.svg" alt="24 of 24 attacks stopped" width="100%" />

The same 20 mistakes, written in seven languages, built with default settings and then attacked:

<img src="docs/assets/flaws.svg" alt="Flaws that got through, of 20" width="100%" />

[Run the comparison yourself.](docs/compare/README.md)

## Speed

<img src="docs/assets/speed.svg" alt="Time for five small tasks in seven languages" width="100%" />

[How this was measured.](docs/performance.md)

## Features

| | |
| --- | --- |
| **Capabilities** | A module declares the files, servers, programs and secrets it needs, and gets nothing else |
| **Web server** | Routes that must say who may call them, sessions, log-in, protection from forged requests, strict headers |
| **Records** | A signed-in page that forgets to ask whose data it shows does not compile, and neither do records numbered 1, 2, 3 |
| **Secrets** | Never shown, never sent, and never what a program decides by |
| **Sealed artifacts** | Only judged bytecode runs. Ed25519 signatures, a record of every repair, builds repeated on the server |
| **For coding agents** | `doom build --json` gives every error with reason, fix and a right program. No comment or flag silences one |

## Guides

| Guide | |
| --- | --- |
| [Beginner's guide](docs/beginners-guide.md), [PDF](docs/pdf/beginners-guide.pdf) | Learn Doom with five small programs |
| [The paper](docs/paper.md), [PDF](docs/pdf/doom-paper.pdf) | Why Doom exists, how it works, and how it was tested |
| [Getting started](docs/getting-started.md) | Build it, run the examples, write a first program |
| [The language](docs/language.md) | Types, capabilities, templates, `expect`, secrets |
| [Contracts](docs/contracts.md) | What a function needs and promises, and what is proved |
| [Security model](docs/security.md) | Guarantees, what is trusted, how it is tested, known limits |
| [Cookbook](docs/cookbook.md) | Short programs to copy |
| [Web programs](docs/web.md) | Routes, log-in, calls to other servers |
| [Packages and deployment](docs/packages.md) | Modules, approval, signing, servers |
| [Tools](docs/tools.md), [editors](docs/editors.md), [error codes](docs/errors.md) | Commands, VS Code, and every message explained |
| [Architecture](docs/architecture.md) | How the code is built |

## Roadmap

Version 0.2 is in work: shorter syntax, enums, side by side requests, accounts, live pages, and more for coding agents. [ROADMAP.md](ROADMAP.md) has all
of it, and what is not planned.

## Contributing

Attacks are the most welcome contribution. [CONTRIBUTING.md](CONTRIBUTING.md) has the rules and the commands. Please report a
hole in private, as [SECURITY.md](SECURITY.md) says.

## Author

[Anahat Mudgal](https://github.com/AnahatM), [anahatmudgal.com](https://anahatmudgal.com)

## Licence and name

[Apache License 2.0](LICENSE).

*Doom* is used in its old sense of a judgment. This project is not affiliated with, sponsored by or endorsed by id Software,
ZeniMax Media or Microsoft. DOOM is a registered trademark of its owner for video games. The project uses the ordinary English
word and does not use the game's logo, artwork, file formats or terminology.
