// Attacks on live pages and on `ui` in a real browser. "FINDING n" is a finding of the review that is still there, and "ok" is one
// that is gone. Needs playwright-core and Chrome:
//
//     node run.mjs <doom> <folder for the packages> [firefox|webkit <program>]
import { spawn, execFileSync } from 'node:child_process';
import { cpSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
const pw = createRequire(join(process.cwd(), 'x.js'))('playwright-core');
const [doom, folder, engine = 'chromium', program] = process.argv.slice(2), own = dirname(fileURLToPath(import.meta.url)), exe = resolve(doom);
const wait = (ms) => new Promise((done) => setTimeout(done, ms));

function build(name, files, port, ui) {
  const at = join(resolve(folder), name); rmSync(at, { recursive: true, force: true }); mkdirSync(join(at, 'src'), { recursive: true });
  writeFileSync(join(at, 'Doomfile'), `[package]\nname = "${name}"\nversion = "1.0.0"\nentry = "src/main.doom"\n\n[grants]\ndb = true\n"http.serve" = ["${port}"]\n`);
  for (const [from, to] of files) cpSync(join(own, from), join(at, 'src', to));
  if (ui) execFileSync(exe, ['add', 'ui'], { cwd: at });
  execFileSync(exe, ['build'], { cwd: at, stdio: 'ignore' });
  const server = spawn(exe, ['run', name + '.doomed', '--fuel', '900000000', '--input', 'password=correct horse battery'], { cwd: at, stdio: 'ignore' });
  process.on('exit', () => server.kill());
}
build('plain', [['a.doom', 'a.doom'], ['vis.doom', 'vis.doom']].map(([f, t]) => [f, t == 'a.doom' ? 'main.doom' : t]), 9850);
build('shop', [['shop.doom', 'main.doom']], 9851, true);
build('records', [['records.doom', 'main.doom']], 9852, true);
await wait(2500);
const browser = await pw[engine].launch(engine == 'chromium' ? { channel: 'chrome' } : { executablePath: program });
const A = 'http://localhost:9850', B = 'http://localhost:9851', C = 'http://localhost:9852';
const only = process.env.ONLY;
async function look(finding, name, work) {
  if (only && !name.includes(only)) return;
  // WebKit takes no Secure cookie from http://localhost, so nobody can sign in there.
  if (engine == 'webkit' && /person|password/.test(name)) return console.log('skipped  ', name);
  const context = await browser.newContext(), page = await context.newPage(); page.said = []; page.on('dialog', (d) => { page.said.push(d.message()); d.accept(); }); page.on('pageerror', (e) => console.log('          an error on the page:', e.message));
  let wrong; try { wrong = await work(page, context); } catch (e) { wrong = 'the test itself: ' + String(e.message).split('\n')[0]; }
  console.log(wrong ? `FINDING ${finding}` : 'ok       ', name, wrong ? '-> ' + wrong : ''); process.exitCode ||= wrong ? 1 : 0; await context.close();
}
const add = (page, at, name) => page.request.post(at + '/new', { form: { name }, headers: { origin: at } });
const shows = (page, text) => page.waitForFunction((text) => document.body.textContent.includes(text), text, { timeout: 15000 });
const signIn = async (page, name) => { await page.goto(A + '/login'); await page.fill('[name=name]', name); await page.fill('[name=password]', 'correct horse battery'); await page.click('button'); await wait(500); };

await look(1, 'a chosen radio stays with its record', async (page) => {
  await page.goto(B); await page.check('[type=radio][value=third]'); await add(page, B, 'NEWEST'); await shows(page, 'NEWEST');
  const now = await page.evaluate(() => document.querySelector('[type=radio]:checked')?.value); return now && now != 'third' && `somebody chose "third", and now "${now}" is chosen`; });
await look(1, 'typed text stays with its record', async (page) => {
  await page.goto(A + '/list'); await page.locator('li').first().locator('[name=note]').fill('for the first'); await add(page, A, 'NEWEST'); await shows(page, 'NEWEST');
  const now = await page.evaluate(() => [...document.querySelectorAll('li')].find((l) => l.querySelector('[name=note]').value)?.querySelector('[name=id]').value); return now == 'NEWEST' && `the text stands at "${now}" now`; });
await look(1, 'a button stays with its record', async (page) => {
  await page.goto(B); const button = await page.locator('button:text-is("Ship")').nth(1).elementHandle(), row = () => button.evaluate((e) => e.closest('tr')?.firstElementChild.textContent);
  const was = await row(); await add(page, B, 'NEWER YET'); await shows(page, 'NEWER YET'); const now = await row(); return now && now != was && `the button of "${was}" belongs to "${now}"`; });
await look(2, 'what one person typed is not shown to the next', async (page, context) => {
  await signIn(page, 'ann'); await page.goto(A + '/mine'); await page.fill('textarea', 'diary of ann'); const other = await context.newPage(); await other.goto(A + '/mine'); await other.click('#out button'); await wait(400); await signIn(other, 'bob');
  await page.bringToFront(); await shows(page, 'of bob'); const typed = await page.inputValue('textarea'); return typed && `the page of bob holds "${typed}"`; });
await look(3, 'the label of the second form', async (page) => { await page.goto(B + '/two'); const forms = await page.evaluate(() => [...document.querySelectorAll('form')].map((f) => f.querySelector('label').control.closest('form') == f)); return forms.includes(false) && 'it leads to the first form'; });
await look(4, 'an answer that is lost after the work was done', async (page) => {
  await page.goto(A + '/list'); await page.route('**/list', async (r) => { if (r.request().method() != 'POST') return r.continue(); await r.fetch(); await r.abort('connectionreset'); });
  await page.locator('li button').first().click(); await wait(600); return page.said.length && `"${page.said[0]}", and it was done`; });

// Everything that belongs to a record. Each of these fails if the script keeps something by its place.
const gone = (page, name) => page.request.post(C + '/gone', { form: { name }, headers: { origin: C } });
const row = (page, name) => page.locator('tr', { has: page.locator(`td:first-child:text-is("${name}")`) });
const ticks = async (page) => { const was = await page.textContent('#now'); await page.waitForFunction((was) => document.querySelector('#now').textContent != was, was, { timeout: 15000 }); };
const list = (page) => page.evaluate(() => [...document.querySelectorAll('tbody tr')].map((r) => r.cells[0].textContent));

await look(1, 'a choice in a list, one and several', async (page) => {
  await page.goto(C); await page.selectOption('[name=one]', 'two'); await page.selectOption('[name=some]', ['one', 'three']); await add(page, C, 'four'); await shows(page, 'four');
  const now = await page.evaluate(() => [document.querySelector('[name=one]').value, [...document.querySelector('[name=some]').selectedOptions].map((o) => o.value).sort().join()].join(' ')); return now != 'two one,three' && now; });
await look(1, 'a choice whose record is gone becomes no other', async (page) => {
  await add(page, C, 'five'); await page.goto(C); await page.selectOption('[name=one]', 'five'); await gone(page, 'five'); await page.waitForFunction(() => !document.querySelector('option[value=five]'), null, { timeout: 15000 });
  const now = await page.inputValue('[name=one]'); return now && `now "${now}" is chosen`; });
await look(1, 'lines that are open stay with their record', async (page) => {
  await page.goto(C); await row(page, 'two').locator('summary').click(); await page.mouse.move(5, 5); await add(page, C, 'six'); await shows(page, 'six');
  const now = await page.evaluate(() => [...document.querySelectorAll('details[open]')].map((d) => d.closest('tr').cells[0].textContent).join()); return now != 'two' && `open is "${now}"`; });
await look(1, 'a list in another order', async (page) => {
  await page.goto(C + '/turned'); await row(page, 'one').locator('[name=note]').fill('for one'); const was = (await list(page)).join();
  await page.waitForFunction((was) => [...document.querySelectorAll('tbody tr')].map((r) => r.cells[0].textContent).join() != was, was, { timeout: 65000 });
  const now = await row(page, 'one').locator('[name=note]').inputValue(), focus = await page.evaluate(() => document.activeElement.closest('tr')?.cells[0].textContent); return (now != 'for one' || focus != 'one') && `"${now}", and the focus is at "${focus}"`; });
await look(1, 'a text whose record is gone stays until it is sent', async (page) => {
  await add(page, C, 'seven'); await page.goto(C); await row(page, 'seven').locator('[name=note]').fill('long text'); await gone(page, 'seven'); await add(page, C, 'eight'); await shows(page, 'eight');
  const kept = await row(page, 'seven').locator('[name=note]').inputValue(); if (kept != 'long text') return `"${kept}"`; await wait(400); await row(page, 'seven').locator('button').click(); await shows(page, 'id=seven note=long text'); return await row(page, 'seven').count() && 'it is still there after it was sent'; });
await look(1, 'a text where nothing tells the records apart but their text', async (page) => {
  await page.goto(C); await page.locator('#bare li:has-text("two") input').fill('for two'); await add(page, C, 'nine'); await shows(page, 'nine');
  const at = await page.evaluate(() => [...document.querySelectorAll('#bare li')].filter((l) => l.querySelector('input').value).map((l) => l.textContent.trim()).join()); return at != 'two' && `it stands at "${at}"`; });
await look(1, 'a hidden value that changes each time', async (page) => {
  await page.goto(C + '/token'); await page.fill('textarea', 'half a wo'); await ticks(page); await ticks(page); const now = await page.evaluate(() => [...document.querySelectorAll('textarea')].map((t) => t.value)); return now.join() != 'half a wo' && JSON.stringify(now); });
await look(1, 'a question about a record', async (page) => {
  await add(page, C, 'ten'); await page.goto(C); await page.click('button:text-is("Delete ten")'); await add(page, C, 'eleven'); await shows(page, 'Delete eleven?'); const still = await page.evaluate(() => document.querySelector('dialog[open] h2')?.textContent);
  if (still != 'Delete ten?') return `the question is "${still}"`; await gone(page, 'ten'); await page.waitForFunction(() => !document.body.textContent.includes('Delete ten?'), null, { timeout: 15000 }); const left = await page.evaluate(() => document.querySelector('dialog[open] h2')?.textContent); return left && `"${left}" is open now`; });
await look(1, 'a button below the pointer becomes no other', async (page) => {
  const posts = []; page.on('request', (r) => r.method() == 'POST' && !r.url().includes('/new') && posts.push(r.postData())); await page.setViewportSize({ width: 1200, height: 3000 }); await page.goto(C); await row(page, 'two').locator('button').scrollIntoViewIfNeeded(); const box = await row(page, 'two').locator('button').boundingBox();
  await page.mouse.move(box.x + 9, box.y + 9); await add(page, C, 'twelve'); await shows(page, 'twelve'); const there = await page.evaluate(([x, y]) => document.elementFromPoint(x, y).closest('tr')?.cells[0].textContent, [box.x + 9, box.y + 9]);
  await page.mouse.down(); await page.mouse.up(); await wait(300); if (posts.length) return `"${there}" was sent`; await row(page, 'two').locator('button').click(); await shows(page, 'id=two '); return there == 'two' && 'nothing moved, so this says nothing'; });
await look(1, 'a double click reaches one record', async (page) => {
  await page.goto(C + '/ids'); await page.setViewportSize({ width: 1200, height: 3000 }); const was = await list(page); await page.locator('tbody tr').nth(1).locator('button').dblclick({ delay: 30 }); await wait(900); const now = await list(page); return now.length != was.length - 1 && `${was.length - now.length} are gone`; });
await look(1, 'a list that nobody touched follows the server', async (page) => { await page.goto(C + '/ids'); const before = await page.inputValue('[name=state]'); await page.waitForFunction((before) => document.querySelector('[name=state]').value != before, before, { timeout: 45000 }); });
await look(1, 'nothing moves while somebody is busy', async (page) => {
  await page.goto(C + '/token'); const was = await page.textContent('#now'); for (let i = 0; i < 44; i++) { await page.mouse.move(100 + i, 100); await wait(300); } const then = await page.textContent('#now'); await ticks(page); return then != was && 'the page changed below a moving hand'; });
await look(2, 'the same person in another window goes on', async (page, context) => {
  const enter = async (p, name) => { await p.goto(C + '/login'); await p.fill('[name=name]', name); await p.fill('[name=password]', 'correct horse battery'); await p.click('button'); await wait(500); };
  await enter(page, 'ann'); await page.goto(C + '/open'); await page.fill('textarea', 'of ann'); await ticks(page); if (await page.inputValue('textarea') != 'of ann') return 'the text is lost without a reason';
  const other = await context.newPage(); await enter(other, 'bob'); await page.bringToFront(); await wait(12500); const now = await page.inputValue('textarea'); return now && `bob finds "${now}"`; });
await look(4, 'the words after a lost answer', async (page) => {
  await page.goto(C); await page.route('**/', async (r) => { if (r.request().method() != 'POST') return r.continue(); await r.fetch(); await r.abort('connectionreset'); }); await row(page, 'two').locator('button').click(); await page.waitForSelector('[role=alert]'); const says = await page.textContent('[role=alert]');
  await page.mouse.move(5, 5); await page.unroute('**/'); await wait(3000); const busy = await page.evaluate(() => document.body.hasAttribute('aria-busy')); return (!says.includes('may be done') || busy) && `"${says}"`; });
await look(4, 'the words after a doomed request', async (page) => {
  await page.goto(A + '/list'); await page.evaluate(() => { const f = document.querySelector('#r'); f.setAttribute('action', '/doom'); }); await page.click('#r button'); await page.waitForSelector('[role=alert]'); const says = await page.textContent('[role=alert]'); return says != 'failed' && `"${says}"`; });
await look(5, 'four thousand rows turned round', async (page) => {
  await page.goto(C + '/many'); const took = await page.evaluate(() => new Promise((done) => { const start = performance.now(); let seen = 0; new MutationObserver(() => { seen = performance.now(); }).observe(document.querySelector('tbody'), { childList: true }); document.querySelector('a[href="/many?order=up"]').click(); const long = []; new PerformanceObserver((l) => long.push(...l.getEntries().map((e) => e.duration))).observe({ entryTypes: ['longtask'] }); const wait = setInterval(() => { if (document.querySelector('tbody tr').id == 'row-0') { clearInterval(wait); setTimeout(() => done(Math.max(0, ...long)), 300); } }, 20); }));
  console.log('          the longest stop took', Math.round(took), 'ms'); return took > 1200 && `${Math.round(took)} ms`; });
await look(6, 'names that hide what the clock looks at', async (page) => { await page.goto(C + '/hidden'); await ticks(page); await page.fill('[name=closest]', 'x'); await page.evaluate(() => HTMLElement.prototype.click.call(document.querySelector('main form button'))); await page.waitForURL('**/hidden?closest=x*', { timeout: 5000 }); await ticks(page); });
await look(7, 'a page that asks every second', async (page) => {
  let asked = 0; await page.route('**/token', async (r) => { if (!r.request().headers()['doom-live']) return r.continue(); asked++; const got = await r.fetch(); await r.fulfill({ response: got, headers: { ...got.headers(), 'doom-live': 'GET 1' } }); }); await page.goto(C + '/token'); await ticks(page); await wait(4000); return asked > 1 && `it asked ${asked} times`; });
await look(8, 'a text on a page that asks for the password again', async (page) => {
  await page.goto(C + '/login'); await page.fill('[name=name]', 'ann'); await page.fill('[name=password]', 'correct horse battery'); await page.click('button'); await wait(500); await page.goto(C + '/note'); await page.fill('textarea', 'a long note'); await page.mouse.move(5, 5); await wait(24000);
  if (!page.url().endsWith('/note')) return 'it left for ' + page.url(); return await page.inputValue('textarea') != 'a long note' && 'the text is lost'; });
console.log('done'); await browser.close(); process.exit();
