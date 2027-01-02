// A field of heat, as a heat camera sees it: slow warm currents that rise, a pointer that heats what it touches, a wave from a
// click, and all of it cools down again. Coarse and cheap. What lies on it (glyphs.js, cells.js, wordmark.js) asks how warm a place
// is and takes its colour from there.

import { calm } from "./calm.js";
import { number, parts } from "./tokens.js";

const CELL = 14;
const TONES = 64;

export const still = matchMedia("(prefers-reduced-motion: reduce)");

// The colours from --heat-0 to --heat-6, with the steps between them. They are read again when day or night changes.
let shades = [];
let words = [];
function shade() {
  const stops = Array.from({ length: 7 }, (_, i) => parts(`heat-${i}`));
  shades = Array.from({ length: TONES }, (_, i) => {
    const at = (i / (TONES - 1)) * (stops.length - 1);
    const from = Math.min(stops.length - 2, Math.floor(at));
    return stops[from].map((v, k) => Math.round(v + (stops[from + 1][k] - v) * (at - from)));
  });
  words = shades.map((c) => `rgb(${c.join(" ")})`);
}
document.addEventListener("theme", shade);

/** The colour of a warmth between 0 and 1. */
export const tone = (warm) => words[Math.max(0, Math.min(TONES - 1, Math.round(warm * (TONES - 1))))];

export class Heat {
  /** `much` says how warm a place is by itself, from its height between 0 (top) and 1 (foot). `clear` is how much of the picture shows,
   *  and `most` how hot it may look, so that something in front of it stays the brightest. */
  constructor(box, { much = () => 0.5, clear = 1, most = 1 } = {}) {
    if (!shades.length) shade();
    Object.assign(this, { box, much, clear, most, rings: [], time: 0 });
    this.canvas = document.createElement("canvas");
    this.pen = this.canvas.getContext("2d");
    this.pointer = { x: -1, y: -1, pace: 0 };
    this.measure();
    box.addEventListener("pointermove", (event) => {
      if (event.pointerType === "touch" || still.matches) return;
      const [x, y] = this.place(event);
      this.pointer.pace = Math.min(1, this.pointer.pace + Math.hypot(x - this.pointer.x, y - this.pointer.y) * 0.12);
      Object.assign(this.pointer, { x, y });
    }, { passive: true });
    box.addEventListener("pointerleave", () => Object.assign(this.pointer, { x: -1, y: -1, pace: 0 }));
    box.addEventListener("pointerdown", (event) => {
      if (still.matches) return;
      const [x, y] = this.place(event);
      this.rings.push({ x, y, age: 0 });
      if (this.rings.length > 5) this.rings.shift();
    }, { passive: true });
  }
  place(event) {
    const home = this.box.getBoundingClientRect();
    return [(event.clientX - home.left) / CELL, (event.clientY - home.top) / CELL];
  }
  measure() {
    this.wide = Math.max(2, Math.ceil(this.box.clientWidth / CELL));
    this.high = Math.max(2, Math.ceil(this.box.clientHeight / CELL));
    this.canvas.width = this.wide;
    this.canvas.height = this.high;
    // Around words the field is colder, and the way there is long.
    const home = this.box.getBoundingClientRect();
    const words = [...this.box.querySelectorAll(".calm > *, .calm:not(:has(> *))")].map((part) => part.getBoundingClientRect()).filter((r) => r.width).map((r) => [r.left - home.left, r.top - home.top, r.width, r.height]);
    this.loud = Float32Array.from({ length: this.wide * this.high }, (_, i) => 1 - 0.86 * calm(((i % this.wide) + 0.5) * CELL, (Math.floor(i / this.wide) + 0.5) * CELL, words, number("calm-reach")));
    for (const name of ["added", "next", "warm"]) this[name] = new Float32Array(this.wide * this.high);
    this.image = this.pen.createImageData(this.wide, this.high);
    this.step(0);
  }
  /** One thirtieth of a second. */
  step(passed = 1 / 30) {
    const { wide, high, added, next, warm, loud, pointer, rings } = this;
    this.time += passed;
    const t = 7 + this.time;
    pointer.pace *= 0.93;
    for (const ring of rings) ring.age += passed;
    while (rings.length && rings[0].age > 2) rings.shift();
    for (let y = 0, i = 0; y < high; y++) {
      const much = this.much(y / high);
      for (let x = 0; x < wide; x++, i++) {
        // What was added spreads, rises and cools.
        const left = added[x ? i - 1 : i], right = added[x < wide - 1 ? i + 1 : i], up = added[y ? i - wide : i], down = added[y < high - 1 ? i + wide : i];
        let heat = (added[i] * 0.5 + (left + right) * 0.13 + up * 0.06 + down * 0.18) * 0.965;
        if (pointer.x >= 0) heat += Math.max(0, 1 - Math.hypot(x - pointer.x, y - pointer.y) / 6.5) ** 2 * (0.035 + pointer.pace * 0.16);
        for (const ring of rings) heat += Math.max(0, 1 - Math.abs(Math.hypot(x - ring.x, y - ring.y) - ring.age * 46) / 2.6) * 0.34 * (1 - ring.age / 2);
        next[i] = heat > 1.1 ? 1.1 : heat;
        const a = x * 0.085, b = y * 0.12;
        const flow = Math.sin(a + t * 0.22 + 1.9 * Math.sin(b * 0.8 - t * 0.17)) + Math.sin(a * 0.57 - t * 0.13 + 2.3 * Math.sin(b * 0.6 + a * 0.3 + t * 0.11)) + 0.6 * Math.sin(b * 1.7 + t * 0.35 + a * 0.9);
        warm[i] = Math.min(1, (Math.max(0, (flow / 2.6) * 0.5 + 0.5) ** 1.4 * much + next[i]) * loud[i]);
      }
    }
    [this.added, this.next] = [next, added];
  }
  /** How warm it is at a place in the box, in pixels. */
  at(x, y) {
    return this.warm[Math.min(this.high - 1, Math.max(0, Math.floor(y / CELL))) * this.wide + Math.min(this.wide - 1, Math.max(0, Math.floor(x / CELL)))];
  }
  /** How much may be seen at a place, from almost nothing at words to all. */
  shown(x, y) {
    return this.loud[Math.min(this.high - 1, Math.max(0, Math.floor(y / CELL))) * this.wide + Math.min(this.wide - 1, Math.max(0, Math.floor(x / CELL)))];
  }
  /** Draws the field into its small picture. Whoever shows it larger gets soft edges for nothing. */
  paint() {
    const { data } = this.image;
    for (let i = 0; i < this.warm.length; i++) {
      const c = shades[Math.round(Math.min(this.most, this.warm[i]) * (TONES - 1))];
      data[i * 4] = c[0];
      data[i * 4 + 1] = c[1];
      data[i * 4 + 2] = c[2];
      data[i * 4 + 3] = Math.min(255, this.warm[i] * 1.5 * this.clear * 255);
    }
    this.pen.putImageData(this.image, 0, 0);
    return this.canvas;
  }
}

/** Runs `draw` thirty times a second while the box can be seen, and once where somebody asks for less motion. */
export function beats(box, draw, measure) {
  let [seen, frame, last] = [false, 0, 0];
  const tick = (now) => {
    frame = 0;
    if (now - last > 31) {
      last = now;
      draw(now);
    }
    if (!still.matches) next();
  };
  const next = () => {
    if (!frame && seen && !document.hidden) frame = requestAnimationFrame(tick);
  };
  const again = () => {
    measure();
    last = 0;
    next();
  };
  new ResizeObserver(again).observe(box);
  new IntersectionObserver(([entry]) => {
    seen = entry.isIntersecting;
    next();
  }, { rootMargin: "40px" }).observe(box);
  document.addEventListener("visibilitychange", next);
  document.addEventListener("theme", () => requestAnimationFrame(again));
  still.addEventListener("change", again);
}

/** A canvas behind everything in a box. */
export function behind(box, look = "") {
  const canvas = Object.assign(document.createElement("canvas"), { className: `field ${look}` });
  canvas.setAttribute("aria-hidden", "true");
  box.prepend(canvas);
  return canvas;
}
