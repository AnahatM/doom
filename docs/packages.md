# Packages, signing and deployment

After this page you can split a program into modules, use one that somebody else wrote without trusting it, let a person approve what a program may do, and
put it on a server that believes nobody.

## A package

A program can have several modules, and each one declares its own capabilities. `users.doom` may use the
database but cannot send anything over the network itself, even when the module that calls it can:

```
module users
needs db

pub struct User { id: Id, name: Str }

pub fn find(name: Str) -> List[User] {
    return db.query[User]("SELECT id, name FROM users WHERE name = '{name}'")
}
```

`main.doom` in the same directory writes `import users` and calls `users.find(name)`. Names without `pub` stay
private to their module.

When a module gets too long, split it without a change for its users. After `pub import shop_prices` in `shop.doom`, everybody who imports `shop`
can call `shop.price(...)`, although the function stands in `shop_prices.doom`. It keeps the capabilities of its own file. A name that would mean
two things is an error (B005), and only modules of the same folder can be passed on.

A `Doomfile` describes the package. Its `[grants]` are a ceiling set by whoever deploys it: the build stops if the
source asks for more, and `doom run` does not start an artifact that needs more.

```
[package]
name = "directory"
version = "0.1.0"
entry = "src/main.doom"

[grants]
db = true
net = ["audit.example.com"]

[grants.module.users]
db = true
```

```
cd examples/package
doom build
doom run directory.doomed --input name=alice --audit
```

## Using a module that somebody else wrote

There is no registry, and a build fetches nothing. `doom add` copies the module into `vendor/`, where you can read it, and pins its
text in the `Doomfile`:

```
$ doom add ../downloads/csv
added vendor/csv  modules: csv
it asks for: none
it may use:  none
To use it, write: import csv
```

```
[dependencies.csv]
path = "vendor/csv"

[dependencies.csv.sha256]
csv = "28b4790546ac5009bd938b2cdf9af1977dac04239381268eed95fc2ba35fa7a7"

[dependencies.csv.grants]        # what it may do at most
```

- **What it may do is up to you.** A dependency starts with no permission at all. If it asks for one, write it under its `grants`, or
  let `doom add --grant` do that. It has to fit into the `[grants]` of the package as well, and `doom run` checks it again.
- **Nobody changes it unnoticed.** If one letter of it is different, nothing builds (B015): not here, not in a test, and not on
  the server that builds the package again.
- **A new version** comes with `doom add ../downloads/csv --replace`. It keeps the permissions of the old one and gets no more, so
  an update that suddenly wants the network does not build.
- **It cannot reach into your program.** It sees the modules of its own folder and other dependencies, and you see only the module
  with its name.

Three libraries come with `doom` itself. They are copied and pinned in the same way, and nothing is fetched:

| Command | Adds |
| --- | --- |
| `doom add ui` | [whole web pages](ui.md): tables, forms, dialogs, charts |
| `doom add ai --grant` | [questions to the models of Anthropic](ai.md), with permission for this one server and key |
| `doom add chat` | [questions to every other model](ai.md#other-services-and-models-on-your-own-machine), also on your own machine. It needs no permission |

If a module needs another one that is not in its folder, `doom add` says which, and you add that one first. A name can stand for one
module only; `--as` names the module to use if the folder is called differently.
[`examples/dependency`](../examples/dependency) shows all of this, with a test that tries the module with a hundred lists of awkward
texts.

## Approving the rules

If an agent writes the program, it can usually write the `Doomfile` too. `doom approve` lets a person sign what the
`Doomfile` allows. After that, a build, a test and a run refuse any other rules, as long as they are told whose approval
counts:

```
doom approve --key me.doomkey                 # shows the rules and writes Doomfile.approval
doom build --approver me.doomkey.pub          # or set DOOM_APPROVER on the build machine
```

Keep `me.doomkey` where the agent cannot read it.

## Signing

A signature shows that an artifact came from your build. Create a key pair once, keep `release.doomkey` secret and off
the machines that only run programs, and give them `release.doomkey.pub`:

```
doom keygen release
doom build app.doom --sign release.doomkey --verdict app.verdict.json
doom judge app.doomed --trust release.doomkey.pub --policy policy.toml
doom run app.doomed --trust release.doomkey.pub
```

A `Doomfile` can require this for every run, with `keys = ["release.doomkey.pub"]` under `[trust]`. `app.verdict.json`
lists the capabilities and every automatic repair for a pipeline or a reviewer. The signature covers the artifact and
not that file, so let `doom judge` decide what may be deployed: `policy.toml` has a `[grants]` section like the one above.

## Deploying on a server

A server does not have to trust the build it is given. The developer packs source and program into one signed file:

```
doom pack --sign ann.doomkey                             # writes app.doompack
```

The server has a `Deployfile` with its own rules, for example:

```
[server]
key = "server.doomkey.pub"

[trust]
keys = ["ann.doomkey.pub"]

[grants]
db = true
"http.serve" = ["8080"]

[limits]
requests_per_minute = 120
workers = 4

[site]
hosts = ["www.example.com"]
https = true
proxies = ["127.0.0.1"]

[files]
root = "site"
database = "app.db"
log = "effects.log"
sessions = "sessions"
```

```
doom keygen server                                       # once
doom deploy app.doompack --key server.doomkey            # builds again, checks, signs, writes app.deployed
doom run app.deployed
doom deploy app.doompack --key server.doomkey --check    # after an update of Doom: does it still pass?
```

`doom deploy` refuses a program with a known flaw, with more permissions than the server grants, without the secrets it
needs, or with a query that does not fit the real tables. It repairs nothing. `doom run` then accepts only what was deployed
here, under the rules that are in the `Deployfile` now, and writes every effect to the log.

`sessions` keeps people signed in when the server is started again. `workers` is how many pages it makes at the same time, 1 to 8.
[Web programs](web.md#many-visitors-at-once) explains both.

To try it with the examples (PowerShell on Windows, or with `cp` in place of `copy`):

```
cd examples/package
doom keygen ann
doom pack --sign ann.doomkey -o ../server/directory.doompack
copy ann.doomkey.pub ../server/
cd ../server
doom keygen server
doom deploy directory.doompack --key server.doomkey
doom run directory.deployed --input name=alice
```

`effects.log` then shows what the program did. Change a number in the `Deployfile`, and the program does not start until it is
deployed again.

With `https = true` put a proxy in front that speaks HTTPS and sets `X-Forwarded-Proto` and `X-Forwarded-For` itself, and name it in
`proxies`. [Running a program for others](running.md) has the files for systemd, a container, Caddy and nginx, and shows how to
ask whether the server is well, how to read its log and how to stop it.
