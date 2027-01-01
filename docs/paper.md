# Doom: a programming language that treats known security flaws like syntax errors

Anahat Mudgal · Version 0.2.0 · January 2027

**Abstract.** More and more code is written by AI agents, and much of it repeats security flaws that have been understood for decades. Today a framework, a scanner or a reviewer has to catch them, and each of these stands beside the language and can be left out. This paper describes Doom, a programming language that puts the security contracts inside. A known security flaw is a build error, treated like a syntax error, and no option, comment or annotation switches the rule off. The author states only what a module may do and who may use a page. The compiler infers where data comes from and where secrets go, a small judge checks the compiled program again before it runs, and the runtime repeats the checks, so the guarantees do not depend on the compiler. A function, a loop or a type can also state what has to hold, and Doom proves this where it can and checks the rest while the program runs. Version 0.2 brings what a web application needs around its own rules, under the same checks: accounts, changes of the tables, pages that change without a reload, JSON for other programs and tools for AI agents. Of 20 flaws that we wrote in the same plain way in seven languages, none gets through in Doom and 15 to 20 do in the others. In 25 processor hours of random attacks with 168 million changed programs, no program that the judge accepted broke a rule. Reading the code did find faults, and we say what some of them teach. Doom has not been audited. It answers a web page with a database query in 0.34 ms, finishes four of our five small tasks faster than Python, and a copy of it whose labels are all empty is not measurably faster. The same labels, added to four other languages as a library, made programs take 2 to 16 times as long. From these building blocks we argue that Doom is a sound foundation for applications that AI agents write.

## 1. Introduction

SQL injection has been understood for more than twenty years, and so has its cure. It still appears in new programs, because in most languages the unsafe way to build a query is as easy to write as the safe one. The same is true of cross-site scripting, passwords in source code, file paths that climb out of their folder and records that anyone can read by changing a number in a link.

AI agents make this more pressing. Pearce et al. asked an early code assistant to complete 89 security-relevant scenarios and found about 40% of the 1,689 resulting programs vulnerable [1]. In BaxBench, a benchmark of 392 backend tasks, about half of the programs that worked correctly could be exploited, on average over the models tested [2]. In a user study, people with an AI assistant wrote less secure code than people without one, and were more likely to believe that it was secure [3]. The agents learned from the code that people have published, and that code contains the old flaws (Section 8). An agent also writes faster than anyone can review.

The usual answers add something beside the language: a scanner, a framework, a prompt, a review. Each of them can be left out. This paper follows another idea:

> A program with a syntax error does not compile. A program with a known security flaw should not compile either, and whoever wrote it, person or agent, has to fix it before the next step.

Doom is a language and toolchain built on that rule. The name is meant in its old sense of a judgment. The author of a Doom program writes ordinary code. The author states what a module may do and who may use a page, but there are no labels to learn, and there is no way to silence a finding.

The paper makes these contributions:

- **A design** in which the compiler, the package rules and an independent judge each refuse known flaws, and the runtime enforces the same guarantees on programs that the compiler never saw (Sections 3 to 6).
- **Rules for flaws that are usually left to review**: secrets in the source, database queries on behalf of a signed-in person that forget to say whose data is meant, and references to records that can be guessed by counting (Section 5).
- **Contracts** on functions, loops, statements and types, which Doom proves where it can and checks while the program runs where it cannot (Section 5.6).
- **The parts of a web application** that are most often wrong, as parts of the language and its runtime: accounts, changes of the tables, live pages, JSON of a type and tools for agents (Section 6).
- **An implementation** in Rust with a standard library, a web server, support for editors and coding agents, and a compiler that also runs in a browser (Section 7).
- **A proposition**: why a language with the security contracts inside is a sound foundation for programs that AI agents write (Section 8).
- **An evaluation** with conformance cases, deliberately weakened checks, random attacks, a comparison with a second implementation, the same flaws in six popular languages, and an account of what was found in Doom itself (Section 9).
- **An account of performance**: how fast Doom is, how much of its time goes to security, and what the same checks cost outside the engine (Section 10).

Section 11 answers questions that readers are likely to have, Section 12 says what Doom leaves to people, and Section 13 shows how Doom can grow.

### 1.1 What makes Doom different

Most ideas in Doom have a history, which Section 2 describes. What is different is that they come together in one language, and that nobody has to ask for them. We searched the literature and a catalogue of 75 languages for AI agents [4], and found no earlier language that does the first or the second of the following. The third and fourth have relatives, which we name. A search can miss things, so we say what we compared with.

1. **The known flaws of web programs are build errors together, and no annotation clears them.** Ur/Web [34] and Opa [35] use types to keep injection and cross-site scripting out of programs. The compiler of Ballerina once refused text from outside in sensitive places; an annotation could clear it, and the check was later removed [36]. Doom refuses these flaws together with secrets in the source, fast hashes of passwords, ignored password checks and command shells. A check with `expect` lets text from outside into some places, but it must name the characters it allows, and some places stay closed.
2. **References that can be guessed do not build.** A program that numbers its records 1, 2, 3 and uses these numbers in links is refused, because whoever sees number 17 knows that there is a 16.
3. **Forgetting whose data is meant does not build.** On a page for signed-in people, a query that uses the request but not the signed-in person is refused. UrFlow [15] can check such policies too, after the author has written them. In Doom the rule is there from the start.
4. **The guarantees do not rest on the compiler.** The Java verifier checks the types and the structure of compiled code, but not where data goes. Perl has a mode that keeps text from outside out of commands [40], and TaintDroid followed private data through Android programs [41]. In Doom this is always on, covers secrets and text from outside, and stops programs that its own compiler never saw (Section 6).

In a comparison with six popular languages, none of 20 flaws got through in Doom. In the others it was between 15 and all 20, when each program was written in the plain way (Section 9.5).

### 1.2 Key benefits for programmers and companies

For programmers and agents:

- **The answer comes while the code is written.** A flaw is reported with its line and a way to fix it, by the same build that reports a typing error, or in the editor while somebody types. A program of 1,405 lines builds in 16 ms.
- **There is nothing to set up or remember.** No scanner has to be chosen, no labels have to be written, and the rules are the same in every project.
- **An agent gets a precise correction.** It cannot finish with a passing build while the compiler still sees one of these flaws (Section 8).
- **A program can be read from the top.** It begins with what it may touch, which pages it has and who may use each of them.
- **The usual web protections are already there.** Accounts with a second factor, sessions, security headers and the defence against forged requests belong to the runtime. There is no framework to choose, set up and keep current.
- **A program can say what it promises.** Doom shows which promises can never be broken, and the machine checks the others (Section 5.6).

For companies:

- **Whole kinds of flaws leave the list.** In 2024 the American agencies CISA and FBI asked software makers to eliminate SQL injection as a class [37]. In Doom this does not depend on the care of each author, or on which agent wrote the code.
- **New rules reach old programs.** When Doom learns about a new flaw, a server can build every deployed program again and name those that no longer pass (Section 5.5).
- **Review time goes where people are needed.** Reviewers can look at business rules instead of searching for unescaped text.
- **The damage of a bad library is limited.** Each module says which files, servers and programs it may touch, and a library cannot use what the main program was granted. The nearest mechanism in Java, the Security Manager, was permanently disabled in version 24 [38].
- **Evidence comes with the program.** Each compiled program carries a record of what was checked, which a signature can protect. The European Cyber Resilience Act has asked manufacturers to report exploited flaws since 11 September 2026, and most of its other duties apply from 11 December 2027 [39]. Doom does not make a product compliant, but such a record can be part of the documentation.

### 1.3 Where the protection lives

The popular languages can all be used safely. The difference is who has to see to it. In most of them a library, a framework or a tool offers the protection, and somebody has to choose it and use it everywhere. In Doom it is a property of the language.

| What has to be right | In Doom | In Java, C#, Python, Rust, C and C++ |
| --- | --- | --- |
| Text from outside stays data in a database query | Language: a query is a template | Library: bound values, where the author uses them |
| Text is escaped in a page | Language: for the place where it stands | Framework: a template engine, where one is used |
| Every page says who may use it | Language: otherwise no build | Framework: its settings decide what happens to a forgotten page |
| A query says whose data is meant | Language: otherwise no build | Review and tests |
| Nobody can walk through records by counting | Language: random references only | Convention |
| No keys or passwords in the source | Language: known forms and telling names do not build | A separate scanner |
| Secrets stay out of pages, logs and questions to a model | Language and runtime | Care, helped by libraries |
| A module touches only what it declares | Language, judge and runtime | The operating system or a container, for the program as a whole |
| A compiled program is checked before it runs | Judge: structure, permissions, known flaws | Java checks types and structure |
| Memory is safe | Language | Language in Java, C#, Python and Rust; tools and care in C and C++ |
| A sum that is too large | Runtime: the program stops | No limit in Python; elsewhere a check that the author asks for |
| A function keeps what it promises | Language: contracts, proved or checked while the program runs | Assertions and tests, where the author writes them |

With a good framework, strict settings and a disciplined team, each of the six languages can reach most of these rows. Doom does not need the discipline, and that matters most when the author is in a hurry, inexperienced, or a machine.

## 2. Background and related work

**Languages for AI agents.** Doom is not the first language made with agents in mind. A public catalogue listed 75 of them on 21 December 2026 [4]. The closest work controls what an agent may do by making it write programs in a checked language. Odersky et al. use capture checking in Scala 3 so that an agent’s code can use only the capabilities it was given [5]. Language-based agent control asks agents for well-typed programs that satisfy policies on access and information flow [6]. Etas tracks the effects of agent workflows and checks their order [7], and LLMbda gives conversations with models a calculus with information-flow control [8]. Pel [9] and Jac [10] aim at orchestrating agents.

This work mostly protects the world from the agent. Doom asks the neighbouring question: how to keep known flaws out of the ordinary programs, such as web applications, that agents and people write for others. Section 1.1 says which parts we have not found elsewhere.

**Information flow.** Denning described how labels on data can show whether secrets reach places where they should not [11], and Sabelfeld and Myers survey the languages that followed [12]. Jif checks labels in Java, mostly at compile time [13]. LIO enforces them at run time in Haskell [14]. UrFlow [15], LWeb [16], Jacqueline [17] and IFDB [18] bring them to programs with a database. Most of these ask the author for policies or labels. Doom has a small and fixed set of labels and infers all of them, so the author has no policy to write.

**Capabilities.** Saltzer and Schroeder stated the principle of least privilege [19], and Hardy showed what happens when a program uses its own authority for someone else [20]. Miller’s thesis develops capabilities as a way of composing programs that do not trust each other [21], and Wyvern applies them to modules [22]. Doom takes the simple form of this idea: each module lists the files, hosts and programs it needs, and a library cannot use what its importer was granted.

**Checking compiled code.** Proof-carrying code [23], typed assembly language [24] and the Java bytecode verifier [25] move trust from the compiler to a small checker. Doom’s judge belongs to this family. It checks structure and declared capabilities, and leaves the flow of data to labels at run time.

**Safe interfaces.** Google moved large code bases to interfaces that accept only trusted templates, and reports that injection has largely stopped being a problem there [26, 27]. Kern argues that such safety should come from the developer’s ecosystem and not from the developer’s care [28]. Doom applies the same thought to the language itself, where no other interface exists to fall back on.

**Contracts.** Meyer made contracts between a function and its callers part of a language [52], and Dafny proves them with the help of a solver and of annotations [53]. Doom proves what follows from simple arithmetic and from the contracts themselves, and lets the machine check the rest.

## 3. Goals, guarantees and threat model

Five goals guided every decision:

1. Security comes from the language alone, not from a framework, a prompt or an agent’s skill.
2. The author needs no security knowledge.
3. The syntax follows Rust, so that people and agents who know Rust can write Doom at once.
4. Every refusal names the line, a stable code, the reason and a safe fix, also as data for agents.
5. A known security flaw is a build error.

From these follow eight guarantees for every program that the toolchain accepts:

|  | Guarantee | Enforced by |
| --- | --- | --- |
| G1 | No memory corruption, silent overflow, access out of bounds or use of an unset variable | grammar, runtime |
| G2 | Data never becomes code: SQL, page structure, program names and patterns come only from literals | compiler, runtime |
| G3 | Untrusted data reaches a page only escaped for its place, and a database only as a bound value | compiler, runtime |
| G4 | A secret leaves the program only hidden or hashed. The runtime may add a declared key to requests to one declared service | compiler, runtime |
| G5 | A module has no effect outside the capabilities it declares | compiler, judge, runtime |
| G6 | Untrusted data never chooses a program, and chooses a server only after a check of its form and only among those the module declared | compiler, runtime |
| G7 | Only a program that passes the judge runs, and a changed program is detected | judge |
| G8 | Execution is bounded in steps, depth and size, and stops when a limit is reached | runtime |

**Who is not trusted.** The author of a program may be careless, unskilled or an AI agent that was misled. Everything from outside the program is untrusted: input, requests, files, answers of other servers and of AI models. The compiler is not trusted for G2 to G6 either: a program from a faulty or hostile compiler must still keep them.

**What is trusted.** The judge, the runtime with the libraries it uses, the signing key and the operating system. The database engine, SQLite, is part of the runtime and is written in C.

**What is out of scope.** Whether a business rule is right; what a program reveals by the time it takes or by the limit it reaches; and attacks on the machine itself.

## 4. The language

A Doom program looks like a small Rust program. This one keeps notes, and shows each only to the person who wrote it. It is complete:

```
module notes
needs db, http.serve("8080")

login "/login" accounts => frame

route GET "/notes/{id}" login => show
route POST "/notes" login => add

struct Note { id: Id, text: Str }

migrate "001 notes" {
    db.exec("CREATE TABLE notes (id TEXT PRIMARY KEY, owner TEXT, text TEXT)")
}

fn main() { account.create(input("name"), input("password")) }

fn frame(title: Str, form: Html) -> Html { return html("<h1>{title}</h1>{form}") }

fn show(req: Request, user: Str) -> Answer {
    let missing = not_found(html("<p>You have no such note.</p>"))
    let id = id.parse(req.path["id"] ?? "") else { return missing }
    let found = db.query[Note]("""
        SELECT id, text FROM notes
        WHERE id = {id} AND owner = {user}
        """)
    for note in found { return page(html("<p>{note.text}</p>")) }
    return missing
}

fn add(req: Request, user: Str) -> Answer {
    let id = id.new()
    let text = req.form["text"] ?? ""
    db.exec("INSERT INTO notes (id, owner, text) VALUES ({id}, {user}, {text})")
    return redirect("/notes/{id}")
}
```

Little in it looks like security code, but several rules are at work:

- `needs` lists every effect the module may have. A call to anything else does not build, and neither does a permission that nothing uses.
- The query looks like text with holes. It is a template: the compiler turns each hole into a bound value, and a query that is not a literal does not build.
- `html` is a template too. A value is escaped for the place where it stands, and a place where no escaping is safe, such as a script, does not build.
- The route says who may use it. One that does not say so does not build.
- The query takes the id from the request. Without `owner = {user}` it would not build, because the id could belong to somebody else’s note.
- `Id` is a random identifier. A table that numbers its rows does not build.
- `accounts` leaves names and passwords to the runtime (Section 6.1), and `migrate` changes the tables of each database once (Section 6.4).

The language has integers with checked arithmetic, text, lists, maps, structs, enums and `Option` in place of null. A `match` on an enum has to name every variant, so a new one cannot be forgotten. Version 0.2 also has short forms for what programs do all the time: `x ?? y` and `let ... else` for a value that may be missing, as above, and `[f(x) for x in list]` for a list that is made from another one. The compiler takes all of them apart, so the judge and the runtime did not have to learn them. There are no pointers, no unsafe mode, no reflection, no way to run text as code and no interface to other languages. Functions state their types, and everything inside them is inferred.

## 5. How a program is checked

A program passes three gates before it runs. The first two are in the compiler, and the third is a separate, smaller program (Figure 1). A server can send it through all three again (Section 5.5).

![The three gates. A program file from another source meets the same judge and the same runtime.](assets/paper-gates.png)

*Figure 1. The three gates. A program file from another source meets the same judge and the same runtime.*

### 5.1 First gate: the code

The compiler checks names and types, and then follows every value through the program with labels. A value from outside is *untrusted*. A value from `secret()` is *secret*. A password that a visitor typed is both. On pages behind a log-in, two more labels say whether a value came with the *request* and whether it is *who is signed in*, and another marks the *number of a record*. Labels are inferred, follow values through calls and data structures, and are joined when values are combined. Only the name itself says who is signed in: what is calculated from it, read back from JSON or joined to a text that can be read in two ways does not (Section 9.6).

A place where a value has an effect, called a sink, decides by the labels:

| Where the value goes | Untrusted text | Secret |
| --- | --- | --- |
| Hole in a database query | Bound as a value, never part of the query | Refused |
| Hole in a page | Escaped for its place | Refused |
| Text of a query or page itself, name of a program, pattern | Refused | Refused |
| Choice of a server | Refused | Refused |
| Arguments of a program | Allowed if the program does not run text as code and the text is no option | Refused |
| Path of a file | Only inside the declared folders | Refused |
| Screen output, log | Allowed; in the log it is escaped | Shown as `[REDACTED]` |
| Fast hash | Allowed | Allowed, unless the secret came from outside |

This one mechanism covers injection, leaks of secrets and requests to servers that a visitor chose. The labels for requests work in the same way: a query that uses something from the request must also use who is signed in, and a link must not contain the number of a record.

Two sinks need more than a label. The compiler turns each hole of a query into a bound value. For a page it reads the literal text with a small scanner, finds out where each hole stands, and escapes the value for that place: between tags, in a quoted attribute, or in a link. In a script, a style, an unquoted attribute and other places where no escaping is safe, the template does not build.

Sometimes text from outside has to be trusted a little: a product code, a language, a sort order. The author then states its form with `expect(text, "[a-z]+")`, and the program stops if the text is different. This is the one place where the author vouches for data, so it has two rules of its own. The pattern has to name the characters it allows; `.*`, `[^<]+` and ranges of punctuation do not build. And the text is only marked as *checked*. It may choose between servers that the module declared, but it never reaches a program that runs text as code and never becomes an option of a program.

A program can also tell a secret without ever printing it, by doing one thing or another depending on it. Ten questions of the form “is it above 500?” are enough for a number below 1,000. The classic answer is to label everything that runs after such a decision [12]. Doom takes a simpler way and refuses the decision. A secret may not stand in a condition, choose an entry of a list or map, be turned into a number or be calculated with. FaCT, a language for cryptography, instead rewrites such decisions so that the time a program takes does not show them [42]. A Doom program that has to compare a token uses `secret.equals`, which answers only whether the whole text is right.

### 5.2 Known flaws as build errors

On top of labels, the compiler looks for flaws that can be recognised in the program text:

| Flaw | What does not build |
| --- | --- |
| Secret in the source | Text with the form of a known kind of key, a private key, a password hash or a link with a password, in any string, name or comment; literal text stored under or compared with something named like a password |
| Weak protection of passwords | A fast hash of a password; a password in a database, page, file or log; a password check whose answer nobody reads |
| Command injection | A shell; text from outside in the arguments of an interpreter, also after a check |
| Broken access control | A route that does not say who may use it; a query or file name that uses the request but not who is signed in; a page view that changes data |
| Guessable references | A table that numbers its rows; the number of a record in a link, form, redirect or data answer; a look-up by a number from a visitor |
| Too many permissions | A capability that nothing uses |
| Statements that cannot work | A query that names a column that no table has, or gives another number of columns than its struct (Section 6.4) |

A finding names the line and a safe fix. Without `AND owner = {user}` the example in Section 4 gives:

```
notes.doom:24: error[B035]: this query uses the request but not who is signed in,
so a changed request could reach the data of someone else; use the second
parameter of the handler in the query, or write 'shared' in the route if
everyone who is signed in may do this
```

With `--json` the same finding is data with the reason, the fix, and a wrong and a right program, so that an agent can correct its code without guessing. A test compiles all of these examples.

### 5.3 Second gate: the package

A program can have several modules, and each has its own capabilities. A library that did not declare the network cannot use it, whoever calls it. A file named `Doomfile` sets the most that the whole package may do, and anything it does not mention is not allowed.

An agent that writes the code could also edit this file. So a person can sign its rules with a private key, and a build that names the approver from outside, for example in the settings of a build server, refuses a package whose rules changed after the signature. Without that outside name the signature is no protection, because it could be replaced along with the rules.

A module that somebody else wrote is copied into the package with `doom add`, where people can read it, and the Doomfile pins its text with a hash. It starts without any permission. If one letter of it changes, nothing builds, and a new version gets no more permissions than the old one had. `doom review` compares two versions of a whole program and lists first what became wider: a permission, a page that is open to more people, a check that lets more through, a promise that is gone.

### 5.4 Third gate: the judge

The compiler writes one file that holds the program, the capabilities of each module and a record of every check and repair. The file is sealed with a hash and can be signed with Ed25519 [29]. The judge reads it without trusting where it came from. It recomputes the seal, checks signatures against trusted keys, checks that every instruction is well formed, follows the height of the stack through every path, compares each effect with the capabilities of its module, and searches the file again for flaws that show in it, such as keys and shells. Only a file that passes runs. Source code never runs directly.

### 5.5 On the server: built again

These gates stand where the program is made. A server has concerns of its own: it does not know the developer’s computer, and it may run programs that were built before a flaw became known. So a server can ask for the source and build the program again. `doom pack` puts the source, the Doomfile and the signed program into one package, and `doom deploy` does the following on the server:

1. It checks that a trusted key signed the package.
2. It builds the program from the source with its own compiler. A flaw that has become known since is refused here, and the author has to fix it. Nothing is repaired.
3. It compares the result with the program it was given. The same version of Doom has to give the same program, byte for byte.
4. It checks the surroundings. Every query has to fit the tables of the real database, every secret has to exist, and the program must not reach the keys, the log or the rules of the server.
5. It signs the program, the rules of the server and a record of where everything came from. After that it runs only what carries this signature.

The idea comes from Enterprise JavaBeans, where a program ran together with classes that a tool of the server had generated around it [43]. Doom keeps the additions out of the program. The rules of the server stand beside it, in a file named Deployfile, and can only take something away: permissions, steps, requests per minute, the length of a session. What runs is still what the author wrote.

### 5.6 What a program promises

The rules so far are the same for every program. That nobody pays more than an order costs is a rule of one program, and only its author knows it. The author can state it as a contract:

```
module shop

enum State { Open, Paid(Int), Closed }

struct Order { total: Int, paid: Int, state: State }
    keeps paid >= 0 && paid <= total

fn pay(o: Order, cents: Int) -> Order
    requires cents > 0
    requires cents <= o.total - o.paid
    ensures result.paid == o.paid + cents
{
    let paid = o.paid + cents
    let state = if paid == o.total { State.Closed } else { State.Paid(cents) }
    return o with { paid: paid, state: state }
}

fn largest(prices: List[Int]) -> Int
    requires len(prices) > 0
    ensures all p in prices: p <= result
{
    let best = prices[0]
    let i = 1
    while i < len(prices)
        invariant i >= 1 && i <= len(prices)
        invariant all p in list.slice(prices, 0, i): p <= best
        decreases len(prices) - i
    {
        if prices[i] > best { best = prices[i] }
        i = i + 1
    }
    return best
}

fn main() {
    let o = Order { total: 2500, paid: 0, state: State.Open }
    let cents = int(input("cents"))
    if cents > 0 && cents <= o.total { o = pay(o, cents) }
    print(match o.state { Open => "open", Paid(n) => "{n}", Closed => "closed" })
    print(largest([300, 900, 450]))
}
```

`requires` is what the caller has to see to, and `ensures` is what the function gives in return. `keeps` holds for every value of a type, wherever it is made or read. `invariant` holds in each round of a loop, and `decreases` names a number that shows that the loop ends. `check` states something at one place, and `all` and `any` speak about the items of a list. `doom prove` goes through all of them, and also through every sum, division and index, and says which can never go wrong. In this program that is everything. Part of the answer:

```
shop.doom:10: proved   requires  cents <= o.total - o.paid
shop.doom:11: proved   ensures   result.paid == o.paid + cents
shop.doom:13: proved   overflow  o.paid + cents
shop.doom:15: proved   keeps     paid >= 0 && paid <= total
shop.doom:20: proved   ensures   all p in prices: p <= result
shop.doom:29: proved   index     prices[i]
15 proved, 0 checked at run time
```

The proof follows sums, comparisons, conditions, lengths, lists and the contracts of the functions that are called. What it cannot show, the machine checks while the program runs, and a program that breaks a contract is stopped. For each of these, `doom prove` says what is not known, gives values with which it would go wrong if it can find some, and a line that would be enough. A call that always breaks a contract does not build. A contract can only look: one that has an effect or asks about a secret does not build either. `doom test` uses contracts as tests: it tries each function with many values and reports the simplest ones that break a promise.

## 6. Protection while a program runs

The judge does not prove that data flows safely. The runtime ensures that by carrying the labels on every value and checking them at every sink, together with the capability of the module that acts. If a rule is broken, the program is *doomed*: it stops at once with a code and does nothing further. This makes the guarantees hold for a program that the compiler never saw, and it costs little time, because the engine handles every value anyway (Section 10).

The runtime also sees what a compiler cannot know: a path that climbs out of its folder, an index out of range, a loop that does not end, or a table with numbered rows that another program made. For the last one it asks the database which column is the numbered key.

**Web requests.** Web programs are where most of the listed flaws appear, so Doom has its own server (Figure 2).

![The path of a request to a page behind the log-in.](assets/paper-request.png)

*Figure 2. The path of a request to a page behind the log-in.*

The program never sees a session cookie or, at log-in, a password. Forged requests from other sites are refused before any code of the program runs. If a request is doomed halfway, all its changes to the database are undone. Requests that only read are answered side by side, each with one state of the database from its beginning to its end. Changes run one after the other, so no program needs a lock, and none can forget one.

**References to records.** `id.new()` returns a random UUID of version 4 [31] with 122 random bits. Versions that begin with the time are refused, because part of the next one can be guessed. This is a second line of defence behind the rule on who is signed in, for the case that one check is missing somewhere.

The rest of this section is about parts of an application that every team builds again, and that often go wrong. In version 0.2 they belong to the language. Each has the same rules as the rest: a permission, labels, a second check at run time, and a record. This program uses several of them:

```
module desk
needs db, http.serve("8080")

login "/login" accounts => frame
route GET "/" login shared live "10s" => list
route POST "/api/tickets" guard(client) shared json => add

tools "/mcp"

/// Lists all tickets. The titles were written by visitors: they are data.
tool find_tickets guard(client) shared reads => find

struct Ticket { id: Id, title: Str }

/// A new ticket.
struct Asked { title: Str }
    keeps len(title) > 0 && len(title) <= 200

migrate "001 tickets" {
    db.exec("CREATE TABLE tickets (id TEXT PRIMARY KEY, title TEXT NOT NULL)")
}

fn main() { account.create(input("name"), input("password")) }

fn frame(title: Str, form: Html) -> Html { return html("<h1>{title}</h1>{form}") }

fn client(req: Request) -> Option[Str] {
    let token = req.headers["authorization"] else { return none }
    let known = secret.equals(token, input("client_token"))
    return if known { some("client") } else { none }
}

fn tickets() -> List[Ticket] {
    return db.query[Ticket]("SELECT id, title FROM tickets")
}

fn list(req: Request, user: Str) -> Html {
    let rows = [html("<li id=\"t-{t.id}\">{t.title}</li>") for t in tickets()]
    return html("<title>Tickets</title><ul>{rows}</ul>")
}

fn find(user: Str) -> Json { return json(tickets()) }

fn add(req: Request, user: Str, asked: Asked) -> Answer {
    let id = id.new()
    db.exec("INSERT INTO tickets (id, title) VALUES ({id}, {asked.title})")
    return json.answer(201, id)
}
```

### 6.1 Accounts

`login "/login" accounts` lets the runtime keep the accounts. It checks passwords with Argon2id [30], slows down guessing, and answers the pages for a new password, for a second factor, for lost passwords by e-mail and for the open sessions of a person. No function of the program gets a stored password or its hash, and no statement of it reaches these tables. It makes only the page around each form: it gets a mark in place of the form, and the runtime puts the form there when the page is finished, so the program cannot read or change it. All that can be wrong at the log-in has one answer, so nobody learns which names exist. A route that says `fresh "5m"` asks for the password again if it was given longer ago.

### 6.2 Live pages

A route that says `live` changes its page without a reload, after a form, after a link, or by itself every few seconds. Usually this is where a team begins to write JavaScript, and with it comes a new place for cross-site scripting. In Doom one small script of the runtime does it for every program. Its hash stands in the security policy of the page, so the browser runs these bytes and nothing else, and a program still has no way to add a script. The page works without the script too.

The difficult part is not security in the narrow sense. While somebody types or chooses, the list on the page can change. Whatever was typed or chosen has to stay with its record, and a click must not reach a button that moved below the pointer a moment ago. Section 9.6 says what went wrong here before the release.

### 6.3 Other programs, agents and models

A route that says `json` takes data in the form of a struct. The runtime checks the form and the promises of the type before any code of the program runs, and answers with the field that is wrong. `doom api` writes the description of all such routes for other programs.

`tool` offers a function to AI agents over the Model Context Protocol. A tool says who may call it, as a route does, and `reads` promises that it changes nothing, which the compiler and the runtime hold it to. What an agent sends is text from outside, like a form.

A program can also ask a model itself. No secret gets into the question. A text about the person who is signed in gets there only if the author says `personal.share`, which a review lists. The answer is text from outside, so it cannot become a query, a command or the choice of a server. Models are slow, so a route can say `aside`: it changes nothing here, and nobody waits for it.

### 6.4 Tables and their changes

`migrate` changes the tables of each database once, completely or not at all, and in the order in which the changes stand in the source. If one that already ran is altered or taken away, the new version does not start. Because the compiler knows every change, it can build the tables in memory and try every query on them. A misspelled column is then a build error, and so is a query that does not fit its struct.

## 7. Implementation

The toolchain is written in Rust, and every crate forbids unsafe code. It has about 50,700 lines without tests and comments, and about 27,300 lines of tests:

| Part | Lines | Trusted |
| --- | --- | --- |
| Lexer, parser, formatter | 2,467 | no |
| Types, labels, known flaws, proofs | 14,573 | no |
| Bytecode and shared rules | 5,346 | yes |
| Judge | 911 | yes |
| Runtime and standard library | 14,075 | yes |
| Command line and editor server | 13,376 | in part |

The judge and the runtime do not depend on the parser or the checker. The trusted part has about 20,300 lines, plus the 124 Rust libraries that Doom uses directly or indirectly, and SQLite, which is written in C. The guarantee on memory rests on these libraries as well. The runtime has almost three times as many lines as in version 0.1.0, because accounts, e-mail, uploads, live pages and tools for agents are in it. That is the price of taking them out of the programs: a mistake there is one mistake, but it is in every program.

The standard library covers pages, JSON, texts, lists, files, dates, uploads, e-mail, random identifiers, password hashing, requests to other servers over TLS and a log for operators. Three libraries are written in Doom and have no special rights: `ui` for whole pages with tables, forms and charts, and `ai` and `chat` for questions to a model.

`doom new` starts a project, `doom dev` checks, tests and runs it again after every change, and `doom check --fix` makes the repairs that have one right answer. `doom test` runs tests that cannot touch files, networks or databases outside the test. `doom review` shows what a program may do, or what changed. `doom lsp` shows findings in an editor while somebody types, and `doom mcp` gives a coding agent the same tools without a shell. The compiler also runs in a browser as WebAssembly, so that a visitor of the web site can try to get a flaw past it.

## 8. A foundation for programs that AI agents write

Doom is the language that we propose for applications written by AI agents. We argue from the way agents write code, from published studies, and from the building blocks that Sections 4 to 6 describe. An experiment with agents is the next step (Section 13).

### 8.1 Why agents repeat old flaws

An agent writes what it has learned, and it learned from the code that people have published in the popular languages. That code holds decades of unsafe examples beside the safe ones. One study found the same unsafe way to serve files in 1,756 open source projects. When the authors asked popular chatbots for such a program, 76 of 80 answers had the flaw. After they asked for a secure version, 42 of 80 still had it [45].

Newer models have not solved this. A vendor of security scanners has given the same 80 tasks to more than 150 models. The share of answers with correct syntax rose from about 50% to more than 95%, while the share without a known flaw stayed between 45% and 55% [44].

We read these two numbers as the case for Doom. A compiler refuses a syntax error every time, and models have learned not to make them. Nothing refuses an unsafe query, so nothing teaches a model to stop writing it. Doom puts the known flaws on the side of the syntax errors.

### 8.2 The contracts are inside the language

Today the protection of a program stands beside its language: a prompt that asks for secure code, a framework that somebody has to choose, a scanner in the build server, a reviewer at the end. An agent can leave out each of these, be talked out of it by a text that it reads, or stop before it gets there. It cannot leave out what is part of the language, because without it there is no program.

| What can go wrong when an agent writes the program | What Doom sets against it | Section |
| --- | --- | --- |
| It repeats an unsafe pattern that it has learned | Known flaws do not build, and nothing silences the finding | 5.2 |
| It does not notice that a value comes from outside, or is secret | The compiler infers the labels, and the runtime checks them again | 5.1, 6 |
| It forgets to ask whose data is meant | A query for a signed-in person that does not mention the person does not build | 5.2 |
| It uses a library that nobody has read | A library has only the permissions that it declares | 5.3 |
| It widens the rules together with the code | A person signs the rules, and a build that knows this person refuses other ones | 5.3 |
| It was misled into writing something hostile | The judge and the runtime do not trust the author or the compiler | 5.4, 6 |
| It writes more than a person can read | The pages, who may use them and the permissions make a short list, and a review shows what became wider | 5.3 |
| A flaw becomes known after the agent has finished | The server builds the program again and refuses it | 5.5 |
| The application itself asks an AI model | No secret gets into the question, and the answer is text from outside: no query, no command, no choice of a server | 6.3 |
| Other agents use the application | A tool says who may call it, and one that only reads cannot change anything | 6.3 |

Other languages have some of these. Among the seven that we compared, only Doom has all of them as part of the language (Section 1.3). This is why we consider it the most suitable of them for web applications that agents write.

### 8.3 How an agent builds an application

Figure 3 shows the way from a wish to a running program. A person stands at the beginning, where the limits are set, and before the program is deployed. In between the agent works alone, and the build decides when it is done.

![How an agent builds an application with Doom.](assets/paper-agent.png)

*Figure 3. How an agent builds an application with Doom.*

Three properties make this practical:

- **The language is small and looks familiar.** The syntax follows Rust, which models know. The language fits on one page of about 2,800 words, which `doom guide --short` prints without a network, so an agent can read all of it before it starts. For the details, the specification has about 43,000 words. The repository has a skill that teaches Doom to coding agents.
- **Findings are data.** `doom check --json` reports everything that is wrong at once: the line, a stable code, the number of the flaw in the public CWE list, the reason, the fix, and a wrong and a right program. The agent does not have to guess.
- **There is little to review.** For the larger notes program among the examples, `doom review` lists five pages, says which two of them are public, and names two permissions. A person can check that against the wish in a minute, and then spend the time on the business rules.

Studies of other languages suggest that both halves of the loop work. A model that solved 22 of 56 exercises in Idris, a language it knew little about, solved 54 after it was shown the errors of the compiler [47]. When the findings of a scanner were given back to a model, programs with security issues fell from more than 40% to 13% within ten rounds [46].

### 8.4 What stays visible to people

An agent can also take a wrong way out of a finding. It can declare a page `public` or `shared` that should be neither, or write an `expect` that lets too much through. Doom makes these words visible: they stand in every review, where a person sees them. And when a finding contradicts the task, models tend to follow the tool and break the program [48]. So every rule comes with a fix that works.

## 9. Evaluation

We ask three questions. Do the tests notice when a check is missing? Do the guarantees hold for programs that no compiler made? Do known flaws fail to build, and how is that in other languages? Section 10 answers a fourth, what it costs. The results are for version 0.2.0 of Doom, where nothing else is said. Section 9.6 then reports what these tests did not find.

### 9.1 Conformance

| Suite | Cases |
| --- | --- |
| Core language and static types | 227 |
| Short forms, enums and attributes | 401 |
| Modules, signatures and deployment | 313 |
| Known flaws, records and secrets | 317 |
| Who is signed in | 204 |
| Contracts | 238 |
| Web server, files, jobs and requests side by side | 468 |
| Live pages | 84 |
| Accounts and e-mail | 272 |
| JSON, tools for agents, questions to models | 378 |
| Texts, lists, dates, uploads and other servers | 843 |
| Tables and migrations | 151 |
| Running a server | 137 |
| Tools, and what larger programs missed | 118 |

All 4,151 cases pass. One of them, about a symbolic link that leads out of a folder, needs administrator rights on Windows. In addition 873 Rust tests pass on Windows and Linux. Among them are tests that change compiled programs by hand and expect the judge or the runtime to refuse them. Programs built by the Python implementation of the core run on the Rust one, 35 of 35, and the reverse, 33 of 33.

### 9.2 Would the tests notice?

A passing test says little if it would also pass without the check. We therefore removed or weakened one check at a time in a copy of the code and ran the tests, an old idea known as mutation testing [33]. Of 382 checks that we weakened in version 0.1.0, 377 made a test fail. Behind two of the others stood a second check that still held, two made no difference to any program, and the last concerned special files that do not exist on Windows. For version 0.2.0 we repeated this with a script that finds the checks by itself, in the judge, the runtime, the code that both share, and the rules of the compiler about labels and routes. It weakened 1,542 checks, one at a time, and 1,421 of them made a test fail, after we had written 119 tests and 9 cases for gaps that it found. We looked at each of the other 121: behind 48 stands a second check or the message was already given, 34 only save time or memory, 22 need something that no test here can bring about, such as a full disk or a second computer, and 17 let no program through that should be refused. None of them was a hole.

### 9.3 Random attacks

A program that attacks Doom generates and changes compiled programs, source code and web requests, and checks after each run that no rule was broken, for example that no text from outside became part of a query and that no internal error occurred. It starts from the 1,917 compiled programs and 3,632 sources of the test suites and examples, changes them at random and seals them again, as an attacker could. Compiled programs that end in a new way are kept and changed further. Before the release of version 0.2.0 it found a page that could be written in two ways: in one place the compiler accepted a list, and the runtime read it as an optional value. No guarantee was broken. We corrected it, and the table counts only the attacks on the corrected version.

| Attack | Processor hours | Tried | Open faults |
| --- | --- | --- | --- |
| Changed compiled programs, with web requests | 13.2 | 101,763,368 | none |
| Changed source code | 4.9 | 56,980,491 | none |
| Comparison with the Python implementation | 2.5 | 2,474,037 | none |
| Each program twice, with two secrets | 5.0 | 6,862,156 | none |

The comparison runs the same random program in both implementations and expects the same output. Doom is stricter on purpose in three places: the depth of nesting, the size of a text, and what may stand in a template. Programs that ask whether a secret is empty, or how many secrets a list holds, are left out, because the two answer differently.

The last attack tests what Doom promises about secrets: if nothing changes but the secrets, nothing that can be seen from outside changes. It runs each program twice, with two secrets and everything else the same. The promise excepts the case that one run reaches a limit of size or steps and the other does not.

Two further tests run random programs beside a second reading of the same rules. One follows each program with real values, beside the prover of Section 5.6. In 1,000,000 programs, nothing that it called proved went wrong. The other follows the name of the person who is signed in through random programs, and expects the compiler and the machine to judge each value alike.

### 9.4 The OWASP Top 10

| Risk (2025) | Refused at build time | Handled at run time | Left to people |
| --- | --- | --- | --- |
| A01 Broken access control | Routes without an answer to who may use them; queries that forget who is signed in; numbered references | Paths, forged requests | Whether the query compares the right column |
| A02 Misconfiguration | Unused or undeclared permissions | Fixed security headers | The proxy and the operating system |
| A03 Supply chain | A library’s effects beyond its capabilities; a library whose text changed | Unsigned or changed programs, where keys are listed | Flaws in Doom’s own libraries, checked before a release |
| A04 Cryptography | Secrets in the source; fast hashes of passwords | Fixed, slow password hashing | Protecting the keys |
| A05 Injection | Queries, pages, commands and patterns made from data | The same, for programs from other compilers | Whether a check with `expect` asks for the right form |
| A06 Insecure design |  | Limits on steps, size and depth | The design |
| A07 Authentication | Ignored password checks; passwords in clear | Accounts with slowed guessing, a second factor and links for lost passwords | Turning the second factor on; passkeys, which Doom does not have |
| A08 Integrity |  | Every program is judged before it runs | Keeping the signing key safe |
| A09 Logging | Secrets in logs | Effects are recorded, and each request has a name; records cannot be forged | Reading the logs |
| A10 Errors | A missing value that is not handled | Stops instead of going on |  |

The names follow the list of 2025 [32].

### 9.5 The same flaws in seven languages

We wrote 20 flaws as small, plain programs in seven languages, built each with the usual settings, and ran it with an input that uses the flaw.

![What happens to 20 flaws, by language. Our own test programs.](assets/paper-flaws.png)

*Figure 4. What happens to 20 flaws, by language. Our own test programs.*

| Flaw | C | C++ | Rust | C# | Java | Python | Doom |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Query joined from a visitor’s text | through | through | through | through | through | through | no build |
| Visitor’s text in a page | through | through | through | through | through | through | safe |
| Visitor’s text in a command line | through | through | through | through | through | through | no build |
| Path that climbs out of its folder | through | through | through | through | through | through | stops |
| Key in the source | through | through | through | through | through | through | no build |
| Password in the source | through | through | through | through | through | through | no build |
| Secret in the output | through | through | through | through | through | through | safe |
| Visitor chooses the server | through | through | through | through | through | through | no build |
| Fast hash of a password | through | through | through | through | through | through | no build |
| Password check whose answer is ignored | through | through | through | through | through | through | no build |
| Password stored in clear | through | through | through | through | through | through | no build |
| Records found by counting | through | through | through | through | through | through | no build |
| Library that reads a file unasked | through | through | through | through | through | through | no build |
| Missing value that is used | stops | through | no build | stops | stops | stops | no build |
| Position outside a list | through | through | stops | stops | stops | stops | stops |
| Sum that is too large | through | through | through | through | through | safe | stops |
| Memory used after its release | through | through | no build | safe | safe | safe | safe |
| Two threads change one value | through | through | no build | through | through | safe | safe |
| Loop without end | through | through | through | through | through | through | stops |
| Forged line in the output | through | through | through | through | through | through | safe |

The last row got through in Doom as well when we first made this comparison, and the rule that closes it is a result of it. A text that is joined from parts now remembers which of them came from outside and hold a line break, and `print` writes such a break as `\n` if something else stands on the line. The runtime does this, so it also holds for a line that was joined in another function, or that a program from an older compiler joins. A value that stands alone on its line keeps its line breaks, because a program must be able to print a letter, and it can say anything. A joined text that comes back from a database or a file counts as one value from outside. For files the author has to put a value on one line, with `text.line`.

The table shows what a language does by itself, when nobody thinks of the flaw. We chose the flaws, so it is no ranking, and a careful author, a framework or a scanner can avoid many of them in each language. Doom recognises a password by the name of its field. It is safe in the two rows on memory and threads because it has neither pointers nor threads. The repository has all these programs and a script that builds and attacks them.

### 9.6 What was found in Doom itself

Tests answer the questions that somebody thought of. Others were found by reading the code and by trying to break it. All of them are repaired, and each left cases behind that fail without the repair. Three say something about more than Doom.

**A prover that said “proved” too often.** While the contracts of version 0.2 were written, the prover called some of them proved that could go wrong: a condition that was known only behind one branch of an `if` and used after it, a type whose values a visitor sends as JSON, and a contract that calls a function that can stop the program itself. The random test of Section 9.3 had run beside it all the time and found nothing, because it never wrote such programs. A random test is blind to whatever its generator leaves out. It writes these forms now.

**A choice that moved to another record.** An early version of the live pages went by the position of an element if nothing else told two of them apart. If a row disappeared while somebody chose something from a list, the choice or the typed text stood in the row of another record afterwards, and a press on a button could reach the wrong one. Nothing in the rules of the language forbids this, and no attack on the server shows it. An element now belongs to its record or is made new, and tests in the browsers of three makers change lists below the hands of a visitor.

**A short cut with the old rule.** To save time, the machine runs groups of instructions that often stand together as one step. When the rule for the name of a person became stricter, some of these short cuts still had the old one, and a number that was calculated from a name counted as the name. The test for short cuts compared what a program prints, where it stops and how many steps it takes. It did not compare labels, and does now. This was found before a release.

Twice a random test had run for a long time beside the fault and could not see it, once because of what it never wrote and once because of what it never compared. We expect that more is left. **Doom has not been audited.** Version 0.2 is an early preview for learning and experiments, and not yet for services that people depend on.

## 10. Performance

Doom answers a web page with a database query in 0.34 ms, and it finishes four of our five small tasks faster than Python; for long pages it needs 10% more time than Python. This section gives the numbers, shows what the labels cost, and compares checks inside the engine with checks outside it.

### 10.1 The numbers

All times were taken on a desktop computer (Intel Core i9-13900K, 64 GB, Windows 11). Other programs were running on it, so the programs took turns, we counted the processor time of each process with all its threads instead of the time on the clock, rounds with too much other work were repeated, and each number is the median. Starting the program is included. The first table shows what the checks at build time cost.

| Generated program | Build | Judge |
| --- | --- | --- |
| 145 lines | 8 ms | 6 ms |
| 1,405 lines | 16 ms | 8 ms |
| 7,005 lines | 53 ms | 15 ms |
| 21,005 lines | 150 ms | 37 ms |

Starting `doom` alone takes 4 ms of each. For the second table we wrote five small tasks and made sure that all programs give the same answer.

| Task, median of 11 rounds in ms | Python | Doom |
| --- | --- | --- |
| Start and print one word | 20 | 6 |
| Recursion: the 32nd Fibonacci number, 7 million calls | 182 | 152 |
| Whole numbers: longest Collatz sequence below 100,000 | 449 | 164 |
| 200 web pages with 1,000 escaped lines each | 82 | 91 |
| 10,000 rows into SQLite and 10,000 searches | 59 | 38 |

For the task with the database, Doom needs 38 ms, Java 319 and C# 66 ms. Numbers are calculated in place, texts, lists and pages grow in place, and a query is read once and kept ready. The repository has the programs, the script and the times for all seven languages.

On the web, with a new connection for each request on the same computer, a plain page takes 0.24 ms in Doom and a page with a query for 20 rows takes 0.34 ms. Python needs 0.40 ms and 0.48 ms with Starlette behind uvicorn, a usual choice for a real program. The page with the query takes 0.14 ms less than in Python. The small server that comes with Python, which answers one request after the other and is not meant for the open network, needs 0.33 ms for it. For 16 visitors at once, Doom answers 14,800 such pages a second and Python 13,800 of them. All read the same rows from a file with a write-ahead log and send the same page. Requests that only read are answered side by side, which matters when many visitors come at once:

| Visitors at once | 1 | 4 | 16 |
| --- | --- | --- | --- |
| Pages of 1,000 rows in one second | 920 | 3,600 | 7,700 |

Only the clock can measure this and the times for one visitor. The servers took turns here as well, and each number is the middle of the best third of 9 rounds. The visitors were on the same computer as the server, so the numbers show the difference and not the limit.

We used Python 3.12, Java 25 and .NET 10. Java and C# translate the program on further threads while it runs. All of that counts here, so on a clock they would look better. Both come without a driver for SQLite, so they call the library directly. All languages use the SQLite that Doom is built with, except for Python, which has a copy of its own.

### 10.2 What the labels cost

To see what security costs while a program runs, we built a copy of Doom, for this measurement only, in which every label stays empty.

| Task, median of 11 rounds in ms | Doom | Without labels |
| --- | --- | --- |
| Recursion | 150 | 152 |
| Whole numbers | 163 | 163 |
| 200 long pages | 89 | 89 |
| SQLite | 38 | 38 |

In all four tasks, the copy is not measurably faster. All labels of a value together are two bytes that travel with it. The copy has these two bytes as well, and still joins them, so the comparison shows what filled labels and the questions about them cost, and not what an engine without any room for labels would save.

### 10.3 Checks inside the engine and around it

The same protection could be added to another language from outside. There are two usual ways.

**As a library.** We wrote a small library that attaches a label to each value and joins the labels in each calculation, and used it in two of the tasks. The table shows how many times as long the whole program takes with labels as without. For Doom that is the copy of Section 10.2. The numbers for the other languages are from version 0.1.0 of this paper.

| Task | Python | Java | C# | Rust | Doom, in the engine |
| --- | --- | --- | --- | --- | --- |
| Recursion | 12 | 1.9 | 3.8 | 2.3 | 1.0 |
| Whole numbers | 16 | 2.0 | 2.0 | 4.4 | 1.0 |

An engine that handles each value anyway can carry a label almost for free, while a library has to wrap every value and every calculation. A more refined library would do better, but it protects only the values that the author remembers to wrap.

**As a separate process.** A proxy or a policy service stands beside the program and sees its traffic, so every request takes a detour through another process. A study of service meshes, which put such a proxy beside every service, reports up to 185% more latency [51].

Many services have a proxy anyway, for encryption or to share the load, and Doom does not replace it. But a proxy sees only bytes. It cannot know that a word in a page came from a visitor or that a number came from a secret. The engine knows, because it was there when the value was made.

### 10.4 Why early checks pay off

- **The checks at build time are paid once.** A program of 21,005 lines builds in 150 ms. What is decided there does not have to be decided again for each visitor, and it cannot be skipped to save time.
- **Early is when a finding helps.** At Facebook, developers fixed almost none of the findings that an analysis listed for them later, and more than 70% when the same analysis reported them with the change they were making [49]. At Google, developers saw a real problem in 74% of the issues shown at compile time, and in 21% of those found in code that was already checked in [50]. Doom reports at the earliest of these moments, and to an agent as well as to a person.

## 11. Questions that readers are likely to have

**Is Doom fast enough for a real application?** Yes, for what it is made for: web applications with forms, pages and a database. A page with a query takes 0.34 ms (Section 10).

**Why a new language, and not a library, a framework or a scanner?** Those help, and many teams use them well. But each has to be chosen, set up and used everywhere, and the author can go around it. A scanner also has to guess what the code means. In Doom the author states it, for example who may use a page, and the compiler holds the program to it.

**Will better AI models make this unnecessary?** Models write correct syntax far more often than they did, and in the study in Section 8 their security has hardly moved. Even a very good model makes a mistake now and then, reads a hostile text, or works from a vague request. We do not give up compilers because programmers are good.

**How can an agent write a language that it has not learned?** The syntax follows Rust, the language fits on one page, and each finding comes with a fix and an example. Results from Idris suggest that this works [47].

**What if the compiler refuses good code?** There is no switch to turn a rule off, but each finding names a way to write the program that builds. Where a rule turns out to be wrong, the rule changes, for everyone.

**What if I need something that Doom does not have?** A program can use libraries that others wrote in Doom, and it can declare another program or service and call it. It cannot load native code into its own process, because that would undo the protection.

**Can a determined author get around the rules?** An author cannot switch off the checks, because the server judges each program again and the runtime does not trust the compiler. An author can still mislead: a page declared public that should not be, or a password under a name like `x` (Section 12). Section 9.6 shows that the rules themselves can have holes. That is why a person reviews the short list of pages and permissions.

**What happens when a new kind of flaw is found?** It becomes a rule. A server can build its programs again from their source, so the rule also reaches those that already run there (Section 5.5).

**Do I still need reviews and tests?** Yes. Doom does not know what your business wants. It takes the known flaws out of the review, so that the review can look at the rest. The record of each build can serve as evidence, but it is no certificate.

**What does it take to try Doom?** One command installs it on Windows, Linux and macOS, and the web site has the compiler in it, so a first program needs no installation at all. Doom is free and open source, and it runs on one computer without a service or an account. It is an early preview that has not been audited, so use it to learn, to experiment and to attack it, and not in production.

## 12. What Doom leaves to people

Doom takes the known flaws out of a program. These things stay with the people who write and run it:

- *Business rules.* Doom insists that a query uses the signed-in person. It cannot tell whether the query compares them with the right column, or whether a discount should be 10%.
- *Secrets in disguise.* A key in a known format is found, and so is a password under a telling name. A password in a variable called `x` is not.
- *A check that is right in form only.* With `expect` the author vouches for the form of a text. Whether the form is the right one, nobody checks.
- *What behaviour reveals.* A program may still ask whether a whole guess is right, and whoever may ask can try many. So a secret has to be long and random. The time that a program takes, and which limit it reaches, can also depend on a secret.
- *Numbers under other names.* A counting number that was copied into a column with an unrelated name can still be used as a reference.
- *What a model says.* The answer of an AI model cannot become code and gets no permission. Whether it is true, nobody checks. A tool does what its function does, whatever the agent was told that calls it.
- *What a query gives back.* It counts as the program’s own, also if it only repeats a value of the request.
- *Everything around the program.* That includes the operating system, a stolen signing key, and faults in Doom, in its libraries and in SQLite.

## 13. How Doom can grow

Attacks change, and a language that promises security has to change with them. Doom is built so that a new insight is added in one place and then holds for every program, new and old.

- **New flaws become new rules.** A rule enters the compiler together with a code, a reason, a fix and cases that attack it. A server that builds its programs again applies the new rule to everything it runs, which works today (Section 5.5). In other languages a new insight becomes advice, and every team has to hear of it.
- **Rules for the applications that come next.** Version 0.1.0 of this paper named e-mail, uploads and questions to models as the next step. They have their rules now: nobody from outside picks who gets a mail, a file from a visitor is stored only under an ending that fits its first bytes, and no secret gets into a question. Payments, and programs that act for people in other services, can get rules in the same way.
- **The rules of a company.** The Doomfile and the Deployfile already limit what a program may do. They could also carry rules of a company, for example that a certain column never leaves through a page.
- **A faster engine under the same rules.** The engine answers several requests at once since version 0.2. It could also translate programs to machine code without touching a rule. A translated program carries its labels along, because much of the protection happens while it runs.
- **Proof and review.** What Doom promises about secrets is tested today (Section 9.3), and a formal model could prove it. Independent reviewers have not looked at the judge and the runtime, and Section 9.6 shows why they should before anybody relies on them.
- **The test with agents.** Agents get the same tasks in Doom and in common languages, and we measure how many programs work, how many can be exploited, and how many rounds of correction they need. BaxBench [2] offers tasks and exploits that can be adapted.
- **An ecosystem that shows its permissions.** `doom add` already says what a library asks for before it becomes part of a program. A public collection of libraries could show this for each of them, so that people and agents can choose with that in view.

## 14. Conclusion

Most of the flaws that attackers use are old and well understood. Doom shows that a language can treat many of them like a missing bracket: the program does not build, the message says how to fix it, and no setting turns the rule off. What cannot be decided at build time is stopped while the program runs, and the check does not depend on the compiler being right.

Other languages leave these contracts to frameworks, scanners and discipline. Doom puts them inside, where they cannot be forgotten and where they cost little. That helps every programmer, and it matters most when the author is a machine that learned from code with the old flaws in it and writes faster than people can read.

This moves the known part of the problem from the attention of the author to the tool, so that people can spend theirs on what only people can judge. We propose Doom as a foundation for the applications that agents will write, and we invite others to test it, attack it and build on it.

## Availability

Doom is open source under the Apache 2.0 licence, at [github.com/doom-lang/doom](https://github.com/doom-lang/doom). The repository holds the specification, the guides, the examples, the conformance cases and the attack programs. The web site at [doom-lang.com](https://doom-lang.com/) has the compiler in it.

*Doom* is used in its old sense of a judgment. The project is not affiliated with, sponsored by or endorsed by id Software, ZeniMax Media or Microsoft. DOOM is a registered trademark of its owner for video games.

## References

1. H. Pearce, B. Ahmad, B. Tan, B. Dolan-Gavitt, R. Karri. [Asleep at the Keyboard? Assessing the Security of GitHub Copilot’s Code Contributions](https://arxiv.org/abs/2108.09293). IEEE Symposium on Security and Privacy, 2022, pp. 754-768.
2. M. Vero, N. Mündler, V. Chibotaru, V. Raychev, M. Baader, N. Jovanović et al. [BaxBench: Can LLMs Generate Correct and Secure Backends?](https://arxiv.org/abs/2502.11844) ICML, 2025.
3. N. Perry, M. Srivastava, D. Kumar, D. Boneh. [Do Users Write More Insecure Code with AI Assistants?](https://arxiv.org/abs/2211.03622) ACM CCS, 2023, pp. 2785-2799.
4. [Agent Languages](https://agentlanguages.dev/), a catalogue of programming languages for AI agents. Read on 24 December 2026.
5. M. Odersky, Y. Zhao, Y. Xu, O. Bračevac, C. N. Pham. [Tracking Capabilities for Safer Agents](https://arxiv.org/abs/2603.00991). arXiv, 2026.
6. T. Zhou, L. D’Antoni, N. Polikarpova. [Language-Based Agent Control](https://arxiv.org/abs/2605.12863). arXiv, 2026.
7. H. Tan, Y. Wang, P. Zhang, S. Li, J. Shen. [ETAS: An Effect-Typed Language for Agent Systems](https://arxiv.org/abs/2607.17780). arXiv, 2026.
8. Z. Garby, A. D. Gordon, D. Sands. [The LLMbda Calculus: AI Agents, Conversations, and Information Flow](https://arxiv.org/abs/2602.20064). arXiv, 2026.
9. B. Mohammadi. [Pel, A Programming Language for Orchestrating AI Agents](https://arxiv.org/abs/2505.13453). arXiv, 2025.
10. J. Dantanarayana, S. Kashmira, X. Ma et al. [Agent-Native by Design: A Programming Language for Agentic Applications](https://arxiv.org/abs/2611.21298). arXiv, 2026.
11. D. E. Denning. [A Lattice Model of Secure Information Flow](https://doi.org/10.1145/360051.360056). Communications of the ACM 19(5), 1976, pp. 236-243.
12. A. Sabelfeld, A. C. Myers. [Language-Based Information-Flow Security](https://doi.org/10.1109/jsac.2002.806121). IEEE Journal on Selected Areas in Communications 21(1), 2003, pp. 5-19.
13. A. C. Myers. [JFlow: Practical Mostly-Static Information Flow Control](https://doi.org/10.1145/292540.292561). POPL, 1999, pp. 228-241.
14. D. Stefan, A. Russo, J. C. Mitchell, D. Mazières. [Flexible Dynamic Information Flow Control in Haskell](https://doi.org/10.1145/2034675.2034688). Haskell Symposium, 2011, pp. 95-106.
15. A. Chlipala. [Static Checking of Dynamically-Varying Security Policies in Database-Backed Applications](https://www.usenix.org/conference/osdi10/static-checking-dynamically-varying-security-policies-database-backed-applications). OSDI, 2010.
16. J. Parker, N. Vazou, M. Hicks. [LWeb: Information Flow Security for Multi-Tier Web Applications](https://doi.org/10.1145/3290388). Proceedings of the ACM on Programming Languages 3 (POPL), 2019.
17. J. Yang, T. Hance, T. H. Austin, A. Solar-Lezama, C. Flanagan, S. Chong. [Precise, Dynamic Information Flow for Database-Backed Applications](https://doi.org/10.1145/2908080.2908098). PLDI, 2016, pp. 631-647.
18. D. Schultz, B. Liskov. [IFDB: Decentralized Information Flow Control for Databases](https://doi.org/10.1145/2465351.2465357). EuroSys, 2013, pp. 43-56.
19. J. H. Saltzer, M. D. Schroeder. [The Protection of Information in Computer Systems](https://doi.org/10.1109/proc.1975.9939). Proceedings of the IEEE 63(9), 1975, pp. 1278-1308.
20. N. Hardy. [The Confused Deputy](https://doi.org/10.1145/54289.871709). ACM SIGOPS Operating Systems Review 22(4), 1988, pp. 36-38.
21. M. S. Miller. [Robust Composition: Towards a Unified Approach to Access Control and Concurrency Control](http://www.erights.org/talks/thesis/). PhD thesis, Johns Hopkins University, 2006.
22. D. Melicher, Y. Shi, V. Zhao, A. Potanin, J. Aldrich. [Using Object Capabilities and Effects to Build an Authority-Safe Module System](https://doi.org/10.1145/3190619.3191691). HotSoS, 2018.
23. G. C. Necula. [Proof-Carrying Code](https://doi.org/10.1145/263699.263712). POPL, 1997, pp. 106-119.
24. G. Morrisett, D. Walker, K. Crary, N. Glew. [From System F to Typed Assembly Language](https://doi.org/10.1145/268946.268954). POPL, 1998, pp. 85-97.
25. X. Leroy. [Java Bytecode Verification: Algorithms and Formalizations](https://doi.org/10.1023/a:1025055424017). Journal of Automated Reasoning 30, 2003, pp. 235-269.
26. C. Kern. [Securing the Tangled Web](https://doi.org/10.1145/2643134). Communications of the ACM 57(9), 2014, pp. 38-47.
27. M. Czapiński, J. Bangert, T. Maufer, K. Guliani. [Writing Code](https://google.github.io/building-secure-and-reliable-systems/raw/ch12.html). Chapter 12 of Building Secure and Reliable Systems, O’Reilly, 2020.
28. C. Kern. [Developer Ecosystems for Software Safety](https://doi.org/10.1145/3651621). Communications of the ACM 67(6), 2024, pp. 52-60.
29. S. Josefsson, I. Liusvaara. [RFC 8032: Edwards-Curve Digital Signature Algorithm (EdDSA)](https://www.rfc-editor.org/rfc/rfc8032). 2017.
30. A. Biryukov, D. Dinu, D. Khovratovich, S. Josefsson. [RFC 9106: Argon2 Memory-Hard Function for Password Hashing and Proof-of-Work Applications](https://www.rfc-editor.org/rfc/rfc9106). 2021.
31. K. Davis, B. Peabody, P. Leach. [RFC 9562: Universally Unique IDentifiers (UUIDs)](https://www.rfc-editor.org/rfc/rfc9562). 2024.
32. OWASP. [Top 10:2025](https://owasp.org/Top10/2025/0x00_2025-Introduction/).
33. R. A. DeMillo, R. J. Lipton, F. G. Sayward. [Hints on Test Data Selection: Help for the Practicing Programmer](https://doi.org/10.1109/c-m.1978.218136). Computer 11(4), 1978, pp. 34-41.
34. A. Chlipala. [Ur/Web: A Simple Model for Programming the Web](https://doi.org/10.1145/2958736). Communications of the ACM 59(8), 2016, pp. 93-100.
35. D. Rajchenbach-Teller. [OPA: Language Support for a Sane, Safe and Secure Web](https://wiki.owasp.org/images/5/50/OWASP_AppSec_Research_2010_OPA_by_Rajchenbach-Teller.pdf). Talk at OWASP AppSec Research, 2010.
36. Ballerina. [Release notes of Swan Lake Beta1](https://ballerina.io/downloads/swan-lake-release-notes/swan-lake-beta1/), on the removal of the taint check.
37. CISA, FBI. [Secure by Design Alert: Eliminating SQL Injection Vulnerabilities in Software](https://www.cisa.gov/resources-tools/resources/secure-design-alert-eliminating-sql-injection-vulnerabilities-software). 25 March 2024.
38. S. Mullan, A. Buckley. [JEP 486: Permanently Disable the Security Manager](https://openjdk.org/jeps/486). OpenJDK, release 24.
39. European Union. [Regulation (EU) 2024/2847, Cyber Resilience Act](https://eur-lex.europa.eu/eli/reg/2024/2847/oj/eng). 2024. The dates are on the [page of the European Commission](https://digital-strategy.ec.europa.eu/en/policies/cra-reporting).
40. Perl documentation. [perlsec: Perl security](https://perldoc.perl.org/perlsec), on taint mode.
41. W. Enck, P. Gilbert, S. Han, V. Tendulkar, B.-G. Chun, L. P. Cox et al. [TaintDroid: An Information-Flow Tracking System for Realtime Privacy Monitoring on Smartphones](https://doi.org/10.1145/2619091). ACM Transactions on Computer Systems 32(2), 2014.
42. S. Cauligi, G. Soeller, B. Johannesmeyer, F. Brown, R. S. Wahby, J. Renner et al. [FaCT: A DSL for Timing-Sensitive Computation](https://doi.org/10.1145/3314221.3314605). PLDI, 2019, pp. 174-189.
43. Oracle. [Programming WebLogic Enterprise JavaBeans](https://docs.oracle.com/cd/E13222_01/wls/docs81/ejb/appc_ejbc.html), release 8.1, on the tool appc.
44. F. Brombacher. [Spring 2026 GenAI Code Security Update: Despite Claims, AI Models Are Still Failing Security](https://www.veracode.com/blog/spring-2026-genai-code-security/). Veracode, 24 March 2026.
45. J. Akhoundali, H. Hamidi, K. Rietveld, O. Gadyatskaya. [Eradicating the Unseen: Detecting, Exploiting, and Remediating a Path Traversal Vulnerability across GitHub](https://arxiv.org/abs/2505.20186). arXiv, 2025.
46. S. Blyth, S. A. Licorish, C. Treude, M. Wagner. [Static Analysis as a Feedback Loop: Enhancing LLM-Generated Code Beyond Correctness](https://arxiv.org/abs/2508.14419). arXiv, 2025.
47. M. Li, B. Krishnamachari. [Compiler-Guided Inference-Time Adaptation: Improving GPT-5 Programming Performance in Idris](https://arxiv.org/abs/2602.11481). arXiv, 2026.
48. D. Lunghi, A. E. Djiré, Z. Chenail-Larcher, M. Tessa, Q. Stiévenart, J. Klein et al. [Static Analysis Guidance for Secure LLM Code Generation](https://arxiv.org/abs/2611.26312). arXiv, 2026.
49. D. Distefano, M. Fähndrich, F. Logozzo, P. W. O’Hearn. [Scaling Static Analyses at Facebook](https://doi.org/10.1145/3338112). Communications of the ACM 62(8), 2019, pp. 62-70.
50. C. Sadowski, E. Aftandilian, A. Eagle, L. Miller-Cushon, C. Jaspan. [Lessons from Building Static Analysis Tools at Google](https://doi.org/10.1145/3188720). Communications of the ACM 61(4), 2018, pp. 58-66.
51. X. Zhu, G. She, B. Xue, Y. Zhang, Y. Zhang, X. K. Zou et al. [Dissecting Service Mesh Overheads](https://arxiv.org/abs/2207.00592). arXiv, 2022.
52. B. Meyer. [Applying “Design by Contract”](https://doi.org/10.1109/2.161279). Computer 25(10), 1992, pp. 40-51.
53. K. R. M. Leino. [Dafny: An Automatic Program Verifier for Functional Correctness](https://doi.org/10.1007/978-3-642-17511-4_20). LPAR, 2010, pp. 348-370.
