# Contracts

A contract says what a function needs and what it promises. The machine that runs the program checks both for every call. The
compiler tells you beforehand which ones cannot fail.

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

- `requires` is about the call. If it does not hold, the function does not begin, and the program stops with `DOOMED[R042]`.
- `ensures` is about the return. `result` is what the function gives back. If it does not hold, nobody gets the result, and
  the program stops with `DOOMED[R043]`.
- A parameter means the value that the caller gave, also if the function changed the variable since.

On a web server only the request is stopped, and what it did to the database is undone.

## What a contract can say

Everything that only looks: comparisons and calculations, `len` and the other functions on values, struct fields, `match`, and your
own functions if they do nothing else.

```
struct Order { items: List[Str], cents: Int }

fn valid(o: Order) -> Bool { return len(o.items) > 0 && o.cents >= 0 }

fn first(o: Order) -> Str
    requires valid(o)
    ensures result != ""
{
    return o.items[0]
}
```

A contract that prints, reads an input, asks the database or calls its own function does not compile (B044). One about a secret
does not compile either (B036): stopping or going on would tell something about it. And a contract makes nothing trusted. Text from a
visitor that passed a `requires` is still text from a visitor.

## What is proved

`doom prove` goes through every contract, and also through every calculation, division and index:

```
$ doom prove bank.doom
bank.doom:4: proved   requires  amount > 0
bank.doom:5: proved   requires  amount <= balance
bank.doom:6: proved   ensures   result == balance - amount && result >= 0
bank.doom:8: proved   overflow  balance - amount
4 proved, 0 checked at run time
```

Without the `if` in `main` the first two would be `checked`: the amount is whatever somebody types, so only the machine can know.

| Word | Means |
| --- | --- |
| `proved` | it holds whenever the program gets there |
| `checked` | nobody could show it. The machine will see |
| `fails` | it goes wrong whenever the program gets there |

A call that always breaks a contract is a build error (B043), with the values:

```
bank.doom:14: error[B043]: this call always breaks the contract 'requires amount <= balance' of 'withdraw'; balance is 5, amount is 9
```

`doom build` counts what is proved, and the verdict in the artifact lists it, so a reviewer can see it without the source.

**It can prove** what follows from sums, comparisons, conditions, lengths, division by a fixed number, and from the contracts of the
functions that are called. That covers limits, positions, balances and counts.

**It cannot prove** what needs more: two unknown numbers multiplied, what a text says, what a loop adds up to, or a property of all
items of a list. These stay `checked`. A contract on a helper function often gives the missing step.

## Contracts are tests too

`doom test` calls every function that has a contract with values that it makes, without a test for it. The contract says which values
are allowed and what has to come out, and that is all a test needs:

```
fn item(names: List[Str], at: Int) -> Str
    requires at < len(names)
{
    return names[at]
}
```

```
FAILED  shop.item
shop.doom:3: it was stopped: DOOMED[R002]: index out of bounds
    with names = [], at = -1
    found in run 1; repeat it with --seed 1
```

The `requires` forgot negative numbers. What counts as a mistake is every stop after the `requires` held: a promise that was not kept
(R043), a call inside that breaks another contract (R042), a sum that is too large, a loop that a large number keeps busy for too long.
Values that the `requires` does not allow are no mistake, and others are tried.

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
for granted. They are tested, with random programs that run beside the proofs, and are not themselves proved. A contract is also only as
good as what it says: `ensures result >= 0` does not notice that the wrong amount was taken.

The exact rules are in [SPEC.md](../SPEC.md), sections 6.9 and 2.8. [`examples/bank.doom`](../examples/bank.doom) has a transfer between two
accounts that is proved to lose nothing.
