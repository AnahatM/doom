# The web site

`build.py` makes https://doom-lang.com out of this folder and the guides in `docs/`, and `serve.py` shows it as the host does.
[CONTRIBUTING.md](../CONTRIBUTING.md#the-web-site) has the commands. This page is for whoever changes how it looks or adds to it.

## Where things are

| Path | What it is |
| --- | --- |
| `pages.py` | Every page, and where the bar and the foot name it. Search, maps, `sitemap.xml` and `llms.txt` follow from it |
| `common.py` | Channels, repositories, author: one list each, used everywhere |
| `index.html`, `landing.py`, `examples.py` | The landing page. Its programs are built and run while the site is built |
| `docs.html`, `guide.html`, `docs.py`, `reference.py` | The documentation |
| `rooms/`, `rooms.py`, `features.py`, `pictures.py`, `tools.py`, `press.py`, `graph.py` | All other pages |
| `shell.py`, `bar.html`, `footer.html`, `head.html` | What is around every page |
| `art.py`, `art.js`, `art/` | The picture at the top of each page outside of the documentation |
| `scenes.py`, `scene.js`, `glass.js`, `plates.js` | The diagrams of glass: as HTML, what moves them, the renderer, and a plain one for computers without a graphics card |
| `checks.py`, `checks.json` | The sixteen checks of doom-audit, taken from its repository |
| `graph.js`, `stars.js` | The map of the knowledge: where everything stands, and what draws it |
| `css/` | The look. `tokens.css` has every value |
| `gems.py`, `icons.py` | The stones for pages, and the lines for controls |
| `style_check.py`, `look.mjs` | Two checks: values outside of `tokens.css`, and faults that can be measured in a browser |

## The look

**One file has all values.** A colour, a size, a time or a layer stands in `css/tokens.css` and nowhere else, and the build stops if
one does. Scripts read the same names through `tokens.js`. The colours of the brand come from `docs/assets/draw.py`, which also draws
the logo and the charts.

- **Colour** goes by role: a ground (`--ground-deep`, `--ground`, `--ground-lift`, `--ground-raised`), a strength of words (`--ink`,
  `--text`, `--text-soft`, `--text-quiet`) and one accent. Each has its value for day and night in one line, with `light-dark()`. A
  part that is always dark or light gets `.always-dark` or `.always-light`, and needs no rules of its own. **The ink belongs to the
  ground:** `.on-lime` sets all inks for what stands on it, so no part needs to know that it is there.
- **Type** has nine sizes, from `--size-label` to `--size-hero`, four weights and two widths. `--size-text` is for everything that is
  read, `--size-small` for what stands beside it, and `--size-label` for labels. Nothing is smaller, apart from code.
- **Green** is the one colour, from almost black to lime. Colours with a meaning (`--untrusted`, `--refused` and so on) are small marks.
- **Space** is one scale, `--space-1` to `--space-8`. Four numbers say how airy it is: `--within` a group, `--inner` of a card, `--between`
  groups and `--apart` for sections. Change those, and not single places. `--cards` is from one card to the next.
- **The grid** has one edge. Headings and texts of all sections begin at `--edge`, and no text is wider than `--width-page`.
- **Glass, heat and water** are drawn by scripts: `glass.js`, `light.js`, `blade.js`, `relic.js`, `heat.js`, `runes.js`, `ascii.js`. Each stops when
  it is out of view and stands still for people who ask for less motion.

## The parts

| Part | Use |
| --- | --- |
| `.button`, `.button.deep`, `.button.small` | The one thing to do, the other thing, and a small one inside of a part |
| `.chip` | Something that searches or filters with others |
| `.code` | Programs and answers: an optional `figcaption`, a `pre`, and the copy button, which has its own column |
| `.command` | One command with its copy button |
| `.tabs`, `.tabs.plain` | One choice out of a few: a track with a piece of glass that slides to what was chosen, or words with a line below. `role="tablist"` for panels, `role="group"` for a filter |
| `.section` with `.section-head` | A heading, one sentence, one link, and below it what shows it. `.railed` has them at the left, `.close` stands closer |
| `.mosaic` with `.tile` | Many different things, each with its own diagram (`scenes.py`). Tiles have different sizes |
| `.trip-of`, `.orbit` | Something that goes around: a drawing that moves, and beside it what happens at each step |
| `.deck` with `.turns` | Before and after: one on each side of a card |
| `.talk` with `.bubble`, `.vast` | What two say to each other, and one large number with what it means |
| `.glass`, `.on-light`, `.is-untrusted` ... `.is-sealed` | A pane of glass, grounds for it, and the colours with a meaning |
| `.topic` | A heading on the left, and its text on the right |
| `{{masthead}}` | The head of a page, on vivid green or on lime (`LIME` in `art.py`), with its picture |
| `.card` in `.cards` | Something to open or take. Nothing else is a card |
| `.pairs`, `.rows`, `.ways`, `.table` | Names with their meaning, points, lines that lead somewhere, a table |
| `.numbers`, `.race`, `.waffle`, `.ledger` | Figures |
| `.calm` | Words on something that moves: it blurs and dims what is behind them, with a soft edge |
| `data-cells`, `data-runes` | A field of heat behind a section, or an inscription. Frames of runes are for the landing page, a single line of them for titles of the documentation |

No page has the same shape of section twice in a row. What a section holds decides it: rows with lines are for what somebody looks up.

## A diagram of glass

It is HTML: an element with `data-glass="station"` (or `block`, `plate`, `sheet`, `hex`, `prism`) gets a body of glass as large as itself, and its
words stay words. `data-sign` is what burns inside of it, `data-tone` a colour with a meaning, `data-ways="save>check check>test"` the
fibres between the parts. An element with `data-scene` around all of it plays once when it is seen. What does more than that makes its
own `Scene`, as in `flow.js`, `loop.js` and `stage.js`. Until the script has come the parts are panes, so write it so that it can be read like that.

## The picture at the top of a page

It has a side of its own. Glass begins at 62 hundredths of the width, words end 32 pixels before it, and where there is no room for both
beside each other the picture stands below the words. Nothing lies behind text. `art.py` says which files a picture has: one across, one
for narrow screens, and both again for the light theme unless the page is on lime.

## A new page

1. Add a `Room` to `ROOMS` in `pages.py`, with a stone of `gems.py`, and its name to `MENUS` or `COLUMNS`.
2. Write `rooms/<name>.html`, beginning with `{{masthead}}`, and put its picture into `art/<name>` and its words into `art/art.json`. What can be counted or run belongs into `rooms.py`, so that it stays true.
3. Build it. The build finds links that lead nowhere, pages without exactly one title, and values outside of `tokens.css`.
4. Look at it in both themes, on a phone and on a wide screen, and run `look.mjs`. It also takes the words off the page and measures how
   well each can be read on what is really drawn behind it. `SITE_OUT=<folder>` builds and serves a second copy, to try something out.

A new guide is one more `Page` in `GROUPS`. A film or a post that is public is one more entry in `posts.json`.
