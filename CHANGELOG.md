# Changelog

## 0.2.0

Update with the installer, and build your programs again with this version.

### Security

- The rule that a page behind a log-in uses who is signed in (B035, R037) follows the name further: through JSON, calculations, lookups and joined texts. The
  machine checks the same when a program runs. The usual `owner = {user}` is as before.
- `print("user: {name}")` writes a line break in a name from outside as `\n`, and what controls a terminal as an escape, so nobody can add a line that looks like one of the
  program. It holds however the text was joined. A value alone on its line keeps its line breaks.
- A file named after a person is found only under exactly this name, also on Windows and macOS.
- The installers stop when a download or its checksum fails, and build only the source of the version that was asked for.

### What may need a change in your program

- B035 is stricter. The name has to be the same on every way that leads to a query: a variable that is `user` on one side of an
  `if` and a value of the request on the other was stopped at run time before, and does not build any more. Neither does a
  query that relies on `int(user) + 1` alone.
- A text with the name in it needs a literal between the name and everything else, such as `"{user}:{x}"`. It stops with R037 for a
  person whose name has this character in it. `hash(user)` never has, and comparing each value by itself is better still.
- What another server or program answers to something of a request is that of a request too: a query with nothing else than such an
  answer needs `{user}` as well.
- For the files of a person, R037 also stops names with an empty part such as `notes//{user}`, with `~` and a digit, with a
  person's name that has a `/` or `\` in it, and on Windows and macOS those that are spelled in other letters than on the disk.
  `hash(user)` is a safe name for a folder.
- A function can have 1,000 variables, and no more.
- `required`, `checked`, `selected`, `disabled`, `hidden` and 16 more attributes that say something by being there take a Bool. Before, `false` was written as
  `required="false"`, which browsers read as required. A text or a number there does not build any more (B040); `doom check --fix` repairs a text.
- A list as the whole value of an attribute does not build any more (B040). It was written with its brackets, as in `class="[a, b]"`. Write
  `let all = text.join(classes, " ")`, and then `class="{all}"`.
- A cell of an untyped `db.query` beside an attribute that can be left out, such as `selected`, does not build (B040). Give `str(x)` a name with `let`, or use a typed query.
- `Time` and `Upload` are types of the language, so a struct cannot have these names. A module cannot be called `account`, `mail`, `personal` or `upload`.
- A server holds its database for itself: a second one with the same file does not start. While a program uses `app.db` there are now also `app.db-wal` and `app.db-shm`, so
  copy a database with `doom db backup`.
- A program that was deployed goes on running. To deploy it again, pack it again with this version, because the server compares what both make of the source.
- `print` writes `\n` for a line break from outside that has other text on its line. If the text has several lines on purpose, give it lines of its own:
  `print("Letter:\n{letter}")`.
- `hardened` of `doom build --json` lists your own code only. For dependencies there is their number, in `hardened_in_dependencies`; `doom prove` does the same.
- `doom add ui`, `doom add ai` and `doom add chat` mean libraries of Doom. If a folder of yours has this name, write `doom add ./ui`.

Nothing else is known. Of the 1,392 single programs in the tests of 0.1.0 one is refused now: it joins a name with another text. All others, the examples and five larger
programs build without a change, and what 0.1.0 built of them gives the same answers on the new machine.

### The language

- Fields in texts, `"{user.name}"`. `??` and `let name = option else { return }` for what may be missing. `if` as a value, `break` and `continue`.
- Lists from lists, `[x.name for x in xs if x.open]`. Texts of several lines between `"""`. Constants with `const`, also lists.
- `enum` with a `match` that names every variant, and `State.name`, `State.parse` and `State.all`.
- `pub import` passes on the names of a module, so that a library can have several files.
- 24 more functions on texts, lists, dates and files, such as `text.lines`, `text.line`, `text.pad`, `list.join`, `list.sum`, `time.parse`, `time.format`, `fs.lines` for logs of
  up to 1 GiB, and `fs.append`.
- [Contracts](docs/contracts.md) in more places: `invariant`, `decreases`, `check`, `keeps` for every value of a struct, and `all` and `any` for lists.
  `doom prove` says why something is not proved, with values and a line to write.

### Pages and servers

- [`ui`](docs/ui.md), a library for whole pages: tables, forms that check what comes back, dialogs, charts and themes, without HTML by hand and without a permission.
- `live` on a route: the page changes without a reload, with one small script that belongs to Doom. Programs still cannot add their own.
- [Accounts](docs/accounts.md) that Doom keeps: `login "/login" accounts`, with codes from an app, joining and lost passwords by e-mail, and a page with the
  own sessions. `fresh "5m"` asks for the password again.
- `mail.send`, which writes to nobody whom a visitor chose.
- Files from visitors with `upload`, and `file` gives downloads the name of the file.
- Jobs: `every "10m" => clean` and `daily "03:00" => report`.
- Requests that change nothing are answered side by side. Changes still run one after the other, so there is nothing to lock.
- An `Option` in an attribute leaves it out, values may stand in a `<meta>` that describes the page, and `text.url` makes the address of a page.

### Data

- [`migrate`](docs/database.md) changes tables once for each database, completely or not at all. `doom check` tries every statement on the tables of the
  program (B046), and `doom db` shows what ran and makes a copy while the server runs.
- With `--sessions` a restart signs nobody out.
- Many `db.exec` in `main` are fast: they are written to the disk together, and always before the program prints, sends or writes anything.

### APIs, agents and models

- [Routes that take JSON of a type](docs/api.md), `json.answer` with a status, descriptions with `///`, and `doom api`, which writes OpenAPI 3.1.
- `tools "/mcp"` and `tool`: functions of a program that AI agents may call over the Model Context Protocol, with the rules of the pages.
- [`doom add ai` and `doom add chat`](docs/ai.md) ask AI models. No secret gets into a question, and a text about a person who is signed in only with
  `personal.share` (B045, R044). `aside` on a route lets nobody else wait for the answer.

### Tools

- `doom dev` checks, tests and runs again after every change. `doom check --fix` repairs what has one right answer.
- `doom review` shows what a program may do, and between two versions what became wider.
- `doom mcp` gives coding agents all of this without a shell, and `doom guide --short` is the language on one page.
- A test can read `status` and `body` of an `Answer`.
- Messages and JSON write paths with `/` on every system.
- `doom new` has `--web`, `--login`, `--api` and `--tool`.
- A program that is stopped says in which line, and which calls led there. `doom run --trace` shows every step.
- Messages for mistakes that people bring from other languages say what to write instead.
- `doom icons` gives the files of Doom their icons in Windows and Linux, and the editors have them too.

### Running a program for others

- [A private address](docs/running.md) with health and numbers for Prometheus, `doom status`, `doom stop`, a log as JSON with a name for each request, and
  `proxies` for servers behind a proxy. Files for systemd, a container, Caddy and nginx are in `examples/running`.

### Fixed

- `doom check` is much faster for programs in which many functions call each other: 0.1.0 took seconds for a chain of 2,000.
- B035 no longer refuses a program because it passes the name through a function of its own, such as `count(id, same(user))`.

## 0.1.0

The first public version.

- The language: static types, modules with capabilities, templates that keep data and code apart, labels on every value.
- Contracts: `requires` and `ensures`, checked by the machine for every call, and `doom prove`, which shows the ones that cannot fail.
- Functions on texts and lists: `text.split`, `text.join`, `text.replace`, `list.sort`, `list.range` and eleven more.
- The compiler, the judge and the runtime in Rust, and a reference of the core language in Python.
- Web server with routes, log-in, protection of records, and `file` for pictures and downloads; HTTPS client; SQLite; files; JSON; passwords.
- Programs that go on when another server fails, with `http.try_get` and `http.try_post`; `json.read` for JSON that others write, and `text.decimal` for decimal numbers.
- Signing, approval of a package's rules, and deployment on a server that builds again what it is given.
- `doom new`, `doom check`, `doom fmt`, `doom test`, `doom explain`, `doom guide`, and errors as data with `doom build --json`.
- `doom lsp`, a language server, with setups for VS Code, Neovim and Sublime Text.
- Dependencies: `doom add` copies a module into the package, pins its text, and gives it no permission of its own accord.
- Tests with parameters, which `doom test` tries with many values and reduces to a small example when they fail. Functions with contracts are tried the same way, without a test.
- 1,655 conformance cases, a fuzzer, and a comparison with six other languages.
