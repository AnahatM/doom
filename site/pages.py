"""Every page of the site. A new guide is one more Page in GROUPS, and a page of another kind one more in ROOMS: the bar, the foot,
the menu beside the guides, the search, the maps of the site and llms.txt follow."""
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
        Page("getting-started", "docs/getting-started.md", "Getting started", "Install it, write a first program with a test, choose what to make",
             "Get started with Doom: install, build and run", "Install Doom on Windows, macOS or Linux, make a program with doom new, see what the compiler refuses, and choose between a page, accounts, an API and a tool.", ("beginners-guide", "language", "editors")),
    ]),
    ("learn", "Learn", "The language, for people who know another one.", [
        Page("short", "docs/short.md", "On one page", "All of the language in a few minutes, for people who know another one, and for models",
             "Doom on one page: the whole language, short", "The whole Doom language on one page: what to write instead of the habits of other languages, types, permissions, web programs, contracts and tests.", ("language", "agents", "functions")),
        Page("language", "docs/language.md", "The language", "Types, capabilities, templates and secrets",
             "The Doom language: types, capabilities, templates", "The Doom language for people who know another one: types, enums, what may be missing, lists, capabilities, templates that keep data and code apart, and secrets.", ("functions", "contracts", "cookbook")),
        Page("contracts", "docs/contracts.md", "Contracts", "Promises that the machine checks, and proofs",
             "Contracts in Doom: requires, ensures and proofs", "Say what a function needs and promises with requires and ensures. Doom proves what it can, checks the rest at every call, and turns contracts into tests.", ("language", "tools", "errors")),
        Page("cookbook", "docs/cookbook.md", "Cookbook", "Short programs to copy",
             "Doom cookbook: short, complete programs to copy", "Complete programs to copy: forms, accounts and private records, SQLite, JSON files, API keys, signed webhooks, tests and limits. Each one compiles as it is.", ("functions", "web")),
    ]),
    ("make", "Make", "Pages, data, accounts, APIs.", [
        Page("web", "docs/web.md", "Web programs", "Pages, forms, uploads, pages that change without a reload, jobs",
             "Web programs in Doom: routes, log-in and requests", "Write a web server with built-in log-in, private records and calls to other servers. The headers, sessions and limits of a safe site are always on.", ("accounts", "cookbook", "security")),
        Page("ui", "docs/ui.md", "Pages with ui", "Tables, forms, dialogs and charts without HTML by hand",
             "ui: web pages in Doom without HTML by hand", "The page library of Doom: navigation, tables, forms that check what comes back, dialogs, tabs and charts, in four themes, with the code of every part.", ("web", "cookbook", "packages")),
        Page("database", "docs/database.md", "Databases", "Tables, queries, and changes that run once",
             "Databases in Doom: SQL, migrations and checks", "Keep data in SQLite with Doom: queries that are checked before they run, migrations that run once and completely, backups, and no SQL injection.", ("web", "cookbook", "errors")),
        Page("accounts", "docs/accounts.md", "Accounts and e-mail", "Joining, a second factor, lost passwords and mail, in one line",
             "Accounts in Doom: second factor and links by e-mail", "Give a web program accounts with one line: joining by e-mail, codes from an app, lost passwords, a list of sessions, and mail that cannot be abused.", ("web", "security", "functions")),
        Page("api", "docs/api.md", "APIs and agents", "JSON of a type, OpenAPI, and tools for AI agents",
             "JSON APIs and MCP tools in Doom, with OpenAPI", "Take JSON that is checked against a type, answer with a status, describe an API as OpenAPI 3.1, and let AI agents call functions over the Model Context Protocol.", ("web", "ai", "cookbook")),
        Page("ai", "docs/ai.md", "Asking AI models", "Answers as text or data, and what a model can be talked into",
             "Ask AI models from Doom: typed answers, no leaks", "Ask an AI model for a text or for data of a type. The key and all secrets stay out of the question, the answer never becomes code, and prompt injection is explained honestly.", ("api", "agents", "security")),
    ]),
    ("work", "Work", "The command, the editor, the agent and the server.", [
        Page("tools", "docs/tools.md", "Tools", "Every command: check, build, run, test, format, explain",
             "Doom tools: check, build, run, test and explain", "Every command of Doom: find errors, format, test with random values, read errors as data, prove contracts and record the effects of a run.", ("editors", "errors")),
        Page("editors", "docs/editors.md", "Editors", "VS Code, Neovim, Sublime Text and every other",
             "Doom in VS Code, Neovim, Sublime Text and others", "Set up colours, errors while you type and proved contracts for Doom in VS Code, Neovim, Sublime Text, Helix or any editor with a language client.", ("tools", "getting-started")),
        Page("agents", "docs/agents.md", "Coding agents", "Let an agent write Doom, and see what it may touch",
             "Doom for AI coding agents: skill, tools and rules", "Set up a coding agent for Doom: the skill file, errors as data with a fix for each, the guides without a network, and what a person has to approve.", ("tools", "errors", "contracts")),
        Page("packages", "docs/packages.md", "Packages and deployment", "Modules, dependencies without permissions, signing and servers",
             "Doom packages: dependencies, signing, deployment", "Split a program into modules, add dependencies that start without any permission, approve the rules, sign the result and deploy it on a server.", ("tools", "security")),
        Page("running", "docs/running.md", "Running a program for others", "Health, numbers, logs, stopping, a proxy, and a list before going live",
             "Run a Doom server: health, metrics, logs, systemd", "Keep a server in Doom running: health checks, Prometheus numbers, logs in JSON with request ids, an orderly stop, systemd, containers, Caddy and nginx.", ("packages", "web", "security")),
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
             "Performance of Doom: speed, cost of checks, limits", "Doom checks the label of every value and is still faster than Python in four of five small tasks. The numbers, what the checks cost, and the limits of a program.", ("compare", "architecture")),
        Page("compare", "docs/compare/README.md", "Comparison", "Twenty flaws in seven languages, to repeat yourself",
             "Doom compared with C, C++, Rust, C#, Java, Python", "The same twenty security flaws and five small tasks in Doom, C, C++, Rust, C#, Java and Python, with the scripts to repeat the comparison yourself.", ("performance", "security", "paper")),
        Page("paper", "docs/paper.md", "The paper", "Why a known flaw should be treated like a syntax error, how Doom does it, and how it was attacked",
             "The Doom paper: security flaws as syntax errors", "Why a known security flaw should be a build error, how labels, a judge and a runtime enforce it without the author, and how the design was attacked.", ("security", "compare", "architecture")),
    ]),
    ("project", "Project", "Take part, and see what changed.", [
        Page("contributing", "CONTRIBUTING.md", "Contributing", "How to check a change, and the rules",
             "Contribute to Doom: checks, rules and attacks", "How to help with Doom: report a way around a guarantee in private, run the checks and the fuzzer, and the rules that every change has to keep.", ("architecture", "security")),
        Page("roadmap", "ROADMAP.md", "Roadmap", "Ideas, and what is not planned",
             "Roadmap of Doom", "What could come next in the Doom programming language, and what is not planned: no switch that turns a check off, and no scripts of a program inside a page.", ("changelog", "contributing")),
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
# Guides that also are a page outside of the documentation. Search engines are told to take that one.
HOMES = {"questions": "questions", "roadmap": "roadmap", "lexicon": "lexicon"}
# Repositories that go with a page, and what the link says. They show once they are public (common.py).
BESIDE = {"beginners-guide": (("doom-guides", "Seven guides to build along"),), "getting-started": (("doom-guides", "Seven guides to build along"),), "web": (("doom-apps", "Five working apps"),), "cookbook": (("doom-guides", "Seven guides to build along"),),
          "tools": (("setup-doom", "Check every push with GitHub Actions"),), "packages": (("setup-doom", "Check every push with GitHub Actions"),), "agents": (("doom-knowledge", "All of Doom as notes for agents"), ("setup-doom", "Check every push with GitHub Actions")), "ui": (("doom-apps", "Five working apps"),)}
# What most people look for in the cookbook, and the guides that the landing page names.
RECIPES = ("a-page-with-a-form", "accounts-and-private-records", "store-records-and-find-them", "call-an-api-with-a-key", "read-a-json-file", "receive-a-signed-webhook")
FIRST = ("getting-started", "language", "contracts", "cookbook", "web", "security")
# The host serves docs/x.html as docs/x and redirects the long form, so links have the short one.
LINKS = {p.source: p.name for p in LISTED} | {"docs/README.md": "./"}

class Room(NamedTuple):
    """A page outside of the documentation. rooms.py makes it from site/rooms/<name>.html. `icon` is a stone of gems.py, and the other
    words mean the same as in Page."""
    name: str
    icon: str
    short: str
    line: str
    title: str
    about: str
    more: tuple = ()

ROOMS = [
    Room("features", "star", "Features", "What is in it, with the line of code for each",
         "Features of Doom, a secure programming language", "Accounts in one line, live pages without a script, queries that cannot be injected, contracts that are proved, tools for AI agents. Every feature of Doom with its line of code.", ("how-it-works", "docs/language", "docs/cookbook")),
    Room("how-it-works", "chip", "How it works", "From your source to the machine that checks it",
         "How Doom works: compiler, judge and machine", "Doom compiles to sealed bytecode, a judge verifies it, and a machine written in Rust runs it and checks every effect. One program, followed from source to output.", ("security", "docs/architecture", "docs/spec")),
    Room("agents", "agent", "For agents", "The agent writes, the compiler corrects, you approve",
         "Doom for coding agents: the compiler corrects the agent", "An agent writes Doom, the compiler refuses what is unsafe and says how to fix it, and you read a short review. Set it up with a skill, an MCP server or a shell.", ("docs/agents", "docs/short", "docs/contracts")),
    Room("audit", "check", "Check your app", "Sixteen checks for apps in any language",
         "Check the security of your app: sixteen checks, free and open source", "doom-audit looks for known security flaws in an app in any language, with your coding agent, your own model or none, and says what it did not check. Free and open source.", ("agents", "docs/compare", "security")),
    Room("security", "shield", "Security", "What holds for every program, and what does not",
         "Security of Doom: eight guarantees and their limits", "Eight guarantees that hold for every program Doom accepts, who enforces each one, how they were attacked, and what Doom does not do.", ("docs/security", "docs/errors", "docs/paper")),
    Room("lexicon", "book", "Lexicon", "Judge, verdict, sealed, doomed",
         "Lexicon of Doom: judge, verdict, sealed, doomed", "What people mean when they say that a program was judged, sealed or doomed. Seven words of the Doom programming language, their origin and how to use them.", ("docs/beginners-guide", "features", "docs/errors")),
    Room("speed", "bolt", "Speed", "Five tasks in seven languages, measured",
         "Speed of Doom beside C, C++, Rust, C#, Java and Python", "Doom checks the label of every value and is still faster than Python in four of five small tasks. All times, in seven languages, and how long it takes to build and to judge.", ("docs/performance", "docs/compare", "how-it-works")),
    Room("why-now", "glass", "Why now", "Agents write the code, and repeat old flaws",
         "Why a secure programming language now", "AI agents write more code than anyone can review, and studies find known flaws in much of it. Why a known flaw should fail the build like a syntax error.", ("docs/paper", "agents", "docs/compare")),
    Room("new", "medal", "What is new", "The newest version in short",
         "What is new in Doom", "The newest version of the Doom programming language in short: the language, pages and servers, accounts, agents and tools, with a link to every change.", ("docs/changelog", "roadmap", "docs/getting-started")),
    Room("roadmap", "road", "Roadmap", "Ideas, and what will never come",
         "Roadmap of Doom", "What could come next in the Doom programming language, and what is not planned: no switch that turns a check off, and no scripts of a program inside a page.", ("new", "community", "docs/contributing")),
    Room("questions", "ask", "Questions", "Short answers about SQL injection, Rust, agents, production",
         "Questions about Doom, a secure programming language", "How does a language stop SQL injection at compile time? Is Doom an information flow control language? Is it good for AI agents? Short, honest answers.", ("security", "docs/paper", "docs/compare")),
    Room("community", "people", "Community", "Follow it, break it, help with it",
         "Community of Doom: follow, report, contribute", "Where to follow the Doom programming language, how to report a hole in private, and the four kinds of help that are most welcome.", ("docs/contributing", "posts", "roadmap")),
    Room("posts", "film", "Posts and films", "What was published about Doom, on every channel",
         "Posts and films about Doom", "Films and posts about the Doom programming language on YouTube, X and Instagram, newest first.", ("community", "press")),
    Room("knowledge", "graph", "Knowledge", "All guides and ideas as a map that turns",
         "Knowledge map of Doom", "How the guides, ideas and rules of the Doom programming language hang together: a map in three dimensions, and the same as a list.", ("docs/", "site-map")),
    Room("press", "horn", "Press and brand", "Logos, colours, descriptions and pictures to use",
         "Press and brand kit of Doom", "Logo files, colours, short and long descriptions, pictures, and how to write the name of the Doom programming language. One download has all of it.", ("posts", "community")),
    Room("site-map", "tiles", "Site map", "Every page on one page",
         "Site map of doom-lang.com", "Every page of the web site of the Doom programming language: guides, reference, project and channels.", ("docs/", "knowledge")),
]
BY_ROOM = {r.name: r for r in ROOMS}

# The stones (gems.py) of the pages that the bar names.
ICONS = {"docs/": "stack", "docs/getting-started": "down", "docs/beginners-guide": "flag", "docs/short": "page", "docs/web": "web", "docs/accounts": "lock", "docs/api": "link", "docs/cookbook": "flask",
         "docs/functions": "code", "docs/errors": "stop", "docs/spec": "scales", "docs/tools": "terminal", "docs/editors": "pen", "docs/packages": "cube", "docs/running": "server", "docs/compare": "bars",
         "docs/performance": "bolt", "docs/contributing": "pen", "docs/language": "code", "docs/database": "server", "docs/contracts": "check", "docs/architecture": "chip", "docs/paper": "page", "docs/changelog": "medal", "docs/security": "shield", "docs/agents": "agent"}
# What the bar and the foot say instead of the name of a page, where that is clearer.
SAID = {"docs/": ("All docs", "Guides, recipes and reference, with a search"), "docs/getting-started": ("Install", "One command, then a program of your own"), "docs/beginners-guide": ("Your first five programs", "From splitting a bill to a board on the web"),
        "docs/short": ("The language on one page", "For people who know another one"), "docs/accounts": ("Accounts", "Second factor and lost passwords in one line"), "docs/api": ("APIs and tools for agents", "JSON of a type, OpenAPI and MCP"),
        "docs/web": ("Web programs", "Pages, forms and live updates"), "docs/compare": ("Comparison", "Twenty flaws in seven languages"), "docs/performance": ("Performance", "What the checks cost, and the limits"),
        "docs/cookbook": ("Cookbook", "Short programs to copy"), "docs/functions": ("Built-in functions", "What each one needs and returns"), "docs/errors": ("Error codes", "Each with its reason and its fix"), "docs/spec": ("Specification", "The source of truth"),
        "docs/tools": ("Commands", "check, build, test, prove, review"), "docs/editors": ("Editors", "VS Code, Neovim, Sublime Text"), "docs/packages": ("Packages", "Dependencies, signing, deployment"), "docs/running": ("Running a server", "Health, logs, proxies"),
        "docs/contributing": ("Contributing", "How to check a change")}

# The bar: a name, and either one page or columns of them. "channels" stands for the places where Doom can be
# followed, and "repositories" for what lies at GitHub.
MENUS = [
    ("language", "Language", [("Why Doom", ("features", "how-it-works", "security", "why-now")), ("Good to know", ("lexicon", "docs/compare", "speed", "questions", "audit"))]),
    ("learn", "Learn", [("First steps", ("docs/getting-started", "docs/beginners-guide", "docs/short")), ("Build something", ("docs/web", "docs/accounts", "docs/api", "docs/cookbook"))]),
    ("docs", "Docs", [("Look it up", ("docs/", "docs/functions", "docs/errors", "docs/spec")), ("Work with it", ("docs/tools", "docs/editors", "docs/packages", "docs/running"))]),
    ("agents", "Agents", "agents"),
    ("community", "Community", [("Project", ("new", "roadmap", "community", "posts", "knowledge", "press")), ("On GitHub", "repositories"), ("Follow", "channels")]),
]
COLUMNS = [
    ("Language", ("features", "how-it-works", "security", "why-now", "lexicon", "docs/compare", "speed")),
    ("Learn", ("docs/getting-started", "docs/beginners-guide", "docs/short", "docs/web", "docs/cookbook", "agents", "audit")),
    ("Docs", ("docs/", "docs/functions", "docs/errors", "docs/spec", "docs/tools", "docs/editors")),
    ("Project", ("new", "roadmap", "questions", "community", "posts", "knowledge", "press", "site-map")),
    ("On GitHub", "repositories"),
    ("Follow", "channels"),
]

def called(place):
    """The short name and the line of a page, by its address from the root of the site."""
    if place in SAID: return SAID[place]
    page = BY_ROOM[place] if place in BY_ROOM else BY_NAME[place.removeprefix("docs/")]
    return page.short, page.line
