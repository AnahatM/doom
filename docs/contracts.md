# Contracts

After this page you can write down what must never go wrong, and let Doom look for the case in which it does. A contract says what a function needs
and what it promises. The machine that runs the program checks both for every call. The compiler tells you beforehand which ones cannot fail, and
`doom prove` says why the others could.

```
module bank

fn withdraw(balance: Int, amount: Int) -> Int
    requires amount > 0
    requires amount <= balance
    ensures result == balance - amount && result >= 0
{
    return balance - amount
}

fn main() {
    let balance = 5000
    let amount = int(input("amount"))
    if amount > 0 && amount <= balance { balance = withdraw(balance, amount) }
    print(balance)
}
```

There are six places for a condition:

| Write | Where | Means | If not |
| --- | --- | --- | --- |
| `requires amount > 0` | below `fn` | it holds when the function is called | R042, and the function does not begin |
| `ensures result >= 0` | below `fn` | it holds when the function returns `result` | R043, and nobody gets the result |
| `invariant sum >= 0` | below `while` or `for` | it holds before the first round and after each one | R043 |
| `decreases high - low` | below `while` | this number is never negative and gets smaller, so the loop ends | R043 |
| `check sum >= 0` | a statement | it holds here | R043 |
| `keeps from <= to` | below `struct` | it holds for every value of the struct | R043, or see below for JSON |

A parameter in an `ensures` means the value that the caller gave, also if the function changed the variable since. In an `invariant` of
a `for`, `done` is the number of rounds that are over. `continue` ends a round, so the loop looks at its `invariant`; `break` and
`return` leave without looking. On a web server only the request is stopped, and what it did to the database is
undone. The words mean something only in their places, so a variable can still be called `check` or `done`.

**What a condition can say.** Everything that only looks: comparisons and calculations, `len` and the other functions on values, struct
fields, `match`, your own functions if they do nothing else, and two questions about lists, which work in ordinary code as well:

```
all x in items: x.cents > 0
any u in users: u.name == name && u.admin
```

`all` is true and `any` is false for an empty list. Both end at the first item that decides, and take as much time as a loop. The
condition goes on as far as it can, so write brackets around the whole if something comes after it.

A condition that prints, reads an input or asks the database does not compile (B044), and neither does one about a secret (B036), because
stopping or going on would tell something about it. And a contract makes nothing trusted: text from a visitor that passed a `requires`
is still text from a visitor.

**What `keeps` covers.** The machine checks it wherever a value is made: by a literal, by `with`, by `json.parse`, `json.read` and
`db.query`, and in the JSON that a [route or a tool](api.md) takes. JSON that breaks a promise ends like JSON of the wrong form: `json.read` gives `none`,
`json.parse` stops with R040, and a route answers with 400. A row
of the database that breaks one stops with R043. So whoever has a value of the struct can rely on it. A calculation in the condition that is
too large stops the program with R001, also in `json.read`: limit the numbers first, as in
`a >= 0 && a <= 1000 && b >= 0 && b <= 1000 && a * b <= 5000`, and it never gets that far.

## What `doom prove` answers

It goes through every condition, and also through every calculation, division and index:

| Word | Means |
| --- | --- |
| `proved` | it holds whenever the program gets there |
| `checked` | nobody could show it. The machine will see |
| `fails` | it goes wrong whenever the program gets there. For a contract this is a build error (B043) |

A contract that calls functions of yours is only `proved` if they cannot stop the program either, whatever they are given there.

Below a line that is only `checked` it says more:

```
module menu

fn item(names: List[Str], at: Int) -> Str
    requires at < len(names)
{
    return names[at]
}
```

```
$ doom prove menu.doom
menu.doom:6: checked  index     names[at]
    there is nothing at this position with names = [], at = -1
    write below line 3:
        requires at >= 0
```

- **Values** that it shows were tried: with them the program really is stopped there. They are the simplest that were found. Only functions
  that work with values alone are tried, so none that asks a database, a file or an input.
- **A line to write** is enough: with it, the place is proved, or the call that is named. It is still a suggestion. Here it is what you
  mean. Elsewhere the code has to change, and not the contract.
- **Without values** it names what it knows too little about.

`--json` has the same in `why`, `example` and `suggest`. `--fail-on-checked` ends with exit code 1 if anything is only `checked`, for a
pipeline. `doom check` and `doom build` count the contracts only, and not the calculations and positions. The verdict in
the artifact lists them, so a reviewer sees it without the source.

## Is it worth a contract, or a test?

| Write | When |
| --- | --- |
| a contract | it must hold for **all** values: limits, positions, amounts, what must not get lost, what a caller has to see to |
| a test | it is an **example**: `read("14:30") == 870`, the look of a page, what a route answers |
| neither | the type says it already, or the condition would only repeat the code |

`ensures result == a + b` above `return a + b` can only be wrong together with the code. A good promise is something that you would tell a
colleague without reading the code to them: *nothing gets lost*, *the result is one of the items*, *it never goes below zero*.

## The right one in four steps

1. **Say it in a sentence**, as for a colleague. "After a transfer both accounts together hold what they held before."
2. **Give it to the one who can keep it.** What only the caller can know is `requires`. What the function does is `ensures`. What is true
   of the data wherever it goes is `keeps`. What makes a loop right is `invariant`.
3. **Run `doom prove`.** If it shows values, look at them first: they are a mistake in the code or a gap in the contract. If it shows a line, ask
   whether the line is true, and only then write it.
4. **Break the code on purpose**, once. Take away the minus or change `<` to `<=`. If nothing complains, the contract says too little.

## Ten patterns

Each has a first try, the answer to it, and what is right. `main` and the lines of the answer that are beside the point are left out.

### 1. Money

```
module money

fn tax(net: Int, percent: Int) -> Int
    ensures result >= 0
{
    return (net * percent + 50) / 100
}
```

```
$ doom prove money.doom
money.doom:4: checked  ensures   result >= 0
    this does not hold with net = -1, percent = 68
    write below line 3:
        requires net >= 0 && percent >= 0
money.doom:6: checked  overflow  net * percent
    the result is too large or too small with net = 9223372036854775767, percent = 2
    write below line 3:
        requires net >= 0 && net <= 1000000000 && percent >= 0 && percent <= 1000000000
money.doom:6: checked  overflow  net * percent + 50
    the result is too large or too small with net = 9223372036854775766, percent = 1
    write below line 3:
        requires net <= 1000000000 && percent >= 0 && percent <= 1000000000
```

Nobody said how large an amount can be. Say it with numbers that you mean, and the calculation is safe too:

```
module money

fn tax(net: Int, percent: Int) -> Int
    requires net >= 0 && net <= 1000000000000
    requires percent >= 0 && percent <= 100
    ensures result >= 0 && result <= net
{
    return (net * percent + 50) / 100
}
```

### 2. Limits

```
module pages

fn size(asked: Int) -> Int
    ensures result >= 1 && result <= 100
{
    if asked > 100 { return 100 }
    return asked
}
```

```
$ doom prove pages.doom
pages.doom:4: checked  ensures   result >= 1 && result <= 100
    this does not hold with asked = 0
```

The promise is right and the code is wrong. Someone will ask for page size 0:

```
module pages

fn size(asked: Int) -> Int
    ensures result >= 1 && result <= 100
{
    if asked > 100 { return 100 }
    if asked < 1 { return 1 }
    return asked
}
```

### 3. Positions

This is `names[at]` from above. A position needs both ends, `requires at >= 0 && at < len(names)`. In
`for i in list.range(0, len(names))` you need nothing: the prover knows that each `i` is a position.

### 4. A sorted list

```
module search

fn place(l: List[Int], x: Int) -> Int
    requires all i in list.range(1, len(l)): l[i - 1] <= l[i]
    ensures result >= 0 && result <= len(l)
{
    let low = 0
    let high = len(l)
    while low <= high {
        let mid = (low + high) / 2
        if l[mid] < x { low = mid + 1 } else { high = mid }
    }
    return low
}
```

```
$ doom prove search.doom
search.doom:11: checked  index     l[mid]
    there is nothing at this position with l = [], x = 0
    write around line 11:
        if mid < len(l) { ... }
```

With `<=` the loop looks at one position too many, here in an empty list. The right loop also says why it ends:

```
module search

fn place(l: List[Int], x: Int) -> Int
    requires all i in list.range(1, len(l)): l[i - 1] <= l[i]
    ensures result >= 0 && result <= len(l)
{
    let low = 0
    let high = len(l)
    while low < high
        decreases high - low
    {
        let mid = (low + high) / 2
        if l[mid] < x { low = mid + 1 } else { high = mid }
    }
    return low
}
```

The `requires` puts "sorted" into words that a caller can check. The prover finds simple invariants, such as `high <= len(l)`, by itself.

### 5. A change of state

```
module desk

struct Ticket { title: Str, open: Bool, notes: List[Str] }

fn close(t: Ticket) -> Ticket
    requires t.open
    ensures result == t with { open: false }
{
    return Ticket { title: t.title, open: false, notes: [] }
}
```

```
$ doom prove desk.doom
desk.doom:7: checked  ensures   result == t with { open: false }
    this does not hold with t = { "title": "", "open": true, "notes": [""] }
```

All notes are lost. `result == t with { open: false }` says "and nothing else changes" in one line, and the right body is
`return t with { open: false }`.

### 6. Nothing gets lost in a transfer

```
module bank

struct Both { from: Int, to: Int }

fn move(b: Both, cents: Int) -> Both
    requires cents > 0 && cents <= b.from && b.from <= 1000000000 && b.to <= 1000000000
    ensures result.to == b.to + cents
{
    return b with { to: b.to + cents }
}
```

```
$ doom prove bank.doom
bank.doom:7: proved   ensures   result.to == b.to + cents
bank.doom:9: proved   overflow  b.to + cents
```

Everything is proved, and the bank is broke: the money was never taken from anybody. The contract said too little, which only step 4
shows. Add the sentence from step 1, `ensures result.from + result.to == b.from + b.to`, and this body no longer compiles (B043). The right one:

```
module bank

struct Both { from: Int, to: Int }
    keeps from >= 0 && from <= 2000000000
    keeps to >= 0 && to <= 2000000000

fn move(b: Both, cents: Int) -> Both
    requires cents > 0 && cents <= b.from && b.to + cents <= 2000000000
    ensures result.to == b.to + cents
    ensures result.from + result.to == b.from + b.to
{
    return Both { from: b.from - cents, to: b.to + cents }
}
```

### 7. A parser that never fails

```
module clock

// "14:30" as the minutes since midnight.
fn read(s: Str) -> Option[Int]
    ensures match result { some(n) => n >= 0 && n < 1440, none => true }
{
    let parts = text.split(s, ":")
    let hours = parts[0]
    let minutes = parts[1]
    let hour = match text.decimal(hours, 0) { some(n) => n, none => -1 }
    let minute = match text.decimal(minutes, 0) { some(n) => n, none => -1 }
    return some(hour * 60 + minute)
}
```

```
$ doom prove clock.doom
clock.doom:5: checked  ensures   match result { some(n) => n >= 0 && n < 1440, none => true }
    too little is known about 'hour' and 'minute'
clock.doom:9: checked  index     parts[1]
    there is nothing at this position with s = ""
    write around line 9:
        if len(parts) > 1 { ... }
```

A visitor types anything, also nothing. The answer for that is `none`, and never a stop:

```
module clock

// "14:30" as the minutes since midnight.
fn read(s: Str) -> Option[Int]
    ensures match result { some(n) => n >= 0 && n < 1440, none => true }
{
    let parts = text.split(s, ":")
    if len(parts) != 2 { return none }
    let hours = parts[0]
    let minutes = parts[1]
    let hour = match text.decimal(hours, 0) { some(n) => n, none => -1 }
    let minute = match text.decimal(minutes, 0) { some(n) => n, none => -1 }
    if hour < 0 || hour > 23 || minute < 0 || minute > 59 { return none }
    return some(hour * 60 + minute)
}
```

Now `doom prove` finds nothing left to check. That is worth more than any list of bad inputs in a test.

### 8. An invariant for a sum

```
module sums

fn times(price: Int, n: Int) -> Int
    requires price >= 0 && price <= 1000 && n >= 0 && n <= 1000
    ensures result == n * price
{
    let sum = 0
    let i = 0
    while i < n {
        sum = sum + price
        i = i + 1
    }
    return sum
}
```

```
$ doom prove sums.doom
sums.doom:5: checked  ensures   result == n * price
    too little is known about 'sum' (the loop in line 9 changes it)
    write below line 9:
        invariant sum == i * price
```

A loop forgets what it changes. Tell it what is true *so far*: take the promise, and write `i` for `n`.

```
module sums

fn times(price: Int, n: Int) -> Int
    requires price >= 0 && price <= 1000 && n >= 0 && n <= 1000
    ensures result == n * price
{
    let sum = 0
    let i = 0
    while i < n
        invariant sum == i * price
    {
        sum = sum + price
        i = i + 1
    }
    return sum
}
```

For a `for`, `done` is the `i`: `invariant all y in list.slice(l, 0, done): y <= top` for a largest item, `invariant sum <= done * 100` for a
sum of small numbers.

### 9. A counter that ends

```
module packs

fn boxes(items: Int) -> Int
    requires items >= 0
{
    let left = items
    let n = 0
    while left != 0
        decreases left
    {
        left = left - 6
        n = n + 1
    }
    return n
}
```

```
$ doom prove packs.doom
packs.doom:9: checked  decreases  left
    this does not get smaller with items = 7
```

Seven items need two boxes, and `1 - 6` is not 0. Without `decreases` this loop runs until its fuel is gone. With `left > 0` it is proved to end.

### 10. A struct that keeps its promise

```
module travel

struct Stay { from: Int, to: Int }

fn nights(s: Stay) -> Int
    ensures result >= 0
{
    return s.to - s.from
}
```

```
$ doom prove travel.doom
travel.doom:6: checked  ensures   result >= 0
    this does not hold with s = { "from": 1, "to": 0 }
    write below line 3:
        keeps to - from >= 0
travel.doom:8: checked  overflow  s.to - s.from
    the result is too large or too small with s = { "from": 1, "to": -9223372036854775808 }
    write below line 5:
        requires s.from >= 0 && s.to >= 0
```

Every function that takes a `Stay` would need the same `requires`. Say it once, where the data is described:

```
module travel

struct Stay { from: Int, to: Int }
    keeps from >= 0 && from <= to

fn nights(s: Stay) -> Int
    ensures result >= 0
{
    return s.to - s.from
}
```

Now a `Stay` that ends before it begins cannot be made, and one in the JSON of a visitor is refused before your code sees it.

## What the prover knows

**It follows** sums, comparisons, products of numbers with limits, division, `%`, conditions, `match`, fields, lengths through `push` and
slices, the contracts of functions that are called, and `all` and `any` for lists that are made with `push`, `list.slice`, `list.reverse`,
`list.sort` and `list.range`. In a loop it finds out how far one round moves each number.

**It does not follow** what a text says, apart from comparing it with texts in the source. It knows that sorted neighbours are in order, and
not what follows for the first and the last item. It does not know what stands in a map, or what a function without an `ensures` gives back
unless it is one line. All this stays `checked`. An `ensures` on a small helper often gives the missing step.

**It costs** little. Every condition is checked while the program runs, proved or not, so it takes time and fuel like the same `if`. One
about all items goes through all of them, so an `invariant` with `all` makes the loop take the square of the length of its list.

## For coding agents

1. Write the contract before the body, from the task and not from the code.
2. Run `doom prove --json`. For each entry with `"found": "checked"`, read `why`, then `example`.
3. If the example is a value that can really come, change the code. If it cannot, write down who makes sure of that: a `requires`, or a `keeps`.
4. Use `suggest` if it is true. It is enough for the proof, and says nothing about what the program is for.
5. **Never weaken a contract to get rid of a finding.** Do not delete an `ensures`, do not add a `requires` that the task does not state,
   and do not write one that nobody can meet. A `checked` that is honest is a good answer, because the machine still looks.
6. When it is in doubt what is *promised*, ask a person. Which amounts are allowed is a decision, and not a detail.
7. Finish with `doom test`, which tries every contract with values of its own, and say in the report what is still `checked` and why.

## Contracts are tests too

`doom test` calls every function that has a contract with values that it makes, without a test for it:

```
FAILED  shop.item
shop.doom:3: it was stopped: DOOMED[R002]: index out of bounds
    with names = [], at = -1
    found in run 1; repeat it with --seed 1
```

What counts as a mistake is every stop after the `requires` held: a promise that was not kept (R043), a call inside that breaks another
contract (R042), a sum that is too large, a loop that a large number keeps busy for too long. Values that the `requires` does not allow are no
mistake, and others are tried.

- It happens in every `doom test`, for the modules that your tests import. Functions that kept their contracts share one line, such as
  `ok      contracts of 12 functions  (1200 runs)`.
- Only functions that do nothing but look at values are tried, with parameters of Int, Bool, Str, and lists, options and structs of
  these. Functions that use a database or a file need a test of their own.
- `untried` means that no value was allowed, for instance because only one number in a billion is. Write a test with the right value.
- `--runs 5000` tries harder. The values do not have to prove anything: `doom prove` does that, and this finds what it leaves open.

A test with parameters can have a `requires` as well. It says for which values the test is meant:

```
fn test_half_is_smaller(n: Int) -> Bool
    requires n > 0
{
    return n / 2 < n
}
```

## What this is, and what it is not

Every contract is checked while the program runs, proved or not. A proof takes no check away, so a mistake in the prover could
make you too confident, and could not make the program less safe.

Doom is not a verified compiler. The proofs are about your program, and take the compiler, the machine that runs it and the computer
for granted. They are tested, with millions of random programs that run beside the proofs, and are not themselves proved. A contract is also only
as good as what it says.

The exact rules are in [SPEC.md](../SPEC.md), sections 6.9 and 2.8. [`examples/bank.doom`](../examples/bank.doom) has a transfer between two
accounts that is proved to lose nothing. The idea of invariants and measures beside the code, and of a prover that says what is missing,
is an old one. [Dafny](https://dafny.org) and [Rattle](https://github.com/anthropics/rattle) take it much further, down to a full proof.
