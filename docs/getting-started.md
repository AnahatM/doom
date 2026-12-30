# Getting started

## Build it

You need stable Rust 1.94 or later and a C compiler, which builds the SQLite that is part of Doom.

```
git clone https://github.com/AnahatM/doom
cd doom
cargo build --release
```

| System | C compiler |
| --- | --- |
| Linux | `gcc` or `clang`, for example from `build-essential` |
| macOS | `xcode-select --install` |
| Windows | Visual Studio Build Tools, or the `x86_64-pc-windows-gnu` toolchain with WinLibs GCC |

The command is `./target/release/doom`, on Windows `doom.exe`. The examples below call it `doom`; put its folder on your path
or write the whole name.

## Run the examples

```
doom build examples/hello.doom          # writes examples/hello.doomed
doom run examples/hello.doomed
```

Source never runs. `doom build` makes a sealed artifact, and `doom run` checks it again before the first instruction.

| Example | Shows |
| --- | --- |
| [`hello.doom`](../examples/hello.doom) | functions, lists, a loop |
| [`userlookup.doom`](../examples/userlookup.doom) | careless code that is safe anyway: string-built SQL, raw output, a printed secret |
| [`exfiltrate.doom`](../examples/exfiltrate.doom) | hostile code. It does not compile |
| [`report.doom`](../examples/report.doom) | JSON and maps, and files in two folders and nowhere else |
| [`access_log.doom`](../examples/access_log.doom) | text functions, counting and sorting: a report from the log of a web server |
| [`members.doom`](../examples/members.doom) | a list from a spreadsheet, with a message for each line that cannot be used |
| [`bank.doom`](../examples/bank.doom) | contracts on accounts, all of them proved |
| [`poll.doom`](../examples/poll.doom) | a poll with buttons and bars |
| [`guestbook.doom`](../examples/guestbook.doom) | a public page that shows what strangers write |
| [`notes.doom`](../examples/notes.doom) | accounts, log-in and private records; [`notes_test.doom`](../examples/notes_test.doom) tests it |
| [`webhook.doom`](../examples/webhook.doom) | signed messages from another service |
| [`package/`](../examples/package) | two modules with different permissions |
| [`dependency/`](../examples/dependency) | a module that somebody else wrote, pinned and without permissions |
| [`server/`](../examples/server) | the rules of a server that builds and signs what it runs |

To see all of them under attack:

```
python3 examples/attack.py
```

## Write one

```
module greet

fn main() {
    let name = input("name")
    respond(html("<h1>Hello, {name}</h1>"))
}
```

```
$ doom build greet.doom
greet.doom:5: hardened: html(): 1 interpolation(s) HTML-escaped by the compiler
built greet.doomed  signed=no  capabilities: none

$ doom run greet.doomed --input "name=<script>"
<h1>Hello, &lt;script&gt;</h1>
```

Now add `print(fs.read("notes.txt"))`. It does not compile, because the module never said that it reads files. `doom explain
B010` tells you why and shows the line to add.

Next: [the language](language.md).
