# Editors

## Visual Studio Code

The extension in [`editors/vscode`](../editors/vscode) colours `.doom`, `Doomfile` and `Deployfile`, shows errors with their fix while you
type, marks what the compiler repaired and which contracts are proved, explains and completes names, formats with `doom fmt`, and has commands for *Build* and *Run
tests*.

1. Put `doom` on your `PATH`, or set `doom.path` to its whole path.
2. Install the extension: take `doom-vscode.vsix` from a [release](https://github.com/AnahatM/doom/releases), or pack it yourself.

```
cp LICENSE editors/vscode/
cd editors/vscode
npx @vscode/vsce package --out doom-vscode.vsix
code --install-extension doom-vscode.vsix
```

A `.doom` file below a folder with a `Doomfile` is checked with its whole package, any other file by itself. In a folder that you do
not trust the extension only colours, and starts nothing.

## Neovim

[`editors/nvim`](../editors/nvim) needs Neovim 0.10 or later and `doom` on your `PATH`. Copy it to where Neovim looks for packages:

```
mkdir -p ~/.local/share/nvim/site/pack/doom/start
cp -r editors/nvim ~/.local/share/nvim/site/pack/doom/start/doom
```

On Windows the folder is `%LOCALAPPDATA%\nvim-data\site\pack\doom\start`. It has colours and starts `doom lsp` for each package.

## Sublime Text

Copy [`Doom.tmLanguage`](../editors/sublime/Doom.tmLanguage) into the folder `Packages/User`, which *Preferences > Browse Packages*
opens. For errors and names install the package *LSP* and put
[`LSP.sublime-settings`](../editors/sublime/LSP.sublime-settings) into its settings.

## Every editor with a language client

`doom lsp` speaks the Language Server Protocol over stdin and stdout: errors while you type, repairs and proved contracts as hints, layout, explanations of
codes and names, definitions, outline and completion. For Helix, for instance, this goes into `languages.toml`:

```
[language-server.doom]
command = "doom"
args = ["lsp"]

[[language]]
name = "doom"
scope = "source.doom"
file-types = ["doom"]
roots = ["Doomfile"]
comment-token = "//"
language-servers = ["doom"]
```

The server reads source files, runs no program, writes nothing and uses no network. Opening a folder that you have not read yet is safe.

## Without a server

Editors that read TextMate grammars can use
[`doom.tmLanguage.json`](../editors/vscode/syntaxes/doom.tmLanguage.json). For the rest there is the command:

| To | Run | Result |
| --- | --- | --- |
| show errors | `doom check --json app.doom` | JSON on standard output: `findings` with `file`, `line`, `code`, `message` and `fix`, and `hardened` for repairs. Exit code 1 if there are errors |
| format | `doom fmt app.doom` | changes the file. `--check` only looks |
| run tests | `doom test --json` | JSON with one entry for each test and each function with a contract, and the smallest values with which it fails |
| explain a code | `doom explain B030 --json` | reason, fix, and a wrong and a right program. [The same as a page](errors.md) |

Without `--json` an error is one line, `app.doom:12: error[B030]: message`, which most editors can be taught to follow.
