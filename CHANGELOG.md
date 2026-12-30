# Changelog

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
