# Comparison with six other languages

The same tasks and the same flaws in Doom, C, C++, Rust, C#, Java and Python.

![Flaws that got through](../assets/flaws.svg)

![Time for five small tasks](../assets/speed.svg)

## Repeat it

```
cargo build --release
python3 docs/compare/bench.py               # speed. A language without a compiler here is left out and named
python3 docs/compare/bench.py --web         # the same small site in Doom, C#, Java and Python
python docs/compare/flaws.py                # the 20 flaws. Windows only
python docs/compare/flaws.py --strict       # with the recommended warnings of each compiler
python3 docs/assets/draw.py                 # draws the charts again from results-*.txt
```

Both scripts build everything in a temporary folder. All languages use the SQLite that Doom is built with.
The stored results are from one Windows 11 computer with 32 threads, Doom 0.1.0, GCC 16.1, Rust 1.94, .NET 10.0.401, Java 25 and
Python 3.12.

## The 20 flaws

**The programs in `flaws.py` are unsafe on purpose, and the key in them is invented.** Each one is built with the default
settings and gets one input that uses the flaw. `results-flaws.txt` has what happened, word by word.

| Name | Flaw | In Doom |
| --- | --- | --- |
| `sql` | SQL built from strings | refused |
| `page` | visitor's text in a page | escaped |
| `command` | visitor's text in a shell command | refused |
| `path` | `../` in a file name | stopped |
| `key`, `literal` | a key, a password in the source | refused |
| `log` | a key written to the output | redacted |
| `host` | the visitor chooses the server | refused |
| `fast` | a password stored with a fast hash | refused |
| `ignored` | a password check whose answer nobody reads | refused |
| `missing` | a value that is not there is used | refused |
| `outside`, `overflow`, `endless` | an index out of bounds, a number that is too large, a loop without an end | stopped |
| `freed`, `race` | memory used after it was freed, two threads and one counter | cannot be written |
| `library` | a helper module reads a private file | refused |
| `record` | somebody else's record under the next number | refused |
| `clear` | a password stored as it is | refused |
| `forged` | a line break forges a second line of output | **gets through** with `print`; `log` prevents it |

This project chose the flaws, so the list favours what Doom looks for. Many of them do not happen to a careful author, or with
a good framework or an extra checker. The comparison shows what a language does by itself. The two threads of `race` meet by
chance, so C, C# and Java can differ from run to run.
