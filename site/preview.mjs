// Takes docs/assets/social-preview.jpg, the picture that a link to the site shows: the first screen, without its buttons.
//
//   python3 site/build.py && python3 site/serve.py --port 9100     in one terminal
//   node <here>/site/preview.mjs [http://localhost:9100/]          in another, from a folder with playwright-core. Chrome is needed too
//
// Only who changes the first screen needs this. The result is in the repository.
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const { chromium } = createRequire(join(process.cwd(), 'x.js'))('playwright-core');
const LOOK = `
  .bar, .get, .actions, .credit, .spine, .band, .skip { display: none !important; }
  .top { height: 640px; margin: 0; padding: 0; }
  .hero { padding: 124px 0 0 64px !important; gap: 26px !important; }
  .hero h1 { font-size: 85px !important; }
  .hero::before { width: 900px !important; }
  .hero svg { height: 62px; width: auto; }
  .pitch { font-size: 27px !important; line-height: 1.45 !important; max-width: 620px !important; }
  .spell { top: 20px !important; right: -44px !important; width: 640px !important; }`;

// With the graphics card of the computer, because the light is drawn by it.
const browser = await chromium.launch({ channel: 'chrome', args: ['--ignore-gpu-blocklist'] });
const page = await browser.newPage({ viewport: { width: 1280, height: 640 } });
await page.goto(process.argv[2] || 'http://localhost:9100/');
await page.addStyleTag({ content: LOOK });
await page.evaluate(() => {
  document.querySelector('.pitch').innerHTML = 'The programming language with <b>built-in security</b>, enforced at the <b>machine level</b>.';
  document.querySelector('.hero').prepend(document.querySelector('.brand svg').cloneNode(true));
});
await page.waitForTimeout(4000); // until the light has spread
await page.screenshot({ path: fileURLToPath(new URL('../docs/assets/social-preview.jpg', import.meta.url)), type: 'jpeg', quality: 88 });
await browser.close();
