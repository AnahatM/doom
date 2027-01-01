# Pages with `ui`

After this page you can make a site with navigation, tables, forms that check what comes back, and charts. `ui` is a library for whole web pages: it
is written in Doom, asks for no permission, and needs no script of its own, no build step and no HTML by hand.

```
$ doom add ui
added vendor/ui  modules: ui, ui_chart, ui_form, ui_part, ui_style, ui_text
it asks for: none
it may use:  none
To use it, write: import ui
```

It comes with `doom` itself, so nothing is fetched. The six files are copied into your package and pinned, like
[every dependency](packages.md#using-a-module-that-somebody-else-wrote).

## A whole program

```
module shop
import ui
needs db, http.serve("8080")

route GET "/" public => orders
route GET "/new" public => ask
route POST "/new" public => add

struct Order { name: Str, cents: Int, at: Int }

fn site(here: Str) -> ui.Site {
    return ui.site("Tea shop") with { here: here, nav: [ui.to("/", "Orders"), ui.to("/new", "New order")] }
}

fn orders(req: Request) -> Html {
    let found = db.query[Order]("SELECT name, cents, at FROM orders ORDER BY at DESC")
    let rows = [ui.row([ui.say(o.name), ui.say(ui.money(o.cents, "€")), ui.time(o.at)]) for o in found]
    let head = ui.head([ui.col("Customer"), ui.num("Total"), ui.col("Ordered")])
    return ui.view(site("/"), "Orders", [ui.table(head, rows)])
}

fn order() -> ui.Form {
    return ui.form("/new", "Place the order", [
        ui.field("name", "Name") with { most: 80 },
        ui.field("total", "Total") with { kind: ui.Kind.Money, least: 100, most: 100000, hint: "In euros." }
    ])
}

fn form_page(form: ui.Form) -> Html { return ui.view(site("/new"), "New order", [ui.show(form)]) }

fn ask(req: Request) -> Html { return form_page(order()) }

fn add(req: Request) -> Answer {
    let form = ui.filled(order(), req.form)
    if !form.ok { return page(form_page(form)) }
    let name = ui.value(form, "name")
    let cents = ui.number_of(form, "total")
    let now = time.now()
    db.exec("INSERT INTO orders (name, cents, at) VALUES ({name}, {cents}, {now})")
    return redirect("/")
}

fn main() { db.exec("CREATE TABLE IF NOT EXISTS orders (name TEXT, cents INTEGER, at INTEGER)") }
```

The list of fields stands there once. It draws the form, checks what comes back, and shows it again with an error at each field that
does not fit.

## Without a reload

Write `live` on the routes, and nothing else changes:

```
route GET "/" public live => orders
route GET "/new" public live => ask
route POST "/new" public live => add
```

Doom then sends one small script of its own, and [the page changes in place](web.md#pages-that-change-without-a-reload): sorting, the pages of a table and
filters keep the scroll place, a form in a dialog shows its errors there and closes when all is well, and toasts are read out. `live "10s"` on the GET route keeps
a table fresh. All parts of `ui` have the ids for it. For lists that change, name the rows and cards: `ui.row_at("order-{o.id}", cells)` and
`ui.card_at("order-{o.id}", title, body)`. Two tables on one page need `ui.head([...]) with { id: "..." }`.

## Two habits

- **What a part needs is a parameter**, always in this order: how it looks, its id or address, its text, its content.
  `ui.go(ui.Look.Main, "/new", "New order")`.
- **What may be left out is a field of a struct** that already has a sensible value. A function makes the struct, and `with` changes it:
  `ui.field("email", "Email") with { kind: ui.Kind.Email, required: false }`.

Content is always a `List[Html]`, so a list that you make from data fits everywhere. Your own HTML fits too: `html(...)` in the same list.

Whatever text goes in, it stays text. No function takes markup as a `Str`, and there is no way to say that a text is safe.

## The page

`ui.view(site, title, body)` is a whole page. The site is what all your pages share, so write one function for it:

| Field of `ui.site(name)` | Holds | At first |
| --- | --- | --- |
| `nav`, `here` | links `ui.to(address, text)`, and the address of this page | none |
| `user`, `account` | who is signed in, and where their name leads, such as `/login/account`. Shows the name and a button to sign out | `""` |
| `description` | a sentence for search engines and previews of a link | `""` |
| `layout` | `ui.Layout.Top` or `ui.Layout.Side` | `Top` |
| `theme` | `ui.Theme.Auto`, `Light`, `Dark` or `Doom`. `Auto` follows the computer of the visitor | `Auto` |
| `accent` | `ui.Accent.Own`, `Blue`, `Teal`, `Violet`, `Rust`, `Rose` or `Ink` | `Own` |
| `face` | the type of headings and large numbers: `ui.Face.Plain`, `Serif`, `Mono` or `Round`. The computer of the visitor has them, no font is loaded | `Plain` |
| `tight`, `soft` | less space, and round corners | `false` |
| `lead`, `actions`, `path` | a sentence below the title, buttons beside it, and the pages above this one | none |
| `toast`, `once` | a message that goes away after eight seconds, and the name in the address that it is for | `""`, `"done"` |
| `foot`, `head`, `home`, `lang`, `words` | the last line, tags for `<head>`, the address of the name, the language, and the words of the library | |

```
fn done(site: ui.Site, query: Map[Str]) -> ui.Site {
    // The address says what happened, and the program says it in words. Never show a text from the address.
    let text = if (query["done"] ?? "") == "saved" { "The order is saved." } else { "" }
    return site with { toast: text }
}
```

A live page takes `done` out of the address when it has shown the toast, so a reload does not show it again. Without `live` it does, so choose words that are
still true then: "The order is saved." and not "Saving...".

Your own style goes into `head` too, `html("<style>...</style>")` with `{{` for a brace. The colours have names, so `:root{{--ground:#f6f2e9}}` is
another ground everywhere: `--ground`, `--panel`, `--wash`, `--ink`, `--quiet`, `--line`, `--edge`, `--a` for the accent and `--on` for text on it. Text needs a
contrast of 4.5 to 1 to its ground, and that is then up to you. Begin your own classes with the name of your program, `shop-shelf`: `ui` has short ones such
as `row`, `card` and `stack`. More tags for previews go into `head`: `head: [html("<meta property=\"og:image\" content=\"{picture}\">")]`.

- `ui.door(site, title, form)` is a page for one thing only. It fits all pages of the [accounts that Doom keeps](accounts.md), also the
  picture to scan, the recovery codes and the list of sessions:
  `fn frame(title: Str, form: Html) -> Html { return ui.door(site(""), title, form) }`. For a log-in with a table of your own it is
  `fn sign_in(form: Html) -> Html { return ui.door(site(""), "Sign in", form) }`.
- `ui.problem(site, title, text)` says what went wrong and leads home: `not_found(ui.problem(site(""), "Not found", "There is no such order."))`.
- `ui.empty(title, text, actions)` stands where nothing is yet.

## Parts

Texts:

```
ui.p("A paragraph."),
ui.typed("What somebody typed,\nwith its line ends."),
ui.quiet("What matters less."),
ui.say("Text without a tag, for a cell or a list."),
ui.strong("Important"),
ui.code("doom add ui"),
ui.code_block("doom build\ndoom run app.doomed"),
ui.link("/orders", "All orders")
```

For an address with a value in it write `ui.link(text.url("/orders/{o.number}"), "Order")`. The value stays one part of it, whatever it holds.

Order on the page:

```
ui.section("This month", [ui.p("A heading of its own.")]),
ui.heading("Orders", [ui.go(ui.Look.Main, "/new", "New order")]),
ui.card("Stock", [ui.p("38 kg")]),
ui.stack([ui.p("One below"), ui.p("the other.")]),
ui.grid(3, [ui.stat("To pack", "5", "since this morning"), ui.stat("Sent", "12", ""), ui.stat("Returned", "0", "")]),
ui.split([ui.p("Twice as wide")], [ui.p("as this")]),
ui.actions([ui.go(ui.Look.Second, "/", "Back"), ui.badge(ui.Tone.Good, "paid")])
```

`ui.grid(3, ...)` has at most three columns and fewer on a telephone. `ui.grid(9, ...)` does not compile.

What something is:

```
ui.facts([ui.fact("Customer", ui.say("Ann Lee")), ui.fact("Total", ui.strong(ui.money(123450, "€")))]),
ui.badge(ui.Tone.Warn, "waiting"),
ui.notice(ui.Tone.Bad, "Not sent", [ui.p("The address does not exist.")]),
ui.steps(["Order", "Payment", "Done"], 1),
ui.progress("Packed", 37, 50),
ui.person("Ann Lee"),
ui.avatar("Ann Lee"),
ui.time(1798639500000),
ui.ago(1798639200000, 1798639500000),
ui.spark("Sold each week, from 3 to 9", [3, 4, 2, 5, 6, 9])
```

The tones are `Plain`, `Accent`, `Good`, `Warn` and `Bad`. `ui.count(1234)`, `ui.money(cents, "€")`, `ui.day(ms)` and `ui.iso_day(ms)` give a
`Str`, for a place in the middle of a text.

## Buttons and what they open

```
ui.go(ui.Look.Main, "/new", "New order"),
ui.post(ui.Look.Second, "/orders/2048/pay", "Mark as paid"),
ui.confirm(ui.Look.Danger, "delete", "/orders/2048/delete", "Delete", "Delete this order?", "It cannot be brought back."),
ui.menu("more", "Actions", [ui.link("/export", "Export"), ui.post(ui.Look.Danger, "/clear", "Clear")]),
ui.dialog(ui.Look.Second, "invite", "Invite", "Invite somebody", [ui.p("They get a link."), ui.close("invite", "Not now")]),
ui.tip("slow", "surface mail", "By road and ship, four to nine days."),
ui.more("What does sending cost?", [ui.p("€4.90.")])
```

The looks are `Main`, `Second`, `Calm` and `Danger`. `ui.go` is a link, and `ui.post` sends a form of its own, for a `POST` route. The first
text of a menu, dialog, tip or question is its id. Give each one on a page another id: in a table, `"menu-{o.id}"`.

The browser opens all of these by itself, also with the keyboard, and Escape closes them. In browsers from
before the end of 2025 a dialog lets the keyboard leave it.

Tabs are links to pages, or all on one page:

```
ui.tabs([ui.to("/orders", "Orders"), ui.to("/customers", "Customers") with { note: "12" }], "/orders"),
ui.panels("order", "Order 2048", [ui.panel("Contents", [ui.p("Two tins.")]), ui.panel("Delivery", [ui.p("By post.")])])
```

## Tables

```
ui.table(ui.head([ui.col("Name"), ui.num("Total")]), [ui.row([ui.say("Ann"), ui.say("€12.00")])]),
ui.table(
    ui.head([
        ui.col("Name") with { sort: "name" },
        ui.num("Total") with { sort: "total" },
        ui.col("Ordered") with { phone: false }
    ]) with {
        title: "Orders",
        by: "/orders?sort=",
        sorted: "-total",
        empty: "No order fits. Try a shorter name.",
        foot: [ui.row([ui.say("All"), ui.say("€12.00"), ui.say("")])]
    },
    []
),
ui.pages("/orders?page=", 3, 12)
```

- `ui.num` aligns a column to the right. `phone: false` leaves a column out on a telephone. A table has at most eight columns.
- A column with `sort` has a link in its head: `by` and then the name of the order, with `-` in front for the other direction. `sorted` says what
  the rows have now. Compare the name with those that you know and write `ORDER BY` for each: SQL takes no name of a column from a visitor.
- A thousand rows of four columns take about 5 milliseconds. For more, use `LIMIT`, `OFFSET` and `ui.pages`.

## Forms

```
ui.field("name", "Name") with { most: 80, fill: "name" },
ui.field("email", "Email") with { kind: ui.Kind.Email, hint: "For the receipt.", required: false },
ui.area("note", "Note"),
ui.number("grams", "Grams", 50, 2000),
ui.field("limit", "Pay at most") with { kind: ui.Kind.Money, least: 100, most: 50000, example: "25.00" },
ui.field("day", "Deliver on") with { kind: ui.Kind.Date, value: ui.iso_day(1798639500000) },
ui.choice("tea", "Tea", [ui.option("assam", "Assam"), ui.option("oolong", "Oolong")]),
ui.choice("cut", "Cut", [ui.option("whole", "Whole leaves"), ui.option("fine", "Fine")]) with { kind: ui.Kind.Radios, value: "whole" },
ui.check("gift", "Wrap it as a gift"),
ui.hidden("step", "2"),
ui.file_field("photo", "Photo", "image/*")
```

The kinds are `Text`, `Long`, `Email`, `Phone`, `Web`, `Password`, `Search`, `Number`, `Money`, `Date`, `Time`, `Choice`, `Radios`, `Check`, `File` and
`Hidden`. A field has to be filled in unless you write `required: false`. `least` and `most` are the limits of a number, of an amount in cents, or
of the length of a text. `half: true` puts two fields side by side.

| Function | Gives |
| --- | --- |
| `ui.form(address, button, fields)` | the form. With `back: "/orders"` it has a link to leave it |
| `ui.show(form)` | its page part |
| `ui.filled(form, req.form)` | the form with what was sent, checked against the fields. `form.ok` says whether all is well |
| `ui.value(form, "name")` | what was sent, without spaces around it |
| `ui.number_of(form, "grams")` | the number, the amount in cents, or the day in milliseconds |
| `ui.wrong(form, "name", "This name is taken.")` | the form with one more error. The name `""` is for the form as a whole |

What the browser checks is a kindness, and `ui.filled` is what counts. It refuses a choice that was not offered, a text that is too long and a
number outside of its limits, and it leaves out fields that nobody asked for.

- A password is not trimmed and never shown again. It is a secret, so nothing here looks at its length: write `least: 15` for the browser, and
  `password.hash` refuses a shorter one.
- Several forms may stand on one page, also one in each row of a table. Each has an id of its own, made from its address, its button and its hidden
  fields, so put the record into one of them: `text.url("/orders/{o.id}")` or `ui.hidden("id", str(o.id))`. `with { id: "order" }` gives another one.
- A form with a `File` field is sent as `multipart/form-data`, and its route says [`upload`](web.md#uploads). The files come as a parameter of their own, so look
  at them there, and report what is wrong with `ui.wrong`. `library/ui/gallery/pictures.doom` does all of it.

**Choices from an enum.** `all` lists the variants, `name` writes one, and `parse` reads it again:

```
module moods
import ui

enum Mood { Happy, Tired }

fn text_of(mood: Mood) -> Str {
    return match mood { Happy => "Very happy", Tired => "A little tired" }
}

fn moods() -> ui.Field {
    return ui.choice("mood", "Mood", [ui.option(Mood.name(m), text_of(m)) for m in Mood.all()])
}

fn main() { respond(ui.show(ui.form("/", "Save", [moods()]))) }
```

**A search over a table** is a form too. It asks with `GET`, stands in one row, and nothing in it is required:

```
fn filter(query: Map[Str]) -> ui.Form {
    let fields = [ui.field("q", "Customer") with { kind: ui.Kind.Search }]
    return ui.filled(ui.search("/orders", "Filter", fields), query) with { back: "/orders", typing: true }
}
```

With `typing: true` a live page asks when somebody stops typing for a moment, and the button is there for everybody else.

## Charts

```
ui.columns("Sold each month", ui.Measure.Money("€"), [ui.point("Jan", 310000), ui.point("Feb", 284500)]),
ui.lines("Orders", ui.Measure.Plain, ["Web", "Shop"], [ui.points("Mon", [31, 12]), ui.points("Tue", [28, 17])]),
ui.filled_line("Visitors", ui.Measure.Plain, [ui.point("Mon", 310), ui.point("Tue", 284)]),
ui.bars("In stock", ui.Measure.Of("g"), [ui.point("Assam", 11800), ui.point("Oolong", 7600)]),
ui.stacked("By country", ui.Measure.Plain, ["Post", "Courier"], [ui.points("Italy", [41, 12]), ui.points("Japan", [6, 9])]),
ui.donut("What people drink", ui.Measure.Of("g"), [ui.point("Assam", 11800), ui.point("Oolong", 7600)]),
ui.heat("When people order", ui.Measure.Plain, ["Morning", "Evening"], [ui.points("Mon", [3, 9]), ui.points("Tue", [5, 2])])
```

A chart is not Html yet. `ui.charts(2, [...])` puts charts on a page, two in a row, and brings the style that they need:

```
fn board(sold: List[Int], days: List[Str]) -> Html {
    let points = [ui.point(days[i], sold[i]) for i in list.range(0, len(days))]
    return ui.charts(2, [ui.columns("Sold", ui.Measure.Money("€"), points), ui.bars("The same", ui.Measure.Money("€"), points)])
}
```

- `ui.point(label, number)` has one number, and `ui.points(label, numbers)` one for each name of the chart.
- The measure says what the numbers are: `Plain`, cents of a currency with `Money("€")`, or so many of a unit with `Of("g")`.
- Use `columns` or `lines` for time, `bars` for things, `stacked` and `donut` for parts of a whole. Lines go below zero; bars do not.
- There are six colours that everybody can tell apart. More than six series are hard to read, and a donut makes its last parts one.
- Every chart can be read without seeing it: the numbers are in a table, which opens below the drawing.

## What it promises

| | |
| --- | --- |
| Size | The style has about 12 KB, and charts bring 5 KB more. A page holds only what its look needs. No files, no fonts, and only on live pages a script of less than 10 KB, which is part of Doom |
| Speed | A page costs about 2,000 units of [fuel](performance.md#limits), a row of a table 25 for each cell and what its content costs |
| Contrast | At least 4.5 to 1 for text and 3 to 1 for borders of fields, in every theme with every accent |
| Reach | Keyboard, screen readers, paper, 320 pixels, reduced motion and forced colours |
| Permissions | None. No module of it has a `needs` |

## Other languages

The library writes a few words itself. All of them are in one struct, so write one function for it:

```
module worte
import ui

fn words() -> ui.Words {
    return ui.words() with {
        sign_out: "Abmelden",
        cancel: "Abbrechen",
        previous: "Zurück",
        next: "Weiter",
        months: "Jan. Feb. März Apr. Mai Juni Juli Aug. Sep. Okt. Nov. Dez.",
        minutes: "vor #1 Minuten"
    }
}

fn main() {
    let site = ui.site("Laden") with { lang: "de", words: words() }
    let parts = [ui.p(ui.day_in(words(), 1798639500000)), ui.pages_in(words(), "/?page=", 2, 9)]
    respond(ui.view(site, "Bestellungen", parts))
}
```

`site` and `form` have a field `words`. The functions that write words have a twin that ends in `_in` and takes them first: `day_in`, `time_in`, `ago_in`,
`pages_in`, `dialog_in`, `confirm_in` and `charts_in`.

## The gallery

[`library/ui/gallery`](../library/ui/gallery) shows every part in every look, and has the tests:

```
cd library/ui
doom test
doom build -o gallery.doomed
doom run gallery.doomed
```
