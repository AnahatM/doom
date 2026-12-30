# Questions and answers

Short answers to what people ask first. Each one leads to the page that has the details.

## What is a secure programming language?

One in which the language itself keeps known flaws out of a program, so that its author does not have to remember them. Many
languages do this for memory: Rust, Java and Python do not let a program read past the end of a list. Doom does it for the rest of
the usual list as well: text from outside in a query or a page, keys in the source, records of other people, files outside of a
folder. A program with one of these flaws does not compile, or the machine stops it. The
[security model](security.md) has the guarantees, and also the known limits.

## How does Doom stop SQL injection at compile time?

The text of a statement has to be a literal at the call, with values in braces. The compiler sends each value to the database apart
from the statement:

```
module find
needs db

struct Person { name: Str }

fn main() {
    db.exec("CREATE TABLE people (name TEXT)")
    let name = input("name")
    for person in db.query[Person]("SELECT name FROM people WHERE name = {name}") {
        print(person.name)
    }
}
```

A statement that is joined from pieces with `+` is the build error [B020](errors.md#b020). The runtime checks again: a statement with
text from outside in it stops with [R031](errors.md#r031), also in bytecode that no compiler made.

## Is Doom an information flow control language?

Yes, in a simple form. Every value carries labels, such as *untrusted*, *secret* and *personal*, and what is made from a value has its
labels too. You never write a label: the compiler finds them out, and the runtime follows them. A label decides where a value may go, so a
secret does not reach a page or a log, and text from a stranger does not choose a server. There are only a few fixed labels.
Research languages such as Jif let the author define their own, and can say more. [The paper](paper.md) compares them.

## Is Doom a good language for code that AI agents write?

It was made with that in mind. An agent repeats flaws that it has learned from published code, and it writes faster than anyone can
review. In Doom the build refuses the known flaws, and no comment or option switches a rule off. `doom check --json` gives each error
with its reason, a fix, and a wrong and a right program, so an agent can correct itself. What a module may touch stands in its first lines,
where a person can review it. Agents know less Doom than Python, so give them the
[skill file](../skills/doom/SKILL.md). Doom cannot tell whether a program does what you meant.

## How is Doom different from Rust?

The syntax looks similar, and the purpose is another one. Rust prevents memory errors and data races and leaves you in control of
memory. Doom has no pointers, no lifetimes, no threads and no `unsafe`, and prevents flaws in what a program does with data: queries,
pages, secrets, files, requests. Rust is faster and fits drivers, engines and libraries. Doom is meant for web services and
tools that work with data and people. Doom itself is written in Rust.

## Do I still need a scanner, a review or a penetration test?

Yes. Doom removes the flaws that a compiler can recognise. It does not know your business rules, and it cannot see what is wrong on the server
around the program. A review has less to look for, and can spend its time on what the program is meant to do.

## Is Doom ready for production?

No. It is an early preview, and nobody outside the project has audited it. Use it to learn, to experiment and to try to break it.
[Known limits](security.md#known-limits) says what it does not do yet.

## Can I try it without installing anything?

Yes. The [web site](https://doom.anahatmudgal.com/#try) has the whole compiler in it. It runs in your browser, and what you write is not
sent anywhere. To install Doom, see [Getting started](getting-started.md).
