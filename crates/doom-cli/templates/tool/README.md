# NAME

Reads a table of sales from `data/` and writes a report to `out/`.

```
doom build
mkdir out
doom run NAME.doomed --input file=sales
```

This reads `data/sales.csv` and writes `out/sales.md`. The program can read and write these two folders and nothing
else, whatever name somebody gives it.

| File | Holds |
| --- | --- |
| `src/main.doom` | reads, writes, and says what happened |
| `src/sales.doom` | the calculation, which needs no permission |
| `src/main_test.doom` | the tests |
| `Doomfile` | what the program may do |

Coding agents begin with [AGENTS.md](AGENTS.md).
