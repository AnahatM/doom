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

Both scripts build everything in a temporary folder. All languages use the SQLite that Doom is built with, except for Python, which has
a copy of its own.
The stored results are from one Windows 11 computer with 32 threads, Doom 0.2.0, GCC 16.1, Rust 1.94, .NET 10.0.401, Java 25 and
Python 3.12.

Other programs were running on that computer, so the languages took turns, the processor time of each process counts instead of the
clock, and rounds with too much other work were repeated. The exact rules, in [`turns.py`](turns.py):

- The time is that of the whole process with all its threads, start-up included, for all languages the same way. Java and C# translate
  a program on further threads while it runs, so on a clock they would look better.
- Each number is the median of 11 rounds. The smallest and the spread stand below it in `results-speed.txt`, and so does how busy the
  computer was.
- Others also slow down a program that never waits, because they share the memory and the cores. So look at the difference between the
  languages and not at the last millisecond.
- For web servers only the clock tells what a visitor sees. They take turns too, and the middle of the best third of 9 rounds counts.

## The web servers

Each of them keeps the same 1,000 rows in a SQLite file with a write-ahead log, runs the same query with a bound value, escapes what it
found, and sends the same page. `bench.py` compares the pages byte by byte, apart from the random ids. Every request comes on a new
connection. Each server is written the way one would for a real program in its language, with up to 8 requests side by side:

| Language | Server | Database |
| --- | --- | --- |
| Doom | `doom run`, with its usual settings | its own connection for each worker |
| Python | Starlette behind uvicorn, 8 processes, `async` functions, no access log ([`served.py`](web/served.py)) | one connection for each process |
| Python alone | `http.server`, one request after the other ([`site.py`](web/site.py)) | one connection |
| C# | ASP.NET Core with Kestrel, no log | 8 connections with a prepared statement each |
| Java | `com.sun.net.httpserver` with 8 threads | 8 connections with a prepared statement each |

"Python alone" needs nothing but Python and was the faster of the two for one visitor in our trials, but Python itself says that this server is not
meant for the open network. The other one was measured with uvicorn 0.41, its `httptools` and Starlette 0.52
(`pip install uvicorn[standard] starlette`). On Windows, uvicorn with several processes sometimes takes a connection that none of them
reads. Such a visitor gives up after 5 seconds and comes again, which can only lower the numbers of Python for many visitors. Doom checks and labels every value, sends headers against known attacks, and counts each
answer for the operator, which none of the others does here.

## The 20 flaws

**The programs in `flaws.py` are unsafe on purpose, and the key in them is invented.** Each one is built with the default
settings and gets one input that uses the flaw. `results-flaws.txt` has what happened, word by word: a line break stands there as `\n`,
and a backslash that a program wrote as `\\`.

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
| `forged` | a line break forges a second line of output | written as `\n` |

What happens to `forged` is about `print` with something else on the line. A value alone on its line keeps its line breaks and can say anything, a text that was stored in a
database or a file is from outside as a whole when it comes back, and `fs.write` and `fs.append` store what they get.

This project chose the flaws, so the list favours what Doom looks for. Many of them do not happen to a careful author, or with
a good framework or an extra checker. The comparison shows what a language does by itself. The two threads of `race` meet by
chance, so C, C# and Java can differ from run to run.
