"""Every page of the documentation. A new guide is one more Page here: the menu, the start page, the search, the map of the site
and llms.txt follow."""
import os
from typing import NamedTuple
from common import ROOT

class Page(NamedTuple):
    """`short` is the name in menus, `line` says what the page is for, `title` and `about` are what a search engine shows, and
    `more` names pages that go with it. A page whose source is not there is left out."""
    name: str
    source: str
    short: str
    line: str
    title: str
    about: str
    more: tuple = ()

# In the order in which one page leads to the next.
GROUPS = [
    ("start", "Start", "Never seen it? Begin here.", [
        Page("beginners-guide", "docs/beginners-guide.md", "Beginner's guide", "Five small programs, from splitting a bill to a message board on the web. You need no security knowledge",
             "Learn Doom: a beginner's guide in five programs", "Learn the Doom programming language with five small programs, from splitting a bill to a message board on the web. You need no security knowledge.", ("getting-started", "cookbook")),
        Page("getting-started", "docs/getting-started.md", "Getting started", "Build it, run the examples, write a first program",
             "Get started with Doom: install, build and run", "Build the Doom compiler on Windows, macOS or Linux, run the examples under attack, and write a first program whose page is escaped without your help.", ("beginners-guide", "language", "editors")),
    ]),
    ("learn", "Learn", "The language, one subject at a time.", [
        Page("language", "docs/language.md", "The language", "Types, capabilities, templates and secrets",
             "The Doom language: types, capabilities, templates", "Doom on one page for people who know another language: types, structs, matching, capabilities, templates that keep data and code apart, and secrets.", ("functions", "contracts", "cookbook")),
        Page("contracts", "docs/contracts.md", "Contracts", "Promises that the machine checks, and proofs",
             "Contracts in Doom: requires, ensures and proofs", "Say what a function needs and promises with requires and ensures. Doom proves what it can, checks the rest at every call, and turns contracts into tests.", ("language", "tools", "errors")),
        Page("web", "docs/web.md", "Web programs", "Routes, log-in and calls to other servers",
             "Web programs in Doom: routes, log-in and requests", "Write a web server with built-in log-in, private records and calls to other servers. The headers, sessions and limits of a safe site are always on.", ("cookbook", "security", "functions")),
        Page("cookbook", "docs/cookbook.md", "Cookbook", "Short programs to copy",
             "Doom cookbook: short, complete programs to copy", "Complete programs to copy: forms, accounts and private records, SQLite, JSON files, API keys, signed webhooks, tests and limits. Each one compiles as it is.", ("functions", "web")),
        Page("packages", "docs/packages.md", "Packages and deployment", "Modules, dependencies without permissions, signing and servers",
             "Doom packages: dependencies, signing, deployment", "Split a program into modules, add dependencies that start without any permission, approve the rules, sign the result and deploy it on a server.", ("tools", "security")),
    ]),
    ("work", "Work", "The command, the editor and the agent.", [
        Page("tools", "docs/tools.md", "Tools", "Every command: check, build, run, test, format, explain",
             "Doom tools: check, build, run, test and explain", "Every command of Doom: find errors, format, test with random values, read errors as data, prove contracts and record the effects of a run.", ("editors", "errors")),
        Page("editors", "docs/editors.md", "Editors", "VS Code, Neovim, Sublime Text and every other",
             "Doom in VS Code, Neovim, Sublime Text and others", "Set up colours, errors while you type and proved contracts for Doom in VS Code, Neovim, Sublime Text, Helix or any editor with a language client.", ("tools", "getting-started")),
        Page("agents", "docs/agents.md", "Coding agents", "Let an agent write Doom, and see what it may touch",
             "Doom for AI coding agents: skill, tools and rules", "Set up a coding agent for Doom: the skill file, errors as data with a fix for each, the guides without a network, and what a person has to approve.", ("tools", "errors", "contracts")),
    ]),
    ("look-up", "Look up", "One name, one code, one rule.", [
        Page("functions", "crates/doom-cli/src/lsp/names.rs", "Built-in functions", "Each function, what it needs, and what becomes of untrusted and secret values",
             "Built-in functions of Doom: reference with filters", "All built-in functions of Doom: how to write them, the capability they need, and what becomes of untrusted and secret values. Filter by module or text.", ("language", "cookbook", "errors")),
        Page("errors", "docs/errors.md", "Error codes", "What a code means, with a wrong and a right program",
             "Doom error codes: meaning, fix and example of each", "What each error code of Doom means, why the rule exists and how to fix it, with a wrong and a right program side by side. Filter by phase and subject.", ("functions", "security", "tools")),
        Page("spec", "SPEC.md", "Specification", "The source of truth, with every rule",
             "Doom language specification", "The normative specification of Doom: grammar, labels, static analysis, bytecode, the judge, types, modules, signing and the standard library.", ("functions", "architecture")),
        Page("lexicon", "docs/lexicon.md", "Lexicon", "Judge, verdict, sealed, doomed: what the words mean",
             "Lexicon of Doom: judge, verdict, sealed, doomed", "What people mean when they say that a program was judged, sealed or doomed. Seven words of the Doom language, their origin and how to use them.", ("beginners-guide", "errors")),
    ]),
    ("understand", "Understand", "Why it holds, what it costs, and where it ends.", [
        Page("questions", "docs/questions.md", "Questions", "Short answers about SQL injection, Rust, agents and production",
             "Questions about Doom, a secure programming language", "How does a language stop SQL injection at compile time? Is Doom an information flow control language? Is it good for AI agents? Short, honest answers.", ("security", "paper", "compare")),
        Page("security", "docs/security.md", "Security model", "Guarantees, and known limits",
             "Security model of Doom: guarantees and known limits", "Eight guarantees that hold for every program the judge accepts, who enforces them, what has to be trusted, how it is tested, and the known limits.", ("paper", "compare", "web")),
        Page("architecture", "docs/architecture.md", "Architecture", "The crates, the sealed file and the machine",
             "Architecture of Doom: compiler, judge and runtime", "How Doom is built in Rust: the crates, the sealed artifact, the stack machine that checks labels before each effect, and which part has to be trusted.", ("spec", "performance", "contributing")),
        Page("performance", "docs/performance.md", "Performance", "What the checks cost, and the limits of a program",
             "Performance of Doom: speed, cost of checks, limits", "Doom checks the label of every value and is still faster than Python in five small tasks. The numbers, what the checks cost, and the limits of a program.", ("compare", "architecture")),
        Page("compare", "docs/compare/README.md", "Comparison", "Twenty flaws in seven languages, to repeat yourself",
             "Doom compared with C, C++, Rust, C#, Java, Python", "The same twenty security flaws and five small tasks in Doom, C, C++, Rust, C#, Java and Python, with the scripts to repeat the comparison yourself.", ("performance", "security", "paper")),
        Page("paper", "docs/paper.md", "The paper", "Why a known flaw should be treated like a syntax error, how Doom does it, and how it was attacked",
             "The Doom paper: security flaws as syntax errors", "Why a known security flaw should be a build error, how labels, a judge and a runtime enforce it without the author, and how the design was attacked.", ("security", "compare", "architecture")),
    ]),
    ("project", "Project", "Take part, and see what changed.", [
        Page("contributing", "CONTRIBUTING.md", "Contributing", "How to check a change, and the rules",
             "Contribute to Doom: checks, rules and attacks", "How to help with Doom: report a way around a guarantee in private, run the checks and the fuzzer, and the rules that every change has to keep.", ("architecture", "security")),
        Page("roadmap", "ROADMAP.md", "Roadmap", "What is being built, what comes after it, and what is not planned",
             "Roadmap of Doom: version 0.2 and after", "What comes next in the Doom programming language: version 0.2 with enums, accounts, live pages and tools for coding agents, what follows, and what is not planned.", ("changelog", "contributing")),
        Page("changelog", "CHANGELOG.md", "Changelog", "What is new in each version",
             "Changelog of Doom", "What changed in each version of the Doom programming language: the language, the built-in functions, the tools, the web server and the editors.", ("getting-started", "language")),
    ]),
]
LISTED = [p for *_, pages in GROUPS for p in pages if os.path.exists(os.path.join(ROOT, p.source))]
BY_NAME = {p.name: p for p in LISTED}

START_ABOUT = "Learn Doom, a secure programming language, or look something up: guides, recipes to copy, all built-in functions, error codes and the specification."
# The long texts have a wider letter, a head in colour and a PDF.
ARTICLES = {"beginners-guide": "beginners-guide.pdf", "paper": "doom-paper.pdf"}
# These pages are made from data and not from Markdown, and use the whole width.
MADE = ("functions", "errors")
# Where somebody corrects a page that a script writes.
EDIT = {"errors": "crates/doom-cli/src/explain.rs"}
# What most people look for in the cookbook, and the guides that the landing page names.
RECIPES = ("a-page-with-a-form", "accounts-and-private-records", "store-records-and-find-them", "call-an-api-with-a-key", "read-a-json-file", "receive-a-signed-webhook")
FIRST = ("getting-started", "language", "contracts", "cookbook", "web", "security")
# The host serves docs/x.html as docs/x and redirects the long form, so links have the short one.
LINKS = {p.source: p.name for p in LISTED} | {"docs/README.md": "./"}
