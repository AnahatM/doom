# Doom for Visual Studio Code

For [Doom](https://github.com/doom-lang/doom), a programming language in which known security flaws do not compile.

- **Colours** for `.doom`, `Doomfile` and `Deployfile`, with the values inside strings
- **Errors while you type**, each with its fix and a link to the page that explains it, and a quick fix where there is one right answer
- **Names**: what a built-in, a capability or your own function does, where it is defined, an outline, and completion
- **Repairs**: a mark where the compiler bound a value in a query, escaped it in a page or hid a secret
- **One layout** with `doom fmt`, on every save
- **Commands**: *Doom: Build*, *Doom: Run tests*, *Doom: Explain an error code*
- **Icons** for programs, sealed programs, the `Doomfile` and keys, unless your icon theme has its own. Sealed programs open as JSON that cannot be changed, because a change would break the seal
- **Snippets**: `module`, `fn`, `route`, `routelogin`, `login`, `query`, `match`, `test`, `teststop` and more

## Set it up

The extension uses the `doom` command and does not contain it.
[Build it](https://github.com/doom-lang/doom/blob/main/docs/getting-started.md), then put it on your `PATH` or set `doom.path`
to the whole path of the program.

| Setting | Default | |
| --- | --- | --- |
| `doom.path` | `doom` | The command. A bare name is looked up on the `PATH` and never in the project |
| `doom.checkOnSave` | `true` | Show errors |
| `doom.showRepairs` | `true` | Mark what the compiler repaired |

To switch the layout on save off, set `"[doom]": { "editor.formatOnSave": false }`.

## What it starts

Opening a `.doom` file starts `doom lsp`, without a shell. It reads source, runs none of it and writes nothing. Your program runs only
if you run it. Tests run with *Doom: Run tests* and have no effect outside of themselves. In a folder that you do not trust,
nothing is started. Nothing is sent anywhere.

Apache License 2.0.
