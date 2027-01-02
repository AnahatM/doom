// The foot of every page: a field of characters that shuffle, coloured by the heat below them (heat.js). Words of the language
// settle in it for a moment and dissolve again. The name below is part of the same field. The last line decodes itself.

import { sharpness, wipe } from "./canvas.js";
import { Heat, beats, behind, still, tone } from "./heat.js";
import { number } from "./tokens.js";
import { name } from "./wordmark.js";

const LETTERS = "abcdefghijklmnopqrstuvwxyz0123456789{}[]()<>=+*/:;.,?!&|#";
const WORDS = ["judge", "verdict", "sealed", "doomed", "forged", "untrusted", "secret", "personal", "refused", "requires", "ensures", "proved", "owner = {user}", "[REDACTED]", "needs", "label", "error[B035]", "DOOMED[R031]", "no appeal", "no off switch"];
const any = () => LETTERS[Math.floor(Math.random() * LETTERS.length)];

export function foot(box, holder) {
  const canvas = behind(box, "glyphs");
  const pen = canvas.getContext("2d");
  const [wide, high, size] = [number("glyph-wide"), number("glyph-high"), number("glyph-size")];
  const font = getComputedStyle(canvas).fontFamily;
  // Calm at the links, and hot around the name.
  const heat = new Heat(box, { much: (y) => 0.72 + 0.75 * Math.max(0, (y - 0.3) / 0.7), clear: 0.72, most: 0.6 });
  const letters = name(holder, box, heat);
  let [columns, rows, sharp, signs, held] = [0, 0, 1, [], new Float64Array(0)];

  function measure() {
    sharp = sharpness();
    canvas.width = Math.round(box.clientWidth * sharp);
    canvas.height = Math.round(box.clientHeight * sharp);
    columns = Math.ceil(box.clientWidth / wide);
    rows = Math.ceil(box.clientHeight / high);
    signs = Array.from({ length: columns * rows }, any);
    held = new Float64Array(signs.length);
    heat.measure();
    letters?.measure();
    for (let i = 0; i < 14; i++) settle(performance.now());
  }
  /** A word takes a place and holds it for some seconds. */
  function settle(now) {
    const word = WORDS[Math.floor(Math.random() * WORDS.length)];
    const from = Math.floor(Math.random() * rows) * columns + Math.floor(Math.random() * Math.max(1, columns - word.length));
    if (held[from] > now || held[from + word.length - 1] > now) return;
    Array.from(word, (letter, at) => {
      signs[from + at] = letter === " " ? "\u00a0" : letter;
      held[from + at] = now + 3800 + at * 70;
    });
  }
  beats(box, (now) => {
    heat.step();
    wipe(pen);
    pen.setTransform(1, 0, 0, 1, 0, 0);
    pen.imageSmoothingQuality = "high";
    pen.drawImage(heat.paint(), 0, 0, canvas.width, canvas.height);
    pen.setTransform(sharp, 0, 0, sharp, 0, 0);
    pen.textBaseline = "middle";
    if (!still.matches && Math.random() < 0.16) settle(now);
    pen.font = `500 ${size}px ${font}`;
    const words = [];
    for (let i = 0; i < signs.length; i++) {
      const [x, y] = [(i % columns) * wide, Math.floor(i / columns) * high + high / 2];
      const warm = heat.at(x + wide / 2, y);
      if (held[i] > now) {
        words.push([i, x, y, warm]);
        continue;
      }
      // Warm letters shuffle fast, and cold ones now and then.
      if (!still.matches && Math.random() < 0.002 + warm * warm * 0.09) signs[i] = any();
      pen.globalAlpha = (0.16 + warm * 0.5) * heat.shown(x, y);
      pen.fillStyle = tone(Math.min(0.66, warm + 0.2));
      pen.fillText(signs[i], x + 2, y);
    }
    pen.font = `700 ${size}px ${font}`;
    for (const [i, x, y, warm] of words) {
      pen.globalAlpha = Math.min(0.75, (held[i] - now) / 500) * heat.shown(x, y);
      pen.fillStyle = tone(Math.min(0.68, warm * 0.3 + 0.5));
      pen.fillText(signs[i], x + 2, y);
    }
    pen.globalAlpha = 1;
    letters?.draw();
  }, measure);
}

/** A line that stands in the page as it is, and is written from noise when it comes into view. */
export function decode(line) {
  if (still.matches) return;
  const text = line.textContent;
  // Whoever listens hears the line once, and not its noise.
  const shown = Object.assign(document.createElement("span"), { textContent: text });
  shown.setAttribute("aria-hidden", "true");
  line.replaceChildren(shown, Object.assign(document.createElement("span"), { textContent: text, className: "hide" }));
  let running = 0;
  function play() {
    const began = performance.now();
    const step = (now) => {
      const sure = (now - began) / 34;
      shown.textContent = Array.from(text, (letter, i) => (letter === " " || i < sure - 8 ? letter : i < sure ? any() : "\u00a0")).join("");
      if (sure - 8 < text.length) running = requestAnimationFrame(step);
      else shown.textContent = text;
    };
    cancelAnimationFrame(running);
    running = requestAnimationFrame(step);
  }
  new IntersectionObserver(([entry]) => entry.isIntersecting && play(), { threshold: 0.6 }).observe(line);
  line.addEventListener("pointerenter", play);
}
