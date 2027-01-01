# ui

Web pages for programs in Doom: navigation, tables, forms, dialogs, charts. No script, no permission, no files to load.

```
doom add ui
```

```
import ui

fn home(req: Request) -> Html {
    let rows = [ui.row([ui.say("Ann Lee"), ui.say(ui.money(1250, "€"))])]
    let table = ui.table(ui.head([ui.col("Customer"), ui.num("Total")]), rows)
    return ui.view(ui.site("Tea shop") with { theme: ui.Theme.Dark }, "Orders", [table])
}
```

[The guide](../../docs/ui.md) has every function with its code.

## The files

| File | Holds |
| --- | --- |
| `ui.doom` | whole pages and charts. It passes on the next two, so a program imports only `ui` |
| `ui_part.doom` | texts, moments, cards, notices, buttons, windows and tables |
| `ui_form.doom` | fields, forms, and the check of what comes back |
| `ui_chart.doom` | how charts are drawn from numbers |
| `ui_text.doom` | numbers, amounts, dates and initials as text |
| `ui_style.doom` | the style: colours in `colours()`, `theme()` and `accent()`, and one function for each concern |
| `gallery/` | a small tea shop that shows every part in every look, and the tests |
| `Doomfile` | the package of the gallery. It pins the library as any other program would |

`doom` carries the first six, so `doom add ui` needs no folder and no network.

## Changing it

```
cd library/ui
doom fmt *.doom gallery/*.doom
doom build -o gallery.doomed        # error B015 names the new digest: write it into the Doomfile
doom test
doom run gallery.doomed             # http://localhost:9480
```

- A part that takes text gets a line in one of the first tests of `gallery/ui_test.doom`. They try it with any text.
- A colour stands in `ui_style.doom` once, with its light and its dark value. Text needs a contrast of 4.5 on `--ground`, `--panel` and
  `--wash`.
- The style of a page with the usual look stays below 12 KB.
- `charts()` puts numbers into classes, digit by digit, because no value may stand in a style.
- Every part works with the keyboard and without a script. What opens has an id from the program, and the other ids come from it: `form-name`,
  `form-name-error`, `invite-title`.
