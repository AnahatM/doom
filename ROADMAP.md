# Roadmap

What is being built, what comes after it, and what Doom will not do. It changes with what people report:
[open an issue](https://github.com/AnahatM/doom/issues) if something you need is missing. What is finished is in the
[changelog](CHANGELOG.md).

## Doom 0.2

In work now. Nothing here is released yet.

**The language**

- Shorter forms: fields in templates (`"{user.name}"`), `??`, `let ... else`, `if` as a value, `break` and `continue`, constants,
  long strings, lists made from lists.
- `enum` with a `match` that has to name every case.
- Contracts on loops, on all items of a list and on structs, and a prover that says what is missing.

**The machine and the library**

- Requests that only read are answered side by side. Jobs that run at set times. Sessions that survive a restart.
- Dates and times, uploads, large files, more functions on lists and texts.
- Accounts: a second factor, a way back in after a lost password, e-mail.
- The database: tables in versions, and every statement checked against them when the program is built.
- Every stop of a running program names the file, the line and the function.
- For operators: health, numbers, request ids in the log, a backup while the program runs.
- A faster machine, with every check still in it.

**Pages**

- `ui`: layouts, tables, forms, dialogs, charts and themes, written in Doom and without any permission.
- Live pages that change without a reload. One small script of the machine does it, and programs still cannot add their own.

**For coding agents and with them**

- `doom mcp`, `doom review`, `doom check --fix`, `doom dev`, `doom guide --short`, and kinds of new projects.
- Functions of a Doom program as tools that an agent may call, under the same log-in and permissions as its pages.
- JSON requests checked against a type, with a description in the OpenAPI format.
- Calls to AI models with answers of a type, and without a way for a secret into the question.

## After 0.2

- Downloads for macOS and for ARM.
- Tests by GitHub Actions for every contribution.
- A public place for libraries. Today `doom add` copies a module from a folder and pins it.
- Graphics from data in live pages, drawn on the graphics card of the visitor: large charts, maps, scenes.
- PostgreSQL beside SQLite, and one program on several servers.
- A review by security experts from outside the project, before anybody uses Doom for something that matters.

## Not planned

- A switch that turns a check off.
- Native code or scripts of a program's author inside of the machine or the page. It would undo what Doom promises.
- Games, drivers, and heavy calculation. Other languages are made for that.
