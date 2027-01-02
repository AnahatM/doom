// Looks for faults of the layout that can be measured, on every page, in both themes, at every width that matters.
//
//   python3 site/build.py && python3 site/serve.py --port 9100       in one terminal
//   node <here>/site/look.mjs [--port 9100] [--engine webkit] [--pages ,docs/,security] [--widths 390,1440] [--themes dark]
//        [--ink 390,1440]   the widths at which the contrast of all words is measured
//                                                                    in another, from a folder with playwright-core
//
// It says nothing where nothing is wrong. Every finding has the page, the width, what is wrong and where. Below 1,000 px it
// behaves like a phone or a tablet: touch, and targets that a thumb can hit.
import { existsSync, readdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const engines = createRequire(join(process.cwd(), 'x.js'))('playwright-core');
const option = (name, otherwise) => { const at = process.argv.indexOf(`--${name}`); return at < 0 ? otherwise : process.argv[at + 1]; };
const out = fileURLToPath(new URL('./out/', import.meta.url));
const found = (folder) => readdirSync(out + folder).filter((n) => n.endsWith('.html')).map((n) => folder + (n === 'index.html' ? '' : n.slice(0, -5)));
const pages = option('pages')?.split(',') ?? [...found(''), ...found('docs/')];
const widths = option('widths', '320,360,390,430,600,768,834,1024,1180,1280,1366,1440,1680,1920').split(',').map(Number);
const themes = option('themes', 'dark,light').split(',');
const address = `http://127.0.0.1:${option('port', '9100')}/`;

/** Runs in the page. Returns a line for each fault. */
function measure(touch) {
  const faults = [];
  const say = (what, element, more = '') => faults.push(`${what}: ${name(element)}${more && ` ${more}`}`);
  const name = (element) => `${element.tagName.toLowerCase()}${element.id ? `#${element.id}` : ''}${typeof element.className === 'string' && element.className ? `.${element.className.trim().split(/\s+/).join('.')}` : ''} "${(element.textContent ?? '').trim().replace(/\s+/g, ' ').slice(0, 40)}"`;
  const seen = (element) => element.checkVisibility({ opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true }) && !element.closest('[aria-hidden=true], .hide, .skip, [hidden]');
  const round = Math.round;
  const main = document.querySelector('main');

  // 1. Nothing sticks out of the page.
  const wide = document.documentElement.clientWidth;
  if (document.documentElement.scrollWidth > wide) {
    for (const element of document.querySelectorAll('body *')) {
      const box = element.getBoundingClientRect();
      if (box.right > wide + 1 && box.width && !element.closest('svg, canvas, .sheet pre, .code pre')) { say('sticks out', element, `by ${round(box.right - wide)}`); break; }
    }
  }

  // And no part of a diagram sticks out of the pane that it stands in.
  for (const part of document.querySelectorAll('main [data-glass]')) {
    const frame = part.parentElement.closest('.glass, .pane, .section, section');
    if (!frame || !seen(part)) continue;
    const [inner, outer] = [part.getBoundingClientRect(), frame.getBoundingClientRect()];
    if (inner.right > outer.right - 2 || inner.left < outer.left + 2 || inner.bottom > outer.bottom - 2) say('sticks out of its frame', part, `by ${round(Math.max(inner.right - outer.right, outer.left - inner.left, inner.bottom - outer.bottom))}`);
  }

  // The lines of text as they stand there, each with its element.
  const lines = [];
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const element = node.parentElement;
    if (!node.data.trim() || element.closest('script, style, noscript, svg, textarea, .tide, #carved, template') || !seen(element)) continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    // What has scrolled out of its frame is not there.
    let frame = null;
    for (let e = element; e && !frame; e = e.parentElement) if (/auto|scroll|hidden/.test(getComputedStyle(e).overflowX)) frame = e.getBoundingClientRect();
    for (const r of range.getClientRects()) {
      const box = frame ? { left: Math.max(r.left, frame.left), right: Math.min(r.right, frame.right), top: Math.max(r.top, frame.top), bottom: Math.min(r.bottom, frame.bottom) } : r;
      if (box.right - box.left > 1 && box.bottom - box.top > 1) lines.push({ element, box });
    }
  }

  // 2. A button keeps its distance from text that is not its own.
  const controls = [...document.querySelectorAll('button, .button, input:not([type=radio]):not([type=checkbox])')].filter(seen);
  for (const control of controls) {
    const box = control.getBoundingClientRect();
    if (!box.width || getComputedStyle(control).position === 'fixed' || control.closest('.bar, .contents')) continue;
    for (const line of lines) {
      if (control.contains(line.element) || line.element.closest('.bar') || line.element.closest('label')?.contains(control)) continue;
      const [x, y] = [Math.max(line.box.left - box.right, box.left - line.box.right), Math.max(line.box.top - box.bottom, box.top - line.box.bottom)];
      if (x < 8 && y < 0 || x < 0 && y < 3) { say('too close to a button', line.element, `and ${name(control)}, ${round(x)} x ${round(y)}`); break; }
    }
  }

  // 3. Nothing is cut off without a sign that it goes on.
  for (const element of document.querySelectorAll('main *, .foot *, .contents, nav *')) {
    if (!seen(element) || element.matches('legend, textarea, .tide, canvas, svg, svg *, .paper, .paper *, .found')) continue;
    const style = getComputedStyle(element);
    const cut = element.scrollWidth - element.clientWidth;
    if (cut > 5 && /auto|scroll|hidden|clip/.test(style.overflowX) && element.clientWidth && !element.classList.contains('goes-on') && !element.matches('.section, .top, .masthead, .start, .foot, .lead, .globe, .plate, .steps span, [class*=" goes-on"]') && style.textOverflow !== 'ellipsis' && style.display !== 'inline') say('cut off', element, `by ${cut}`);
  }

  // 4. What stands in one row has one height.
  for (const row of document.querySelectorAll('.tabs, .buttons, .kinds, .tries, .tools, .command, .filter fieldset div, .legend')) {
    const parts = [...row.children].filter((e) => seen(e) && e.matches('button, .button:not(.hub), .chip, input')).map((e) => [e, e.getBoundingClientRect()]);
    for (let i = 1; i < parts.length; i++) if (Math.abs(parts[i][1].top - parts[i - 1][1].top) < 12 && Math.abs(parts[i][1].height - parts[i - 1][1].height) > 1) say('not as high as the one beside it', parts[i][0], `${round(parts[i][1].height)} and ${round(parts[i - 1][1].height)}`);
  }

  // 5. All headings of the large parts begin at one edge, and the room on the left is the one on the right.
  if (!document.querySelector('.shelf')) {
    const edge = parseFloat(getComputedStyle(document.querySelector('.bar')).paddingLeft);
    for (const head of document.querySelectorAll('.section-head h2, .topic > h2, .masthead h1, .start h2, .oath p')) if (seen(head) && Math.abs(head.getBoundingClientRect().left - edge) > 1) say('not at the edge', head, `${round(head.getBoundingClientRect().left)} and not ${round(edge)}`);
    for (const part of document.querySelectorAll('.section, .topic, .masthead, .foot')) { const s = getComputedStyle(part); if (Math.abs(parseFloat(s.paddingLeft) - parseFloat(s.paddingRight)) > 1) say('more room on one side', part, `${s.paddingLeft} and ${s.paddingRight}`); }
  }

  // 6. A link in a text looks like one.
  for (const link of document.querySelectorAll(':is(p, dd, li, td) a')) {
    if (!seen(link) || link.closest('nav, .card, .ways, .places, .set, .codes, .pictures, .scrolls h3, .tile h3, .lineage, .site-map') || link.matches('.button, .anchor, .card') || !link.textContent.trim()) continue;
    const style = getComputedStyle(link);
    if (!style.textDecorationLine.includes('underline')) say('a link without a line', link);
  }

  // 7. Text is large enough, and its lines are not too long.
  const small = new Set();
  for (const { element } of lines) {
    const size = parseFloat(getComputedStyle(element).fontSize);
    const code = /Martian/.test(getComputedStyle(element).fontFamily);
    // What is read as a text, and what only names something.
    const read = element.matches('p, li, dd, td') && !element.closest('.foot, .drop, .by-whom, .contents, .here, .crumbs, small');
    if (size < (code ? 11.9 : read ? 13.9 : 12.9) && !small.has(element)) { small.add(element); say('small text', element, `${size} px`); }
  }
  for (const text of document.querySelectorAll('main :is(p, li, dd)')) {
    if (!seen(text) || text.querySelector('p, li, dd, pre, ul') || text.closest('.oath')) continue;
    const range = document.createRange();
    range.selectNodeContents(text);
    const rows = new Set([...range.getClientRects()].map((r) => round(r.bottom / 6))).size;
    const width = Math.max(0, ...[...range.getClientRects()].map((r) => r.right)) - text.getBoundingClientRect().left;
    const letters = text.textContent.trim().length;
    const long = width / (parseFloat(getComputedStyle(text).fontSize) * 0.475);
    if (rows > 2 && letters > 160 && long > 84) say('long lines', text, `about ${round(long)} letters`);
  }

  // Words that have no room: a few letters in each line.
  for (const text of document.querySelectorAll('main :is(b, span, p, h2, h3, li, code, samp, pre), .foot :is(a, p)')) {
    const says = text.textContent.trim();
    if (says.length < 8 || text.querySelector('b, span, p, h2, h3, li, code, a + a') || text.matches('td *, th *') || !seen(text)) continue;
    const range = document.createRange();
    range.selectNodeContents(text);
    const boxes = [...range.getClientRects()].filter((r) => r.width > 1), rows = new Set(boxes.map((r) => round(r.top / 4))).size;
    if (rows > 2 && (says.length / rows < 7 || text.clientWidth && Math.max(...boxes.map((r) => r.width)) < parseFloat(getComputedStyle(text).fontSize) * 4)) say('squeezed', text, `${rows} lines`);
    else if (boxes.length && says.length > 7 && text.closest('a, li, .card') && text.scrollWidth > 0 && text.clientWidth && text.clientWidth < 24) say('squeezed', text, `${text.clientWidth} px wide`);
  }

  // 8. A heading and what follows do not touch.
  for (const head of document.querySelectorAll('main :is(h1, h2, h3)')) {
    const after = head.nextElementSibling;
    if (!after || !seen(head) || !seen(after) || !after.textContent.trim()) continue;
    const gap = after.getBoundingClientRect().top - head.getBoundingClientRect().bottom;
    if (gap >= 0 && gap < 6 && after.getBoundingClientRect().left < head.getBoundingClientRect().right && !parseFloat(getComputedStyle(after).paddingTop)) say('close to its heading', after, `${round(gap)}`);
  }

  // At the top of a page the glass begins at 62 hundredths of its picture (art.py), and the words keep away from it.
  const art = [...document.querySelectorAll('.masthead > .art')].find((e) => seen(e))?.querySelector('img').getBoundingClientRect();
  if (art && wide > 864) {
    const glass = art.right - 0.38 * Math.max(art.width, (art.height * 8) / 3);
    for (const { element, box } of lines) if (element.closest('.masthead') && box.right > glass - 32) say('too close to the glass', element, `${round(glass - box.right)}`);
    for (const control of controls) if (control.closest('.masthead') && control.getBoundingClientRect().right > glass - 32) say('too close to the glass', control, `${round(glass - control.getBoundingClientRect().right)}`);
  }

  // 9. With a thumb: large enough, and not too close to the next one. A link inside of a sentence is free.
  if (touch) {
    const sentence = (e) => e.matches('a, .plain-button') && getComputedStyle(e).display === 'inline' && e.parentElement.textContent.trim().length > e.textContent.trim().length + 2;
    const targets = [...document.querySelectorAll('a, button, input, summary, textarea')].filter((e) => seen(e) && !sentence(e) && !e.matches('.anchor, .skip'));
    for (const target of targets) {
      let box = (target.matches('input[type=radio], input[type=checkbox]') ? target.closest('label') : target).getBoundingClientRect();
      if (box.width && (box.height < 43.5 || box.width < 43.5)) say('small for a thumb', target, `${round(box.width)} x ${round(box.height)}`);
    }
  }
  return [...new Set(faults)];
}

// 10. Words can be told from their ground (WCAG AA), and the ground is what is really drawn behind them: pictures, canvases, glass
// and all. So the page is looked at twice, and the second time without its words.
const inkWidths = option('ink', '390,1240,1440').split(',').map(Number);
/** The words in the window: where, which colour, and how much contrast they need. */
function words() {
  const numbers = (text) => { const m = text.match(/(?:rgba?\(|color\(srgb )([^)]+)\)/); if (!m) return null; const p = m[1].split(/[\s,/]+/).filter(Boolean).map(Number), k = m[0].startsWith('color') ? 255 : 1; return [p[0] * k, p[1] * k, p[2] * k, p[3] ?? 1]; };
  const made = [];
  const add = (element, box, colour, text) => {
    const [x, y] = [(box.left + box.right) / 2, (box.top + box.bottom) / 2];
    if (x < 0 || y < 0 || x > innerWidth || y > innerHeight || box.right - box.left < 2) return;
    // What lies under something else is not read, nor what goes below the bar or into its shadow.
    if (!element.closest('.bar') && box.top < (document.querySelector('.bar')?.getBoundingClientRect().bottom ?? 0) + 30) return;
    const top = document.elementsFromPoint(x, y).find((e) => getComputedStyle(e).pointerEvents !== 'none');
    if (top && top !== element && !element.contains(top) && !top.contains(element)) return;
    if (!element.closest('.gates, .strip, .bar') && [...document.querySelectorAll('.gates, .strip')].some((e) => e.getBoundingClientRect().bottom + 30 > box.top && e.getBoundingClientRect().top < box.bottom)) return;
    const style = getComputedStyle(element), size = parseFloat(style.fontSize);
    let fades = colour[3];
    for (let e = element; e; e = e.parentElement) fades *= Number(getComputedStyle(e).opacity);
    if (fades < 0.05) return;
    made.push({ box: [box.left, box.top, box.right, box.bottom].map(Math.round), colour: [...colour.slice(0, 3), fades], need: size >= 24 || (size >= 18.6 && Number(style.fontWeight) >= 700) ? 3 : 4.5, name: `${element.tagName.toLowerCase()}${typeof element.className === 'string' && element.className ? `.${element.className.trim().split(/\s+/).join('.')}` : ''} in ${element.closest('section, header, nav, footer, main')?.className.split?.(' ')[0] || 'page'} "${text.trim().replace(/\s+/g, ' ').slice(0, 40)}"` });
  };
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const element = node.parentElement;
    if (!node.data.trim() || element.closest('script, style, noscript, svg, .tide, #carved, template, [aria-hidden=true], .hide, .skip') || !element.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
    const style = getComputedStyle(element), colour = numbers(style.webkitTextFillColor || style.color);
    if (!colour || !colour[3]) continue; // Words that are cut out of a gradient are looked at by eye.
    const range = document.createRange();
    range.selectNodeContents(node);
    // What goes on beyond the edge of its frame, and what fades there, is read when it is scrolled.
    const frame = element.closest('pre, .goes-on, .table')?.getBoundingClientRect(), edge = element.closest('.goes-on') ? 64 : 0;
    for (const box of range.getClientRects()) if (!frame || (box.left >= frame.left - 1 && box.right <= frame.right - edge + 1)) add(element, box, colour, node.data);
  }
  for (const field of document.querySelectorAll('input[placeholder]')) if (!field.value && field.checkVisibility()) { const b = field.getBoundingClientRect(), pad = parseFloat(getComputedStyle(field).paddingLeft), colour = numbers(getComputedStyle(field, '::placeholder').color); if (colour) add(field, { left: b.left + pad, right: b.left + pad + 60, top: b.top + b.height * 0.3, bottom: b.bottom - b.height * 0.3 }, colour, field.placeholder); }
  return made;
}
/** Takes the words away, or gives them back. A sheet made here is allowed by the rules of the page. */
function blank(on) {
  window.__blank ??= Object.assign(new CSSStyleSheet(), {});
  if (on) __blank.replaceSync('*:not(.tide, .tide *), ::placeholder { color: transparent !important; -webkit-text-fill-color: transparent !important; text-shadow: none !important; text-decoration-color: transparent !important; transition: none !important; }');
  document.adoptedStyleSheets = on ? [...document.adoptedStyleSheets, __blank] : document.adoptedStyleSheets.filter((s) => s !== __blank);
}
/** In an empty page: how much contrast the words have with the pixels of the picture. The worst tenth of them counts. */
async function weigh({ picture, list }) {
  const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${picture}`)).blob());
  const c = Object.assign(document.createElement('canvas'), { width: bitmap.width, height: bitmap.height }).getContext('2d', { willReadFrequently: true });
  c.drawImage(bitmap, 0, 0);
  const light = (r, g, b) => { const f = (v) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4); return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
  return list.flatMap(({ box, colour: [r, g, b, a], need, name }) => {
    const x = Math.max(0, box[0]), y = Math.max(0, box[1]), w = Math.min(bitmap.width, box[2]) - x, h = Math.min(bitmap.height, box[3]) - y;
    if (w < 1 || h < 1) return [];
    const data = c.getImageData(x, y, w, h).data, all = [], step = Math.max(1, Math.floor((w * h) / 600));
    for (let i = 0; i < w * h; i += step) { const [R, G, B] = [data[i * 4], data[i * 4 + 1], data[i * 4 + 2]], one = light(r * a + R * (1 - a), g * a + G * (1 - a), b * a + B * (1 - a)), two = light(R, G, B); all.push((Math.max(one, two) + 0.05) / (Math.min(one, two) + 0.05)); }
    all.sort((p, q) => p - q);
    const worst = all[Math.floor(all.length * 0.1)];
    return worst < need - 0.05 ? [`weak contrast: ${name} ${worst.toFixed(2)}`] : [];
  });
}
async function ink(page, desk) {
  const faults = new Set(), [all, step] = await page.evaluate(() => [document.documentElement.scrollHeight, innerHeight - 90]);
  for (let y = 0; y < all; y += step) {
    await page.evaluate((to) => scrollTo({ top: to, behavior: 'instant' }), y);
    await page.waitForTimeout(260);
    const list = await page.evaluate(words);
    await page.evaluate(blank, true);
    const picture = (await page.screenshot({ scale: 'css' })).toString('base64');
    await page.evaluate(blank, false);
    for (const fault of await desk.evaluate(weigh, { picture, list })) faults.add(fault);
  }
  return faults;
}

const browser = await engines[option('engine', 'chromium')].launch({ ...(process.env.BROWSER ? { executablePath: process.env.BROWSER } : {}), ...(option('engine', 'chromium') === 'chromium' ? { args: ['--ignore-gpu-blocklist', ...(process.platform === 'win32' ? ['--use-angle=d3d11'] : [])] } : {}) }); // With the graphics card, as in a window.
const counts = new Map();
const note = (page_, fault, where) => { const key = `${page_ || 'start'} | ${fault}`; if (!counts.has(key)) counts.set(key, []); counts.get(key).push(where); };
async function visit({ theme, width, page_ }) {
  const touch = width < 1000;
  const context = await browser.newContext({ viewport: { width, height: touch ? 860 : 900 }, colorScheme: theme, hasTouch: touch, reducedMotion: 'reduce', ...(touch && option('engine', 'chromium') !== 'firefox' ? { isMobile: true } : {}) });
  const page = await context.newPage();
  const where = `${theme[0]}${width}`;
  page.on('pageerror', (e) => note(page_, `error: ${e}`, where));
  page.on('console', (m) => { if (['error', 'warning'].includes(m.type()) && !(page_ === '404' && /404/.test(m.text())) && !/GPU stall|GL Driver Message|software WebGL/.test(m.text())) note(page_, `error: ${m.text().slice(0, 200)}`, where); });
  page.on('requestfailed', (r) => { if (!/ERR_ABORTED/.test(r.failure()?.errorText)) note(page_, `not loaded: ${r.url()}`, where); });
  await page.goto(address + page_);
  await page.waitForTimeout(600);
  for (const fault of await page.evaluate(measure, touch)) note(page_, fault, where);
  if (inkWidths.includes(width)) {
    const desk = await context.newPage();
    await page.bringToFront();
    for (const fault of await ink(page, desk)) note(page_, fault, where);
  }
  await context.close();
}
const work = themes.flatMap((theme) => widths.flatMap((width) => pages.map((page_) => ({ theme, width, page_ }))));
await Promise.all(Array.from({ length: Number(option('hands', '5')) }, async () => { for (let one = work.shift(); one; one = work.shift()) { await visit(one); if (work.length % 50 === 0) console.error(`${work.length} to go`); } }));
await browser.close();
for (const [fault, where] of [...counts].sort()) console.log(`${fault} [${where.length > 6 ? `${where.length} times, ${where.slice(0, 3).join(' ')} ...` : where.join(' ')}]`);
if (existsSync(out) && !counts.size) console.log(`nothing found on ${pages.length} pages`);
process.exitCode = counts.size ? 1 : 0;
