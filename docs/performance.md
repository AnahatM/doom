# Performance

Doom checks the label of every value it touches, and it still finishes each of these tasks before Python does.

![Time for five small tasks in seven languages](assets/speed.svg)

| Task | Python 3.12 | Doom |
| --- | --- | --- |
| Start and print | 33 ms | 14 ms |
| 7 million calls | 202 ms | 182 ms |
| Arithmetic in loops, 11 million steps | 499 ms | 373 ms |
| 200 pages of 1,000 lines | 108 ms | 99 ms |
| 20,000 SQL statements | 76 ms | 48 ms |

The times are for whole processes with start-up. A request to a web server takes about as long as in Python, under a millisecond
on one computer.

The labels themselves cost little: about 9% in a program that only calls functions, 3 to 4% in loops and pages, and nothing measurable
with a database.

## What is fast, and what is not

- Numbers are calculated in place, and a call copies and allocates nothing. Instructions that often stand together, such as
  `n = n + 1` or `if n < 10`, run as one step and cost the fuel of all of them.
- A text, list, map or page that nobody else holds grows in place. So `items = html("{items}<li>...")`, `text = text + more`
  and `list = push(list, x)` in a loop take as long as what they add.
- If a second variable holds the old value, the new one is a copy, as the language says. `put` and a list with a second owner
  cost time for each item they already have.
- An SQL statement is read once and kept ready. What depends on the visitor is checked for every run.
- `password.hash` and `password.verify` take their time on purpose.

## Limits

A program has a budget, so that no input can keep a computer busy. Going over a limit stops the program, or only the one request.

| Limit | Value |
| --- | --- |
| Instructions (fuel) | 2,000,000 for `main`, and again for each request. `--fuel` or the `Doomfile` changes it |
| Depth of calls | 200 |
| One text, one list | 1,000,000 characters, 100,000 items |
| Memory of all values | 512 MiB |

## Measure it

```
cargo build --release
python3 docs/compare/bench.py --only doom,python
```

Checks may become faster but never fewer: a change of the runtime has to pass every case and the fuzzer
([CONTRIBUTING.md](../CONTRIBUTING.md)).
