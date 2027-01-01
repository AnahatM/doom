# Editors

After this page your editor has colours for Doom, and shows errors and repairs while you type.

## Visual Studio Code

The extension in [`editors/vscode`](../editors/vscode) colours `.doom`, `Doomfile` and `Deployfile`, shows errors with their fix while you
type, offers a quick fix where there is one right answer, marks what the compiler repaired and which contracts are
proved, explains and completes names, formats with `doom fmt`, and has commands for *Build* and *Run tests*.

1. Put `doom` on your `PATH`, or set `doom.path` to its whole path.
2. Install the extension: take `doom-vscode.vsix` from a [release](https://github.com/doom-lang/doom/releases), or pack it yourself.

```
cp LICENSE editors/vscode/
cd editors/vscode
npx @vscode/vsce package --out doom-vscode.vsix
code --install-extension doom-vscode.vsix
```

Programs, sealed programs, the `Doomfile` and keys have [their icons](#icons), unless your icon theme has its own. A sealed program opens as JSON that
cannot be changed, because a change would break the seal.

A `.doom` file below a folder with a `Doomfile` is checked with its whole package, any other file by itself. In a folder that you do
not trust the extension only colours, and starts nothing.

## Neovim

[`editors/nvim`](../editors/nvim) needs Neovim 0.10 or later and `doom` on your `PATH`. Copy it to where Neovim looks for packages:

```
mkdir -p ~/.local/share/nvim/site/pack/doom/start
cp -r editors/nvim ~/.local/share/nvim/site/pack/doom/start/doom
```

On Windows the folder is `%LOCALAPPDATA%\nvim-data\site\pack\doom\start`. It has colours and starts `doom lsp` for each package.
If [nvim-web-devicons](https://github.com/nvim-tree/nvim-web-devicons) or [mini.icons](https://github.com/echasnovski/mini.icons) is there, the files get
icons in lists and trees. What you set for them yourself stays.

## Sublime Text

Copy [`Doom.tmLanguage`](../editors/sublime/Doom.tmLanguage) into the folder `Packages/User`, which *Preferences > Browse Packages*
opens. For errors and names install the package *LSP* and put
[`LSP.sublime-settings`](../editors/sublime/LSP.sublime-settings) into its settings.

For icons in the side bar, from build 4206 on, copy [`Doom.sublime-file-icons`](../editors/sublime/Doom.sublime-file-icons) and the folder
[`icons`](../editors/sublime/icons) into `Packages/User` too, and name the first in *Preferences > Settings*, behind another icon theme if you use one:

```
"file_icon_theme": ["Doom.sublime-file-icons"]
```

## Every editor with a language client

`doom lsp` speaks the Language Server Protocol over stdin and stdout: errors while you type, [quick fixes](tools.md#repairs) for them, what the compiler repaired and which contracts are proved as hints, layout, explanations of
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

## Icons

| Icon | Kind | Files |
| --- | --- | --- |
| <img src="assets/icons/source.svg" width="48" height="48" alt="A dark page with the blade"> | source | `*.doom` |
| <img src="assets/icons/sealed.svg" width="48" height="48" alt="A lime page with the blade and a seal"> | sealed program | `*.doomed`, `*.deployed`, `*.doompack` |
| <img src="assets/icons/project.svg" width="48" height="48" alt="A green page with the blade and lines"> | project file | `Doomfile`, `Deployfile` |
| <img src="assets/icons/key.svg" width="48" height="48" alt="A pale page with a key"> | key | `*.doomkey`, `*.doomkey.pub` |

**In the file manager** the command `doom icons` sets them for you alone, without administrator rights. The installer runs it, unless `DOOM_NO_ICONS` is `1`. `doom icons --remove`
takes away what it added. What opens a file stays as it is.

| System | Shows | Does not show |
| --- | --- | --- |
| Windows | source, sealed programs, private keys | `Doomfile` and `Deployfile`, because Windows goes by the ending of a name, and `.doomkey.pub`, whose ending `.pub` is not ours. If you chose a program that always opens an ending, Windows shows the icon of that program |
| Linux | all four, in file managers that follow freedesktop.org, such as those of GNOME, KDE and Xfce. It needs `shared-mime-info`, which every desktop has | |
| macOS | nothing: Finder takes icons only from applications, and Doom is a command | all |

If another program has an ending already, the command says so and leaves it alone.

**In editors:**

| Editor | Icons |
| --- | --- |
| Visual Studio Code | with the extension, in every icon theme that has none for these files and lets languages show theirs, like the usual one |
| Neovim, Sublime Text | see above |
| Zed | not yet. An extension can only bring [a whole icon theme](https://zed.dev/docs/extensions/icon-themes), which would replace yours, and no icon for one language |
| Helix | none. Its file picker and explorer show [no icons for any file](https://github.com/helix-editor/helix/pull/12369) |
| JetBrains | not yet. Under *Editor > TextMate Bundles* you can add the folder `editors/vscode` [for the colours](https://www.jetbrains.com/help/idea/textmate.html), but an icon needs [a plugin with a file type](https://plugins.jetbrains.com/docs/intellij/registering-file-type.html) |

## Without a server

Editors that read TextMate grammars can use
[`doom.tmLanguage.json`](../editors/vscode/syntaxes/doom.tmLanguage.json). For the rest there is the command:

| To | Run | Result |
| --- | --- | --- |
| show errors | `doom check --json app.doom` | JSON on standard output: `findings` with `file`, `line`, `code`, `message`, `fix` and sometimes `edits`, and `hardened` for repairs. Exit code 1 if there are errors |
| format | `doom fmt app.doom` | changes the file. `--check` only looks, `--json` names the files as data |
| run tests | `doom test --json` | JSON with one entry for each test and each function with a contract, and the smallest values with which it fails |
| explain a code | `doom explain B030 --json` | reason, fix, and a wrong and a right program. [The same as a page](errors.md) |

Without `--json` an error is one line, `app.doom:12: error[B030]: message`, which most editors can be taught to follow.
