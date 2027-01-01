# Performance

What the checks cost, what is fast, and which limits a program has. Doom checks the label of every value it touches, and it finishes four of our five small tasks before Python does;
for long pages it needs 10% more time than Python.

![Time for five small tasks in seven languages](assets/speed.svg)

| Task | Python 3.12 | Doom |
| --- | --- | --- |
| Start and print | 20 ms | 6 ms |
| 7 million calls | 182 ms | 152 ms |
| Arithmetic in loops, 11 million steps | 449 ms | 164 ms |
| 200 pages of 1,000 lines | 82 ms | 91 ms |
| 20,000 SQL statements | 59 ms | 38 ms |

This is the processor time of whole processes with all their threads, start-up included. Other programs were running meanwhile. So the
languages took turns, the time that a program waits does not count, rounds with too much other work were repeated, and each number is the
median of 11 rounds. The picture shows Java and C# with the threads that translate a program while it runs, so on a clock they would look better.

A page with a query takes 0.14 ms less than in Python, with a new connection each time. For 16 visitors at once, Doom answers 14,800 such pages a second and Python 13,800 of them.
Python is Starlette behind uvicorn there. Its small built-in server, which answers one request after the other and is not meant for the open network,
needs 0.33 ms for the page. All read the same rows from a file with a write-ahead log and send the same page.

Pages are answered side by side, and one that waits for another server keeps nobody else waiting. These are requests per second by the
clock, the middle of the best third of 9 rounds. The visitors were on the same computer, with 32 threads and other work on it, so the
numbers show the difference and not the limit:

| Visitors at once | 1 | 4 | 16 |
| --- | --- | --- | --- |
| A page of 1,000 rows, side by side | 920 | 3,600 | 7,700 |
| The same, one after the other | 930 | 1,300 | 1,300 |
| A page of 20 rows while a request waits 2 s, side by side | 3,000 | 11,100 | 15,700 |
| That page while a request waits, one after the other | 2 | 4 | 16 |

A copy of Doom whose labels are all empty is not measurably faster in the same tasks. It still has room for a label in each value, so this does not show what a machine without any would save.

Beside 0.1.0, measured in pairs: loops over numbers take less than half the time, calls of functions 19% less and the database 5% less. Long pages take about 9% more,
in part because a text now remembers which part of it came from a visitor and whose name is in it. Programs of more than 1,000 lines take 5 to 8% longer to build.

## What is fast, and what is not

- Numbers are calculated in place, and a call copies and allocates nothing. Instructions that often stand together, such as
  `n = n + 1` or `if n < 10`, run as one step and cost the fuel of all of them.
- A text, list, map or page that nobody else holds grows in place. So `items = html("{items}<li>...")`, `text = text + more`
  and `list = push(list, x)` in a loop take as long as what they add.
- If a second variable holds the old value, the new one is a copy, as the language says. `put` and a list with a second owner
  cost time for each item they already have.
- An SQL statement is read once and kept ready. What depends on the visitor is checked for every run.
- A contract costs what the same `if` would: about a tenth of a microsecond for a short condition, each time it is checked, also if it is
  proved. `all` and `any` cost a loop over the list, and so does an `invariant` with one of them in every round.
- `password.hash` and `password.verify` take their time on purpose, about 20 to 40 milliseconds. At a log-in other threads do that. In a handler
  every other change waits, so a page on which strangers choose a password needs a limit: `doom new --login` lets ten people join in one minute.
- Changes of visitors run one after the other, and each waits until the disk has it. A page never waits for a change.
- The numbers for an operator are counted without a lock, for every answer, whether somebody asks for them or not. That and the name of a
  request cost less than can be measured.
- With `--sessions` only a log-in, a log-out and a wrong password wait for the disk, a few milliseconds each. What is written is one line, whatever the number of
  people is.

## Limits

A program has a budget, so that no input can keep a computer busy. Going over a limit stops the program, or only the one request. To split the lines of a CSV
file and add up what is in them, 2,000,000 steps are enough for about 5,000 lines; for more, start it with a larger `--fuel`.

| Limit | Value |
| --- | --- |
| Instructions (fuel) | 2,000,000 for `main`, and again for each request and each job. `--fuel` or the `Doomfile` changes it |
| Depth of calls | 200 |
| Views in views, for one statement | 50,000 words, once each view and each part behind `WITH` is put in its place. Long statements cost fuel by their length |
| One text, one list | 1,000,000 characters, 100,000 items |
| Memory of all values | 512 MiB, for all requests together |
| Requests that only read, at the same time | as many as there are processors, at most 8. `--workers` or the `Doomfile` lowers it |
| One form with files, and all at the same time | 16 MiB, 128 MiB |
| One file for `fs.lines` | 1 GiB, at most 10,000 lines or 16 MiB at once |

## Measure it

```
cargo build --release
python3 docs/compare/bench.py --only doom,python
python3 docs/compare/bench.py --web --only doom      # one visitor, and many at once
```

Checks may become faster but never fewer: a change of the runtime has to pass every case and the fuzzer
([CONTRIBUTING.md](../CONTRIBUTING.md)).
