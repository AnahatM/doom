// A diagram of glass. It is written in HTML: every element with data-glass is a body of that kind, as large as the element and
// behind it, so the words stay words and the layout follows the page. data-ways says where fibres run: "save>check check>test".
// This file finds out where everything stands, moves it, and has glass.js draw it. Without WebGL the style of the page stands in
// (css/glass.css), and nothing is missing.
//
// data-part   the name of a body        data-sign   what burns inside of it, from SIGNS
// data-tone   its colour with a meaning  data-play    the order in which the parts light up, if it is not that of the ways

import { sharpness, wipe } from "./canvas.js";
import { glass } from "./glass.js";
import { still } from "./heat.js";
import { day, parts } from "./tokens.js";

const ROOM = 48; // So far the drawing reaches beyond its element, for shadows and for what is lifted.
const PACE = 620; // Pixels that light covers in a second.

// Strokes from a point to another, for half the size of the sign. y goes down.
const SIGNS = {
  tick: [[-0.62, 0.04, -0.18, 0.46], [-0.18, 0.46, 0.66, -0.46]],
  cross: [[-0.5, -0.5, 0.5, 0.5], [0.5, -0.5, -0.5, 0.5]],
  plus: [[-0.6, 0, 0.6, 0], [0, -0.6, 0, 0.6]],
  lines: [[-0.6, -0.5, 0.3, -0.5], [-0.6, -0.1, 0.6, -0.1], [-0.6, 0.3, 0.1, 0.3]],
  code: [[-0.3, -0.6, -0.9, 0], [-0.9, 0, -0.3, 0.6], [0.3, -0.6, 0.9, 0], [0.9, 0, 0.3, 0.6]],
  doom: [[-0.72, -0.9, -0.72, 0.9], [-0.3, -0.7, 0.2, -0.9], [0.2, -0.9, 0.9, 0], [0.9, 0, 0.2, 0.9], [0.2, 0.9, -0.3, 0.7]],
  agent: [[-0.8, -0.4, 0.8, -0.4], [0.8, -0.4, 0.8, 0.7], [0.8, 0.7, -0.8, 0.7], [-0.8, 0.7, -0.8, -0.4], [0, -0.4, 0, -0.85], [-0.34, 0, -0.34, 0.26], [0.34, 0, 0.34, 0.26]],
  people: [[-0.28, -0.6, 0, -0.88], [0, -0.88, 0.28, -0.6], [0.28, -0.6, 0, -0.32], [0, -0.32, -0.28, -0.6], [-0.8, 0.8, -0.5, 0.1], [-0.5, 0.1, 0.5, 0.1], [0.5, 0.1, 0.8, 0.8], [0.8, 0.8, -0.8, 0.8]],
  scales: [[0, -0.8, 0, 0.8], [-0.8, -0.5, 0.8, -0.5], [-0.8, -0.5, -0.8, 0.1], [0.8, -0.5, 0.8, 0.1], [-1, 0.1, -0.6, 0.1], [0.6, 0.1, 1, 0.1], [-0.4, 0.8, 0.4, 0.8]],
  chip: [[-0.5, -0.5, 0.5, -0.5], [0.5, -0.5, 0.5, 0.5], [0.5, 0.5, -0.5, 0.5], [-0.5, 0.5, -0.5, -0.5], [-0.2, -0.5, -0.2, -0.9], [0.2, -0.5, 0.2, -0.9], [-0.2, 0.5, -0.2, 0.9], [0.2, 0.5, 0.2, 0.9], [-0.5, 0, -0.9, 0], [0.5, 0, 0.9, 0]],
  stamp: [[-0.25, -0.9, 0.25, -0.9], [0.25, -0.9, 0.12, 0], [0.12, 0, 0.6, 0.25], [0.6, 0.25, -0.6, 0.25], [-0.6, 0.25, -0.12, 0], [-0.12, 0, -0.25, -0.9], [-0.8, 0.7, 0.8, 0.7]],
  world: [[-0.9, -0.6, 0.9, -0.6], [0.9, -0.6, 0.9, 0.7], [0.9, 0.7, -0.9, 0.7], [-0.9, 0.7, -0.9, -0.6], [-0.9, -0.2, 0.9, -0.2]],
  rings: [[-0.8, -0.6, 0.8, -0.6], [0.8, -0.6, 0.8, 0.7], [0.8, 0.7, -0.8, 0.7], [-0.8, 0.7, -0.8, -0.6], [-0.8, -0.16, 0.8, -0.16], [-0.8, 0.27, 0.8, 0.27]],
  clock: [[0, 0, 0, -0.85], [0, 0, 0.6, 0]],
  pen: [[-0.8, 0.8, -0.6, 0.2], [-0.6, 0.2, 0.5, -0.9], [0.5, -0.9, 0.9, -0.5], [0.9, -0.5, -0.2, 0.6], [-0.2, 0.6, -0.8, 0.8]],
  ask: [[-0.5, -0.5, 0, -0.85], [0, -0.85, 0.5, -0.5], [0.5, -0.5, 0.5, -0.2], [0.5, -0.2, 0, 0.15], [0, 0.15, 0, 0.4], [0, 0.72, 0, 0.8]],
  book: [[0, -0.5, 0, 0.8], [0, -0.5, -0.9, -0.75], [-0.9, -0.75, -0.9, 0.55], [-0.9, 0.55, 0, 0.8], [0, -0.5, 0.9, -0.75], [0.9, -0.75, 0.9, 0.55], [0.9, 0.55, 0, 0.8]],
  flask: [[-0.3, -0.9, 0.3, -0.9], [-0.18, -0.9, -0.18, -0.2], [0.18, -0.9, 0.18, -0.2], [-0.18, -0.2, -0.7, 0.8], [0.18, -0.2, 0.7, 0.8], [-0.7, 0.8, 0.7, 0.8], [-0.44, 0.3, 0.44, 0.3]],
  stop: [[-0.9, 0, 0.9, 0], [0.9, -0.38, 0.38, -0.9], [0.38, -0.9, -0.38, -0.9], [-0.38, -0.9, -0.9, -0.38], [-0.9, 0.38, -0.38, 0.9], [-0.38, 0.9, 0.38, 0.9], [0.38, 0.9, 0.9, 0.38]],
  key: [[-0.9, 0, -0.6, -0.34], [-0.6, -0.34, -0.3, 0], [-0.3, 0, -0.6, 0.34], [-0.6, 0.34, -0.9, 0], [-0.3, 0, 0.9, 0], [0.9, 0, 0.9, 0.3], [0.5, 0, 0.5, 0.24]],
  lock: [[-0.6, -0.1, 0.6, -0.1], [0.6, -0.1, 0.6, 0.8], [0.6, 0.8, -0.6, 0.8], [-0.6, 0.8, -0.6, -0.1], [-0.36, -0.1, -0.36, -0.6], [-0.36, -0.6, 0, -0.86], [0, -0.86, 0.36, -0.6], [0.36, -0.6, 0.36, -0.1]],
};

const all = new Set();
let frame = 0, before = 0;
const wake = () => (frame ||= requestAnimationFrame(tick));
let rests = false;
const idle = window.requestIdleCallback ?? ((then) => setTimeout(then, 300));
const rest = () => idle(() => { rests = true; wake(); });
if (document.readyState === "complete") rest();
else addEventListener("load", rest, { once: true });
function tick(now) {
  frame = 0;
  const passed = Math.min(0.05, (now - before) / 1000 || 0.016);
  before = now;
  let more = false;
  // Those that can be seen, and of the others one in each frame, when the page has come to rest.
  let ahead = false;
  for (const scene of all) {
    if (document.hidden || !(scene.seen || (scene.soon && rests))) continue;
    if (!scene.seen) { if (ahead) { more = true; continue; } ahead = true; }
    if (scene.step(passed, now)) more = true;
  }
  if (more) wake();
}

// How much a body with a sign burns before anything has reached it: enough to read the sign.
const REST = 0.2;

export class Scene {
  constructor(box) {
    this.box = box;
    this.engine = glass();
    if (!this.engine) return;
    this.canvas = document.createElement("canvas");
    this.canvas.className = "glass-of";
    this.canvas.setAttribute("aria-hidden", "true");
    this.pen = this.canvas.getContext("2d");
    this.room = ROOM;
    box.classList.add("has-glass");
    box.prepend(this.canvas);
    Object.assign(this, { bodies: new Map(), ways: new Map(), pulses: [], aim: [0, 0], goal: [0, 0], gleam: null, dirty: true, size: [0, 0] });
    for (const element of box.querySelectorAll("[data-glass]")) this.add(element);
    for (const way of (box.dataset.ways ?? "").split(/\s+/).filter(Boolean)) {
      const [, from, to, bend] = way.match(/^([\w-]+)>([\w-]+)(?::([\w-]+))?$/);
      this.way(from, to, { bend });
    }
    this.measure();
    new ResizeObserver(() => { this.measure(); wake(); }).observe(box);
    new IntersectionObserver(([entry]) => { this.seen = entry.isIntersecting; this.dirty = true; wake(); }, { rootMargin: "120px" }).observe(box);
    // The first picture is made before anybody comes here. Until it stands, the panes of the style sheet do.
    new IntersectionObserver(([entry], watcher) => { if (!entry.isIntersecting) return; watcher.disconnect(); this.soon = true; wake(); }, { rootMargin: "1400px" }).observe(box);
    document.addEventListener("theme", () => { this.dress(); wake(); });
    document.addEventListener("glass-gone", () => { this.engine = glass(); this.dirty = true; wake(); });
    if (!still.matches && matchMedia("(hover: hover)").matches) {
      box.addEventListener("pointermove", (event) => {
        const at = box.getBoundingClientRect();
        this.goal = [(event.clientX - at.left) / at.width - 0.5, (event.clientY - at.top) / at.height - 0.5];
        wake();
      });
      box.addEventListener("pointerenter", () => { this.gleam ??= -0.2; wake(); });
      box.addEventListener("pointerleave", () => { this.goal = [0, 0]; wake(); });
    }
    all.add(this);
  }

  /** A body behind an element, or one that stands on its own if `place` says where. */
  add(element, { name = element?.dataset.part ?? `part-${this.bodies.size}`, kind = element?.dataset.glass, sign = element?.dataset.sign, tone = element?.dataset.tone, place, dark = element?.hasAttribute("data-dark") ? 1 : 0, shown = 1 } = {}) {
    // Behind words the glass burns less, so that they can be read.
    const words = !!element?.textContent.trim(), burns = words ? 0.3 : 1;
    const body = { name, element, burns, glint: words ? 0.4 : 1, kind, sign, tone, place, dark, x: 0, y: 0, w: 1, h: 1, lit: 0, lift: 0, drawn: still.matches ? 1 : 0, shown, goal: { lit: sign ? REST : 0, lift: 0, drawn: 1, shown, dark } };
    this.bodies.set(name, body);
    const touched = element?.closest(".part") ?? element;
    if (touched) for (const [kind_, on] of [["pointerenter", 1], ["focusin", 1], ["pointerleave", 0], ["focusout", 0]]) touched.addEventListener(kind_, () => { body.goal.lift = on; wake(); });
    return body;
  }
  way(from, to, { bend, flat, ends = 1, wide = 4.4, tone } = {}) {
    const way = { name: `${from}>${to}`, from, to, bend, flat, ends, wide, tone, lit: 0, goal: 0, long: 1, mesh: new Float32Array(), points: [] };
    this.ways.set(way.name, way);
    return way;
  }

  measure() {
    const at = this.box.getBoundingClientRect();
    if (!at.width) return;
    this.size = [at.width + 2 * ROOM, at.height + 2 * ROOM];
    const sharp = sharpness();
    this.canvas.width = Math.round(this.size[0] * sharp);
    this.canvas.height = Math.round(this.size[1] * sharp);
    this.canvas.style.width = `${this.size[0]}px`;
    this.canvas.style.height = `${this.size[1]}px`;
    for (const body of this.bodies.values()) {
      if (body.element) {
        const r = body.element.getBoundingClientRect();
        Object.assign(body, { w: r.width, h: r.height, x: r.left + r.width / 2 - at.left + ROOM, y: r.top + r.height / 2 - at.top + ROOM, gone: !r.width });
      }
      if (body.sign) this.sign(body, body.sign);
    }
    for (const way of this.ways.values()) this.lay(way);
    // What stands on a fibre can only find its place once the fibre has its own.
    for (const body of this.bodies.values()) if (!body.element) Object.assign(body, body.place(this));
    this.dress();
  }
  sign(body, name) {
    body.sign = name;
    // With words below it a sign is smaller and stands in the upper part.
    const above = body.element?.hasAttribute("data-above"), s = Math.min(body.w, body.h, 120) * (above ? 0.17 : 0.3), up = above ? body.h * 0.17 : 0;
    body.strokes = new Float32Array((SIGNS[name] ?? []).flat().map((v, i) => v * s - (i % 2 ? up : 0)));
    body.thick = Math.max(1.1, s * 0.085);
  }
  dress() {
    const tone = (name) => parts(name).map((v) => v / 255);
    this.plain = tone("accent");
    const ink = day() ? tone("ink") : [0.96, 1, 0.9];
    for (const body of this.bodies.values()) { body.colour = body.tone ? tone(body.tone) : this.plain; body.ink = body.tone ? (day() ? body.colour : body.colour.map((v) => v * 0.55 + 0.45)) : ink; }
    for (const way of this.ways.values()) way.colour = way.tone ? tone(way.tone) : this.plain;
    this.dirty = true;
  }

  /** Where a fibre runs: from the side of one body to the side of the other that looks at it, with round corners. */
  lay(way) {
    way.side = false;
    const a = this.bodies.get(way.from), b = this.bodies.get(way.to);
    if (!a || !b || a.gone || b.gone) { way.mesh = new Float32Array(); return; }
    const into = 7, across = Math.abs(b.x - a.x) > (a.w + b.w) / 2 - 4, right = Math.sign(b.x - a.x) || 1, down = Math.sign(b.y - a.y) || 1;
    let p;
    if (way.bend === "line") {
      // From the middle of one to the middle of the other, without what lies inside of the two.
      const dx = b.x - a.x, dy = b.y - a.y, cut = (o) => Math.min(o.w / 2 / Math.max(1e-3, Math.abs(dx)), o.h / 2 / Math.max(1e-3, Math.abs(dy))) * (o.kind === "station" ? 0.74 : 0.9);
      p = [[a.x + dx * cut(a), a.y + dy * cut(a)], [b.x - dx * cut(b), b.y - dy * cut(b)]];
    } else if (way.bend === "arch" || way.bend === "bow") {
      const up = way.bend === "arch" ? -1 : 1, s = Math.sign(b.x - a.x), x0 = a.x + s * a.w * 0.36, x1 = b.x - s * b.w * 0.36, y0 = a.y + up * a.h * 0.3, y1 = b.y + up * b.h * 0.3, high = Math.abs(x1 - x0) * 0.3;
      p = Array.from({ length: 29 }, (_, i) => { const t = i / 28, u = 1 - t; return [u * x0 + t * x1, u * y0 + t * y1 + up * high * 4 * t * u * 0.62]; });
    } else if (way.bend === "turn") {
      // Out of one sideways or downwards, and into the other from the other direction.
      const s = Math.sign(b.x - a.x) || 1, flat = way.flat, from = flat ? [a.x + s * (a.w / 2 - into), a.y] : [a.x, a.y + Math.sign(b.y - a.y) * (a.h / 2 - into)], to = flat ? [b.x, b.y - Math.sign(b.y - a.y) * (b.h / 2 - into)] : [b.x - s * (b.w / 2 - into), b.y], corner = flat ? [to[0], from[1]] : [from[0], to[1]];
      p = Array.from({ length: 27 }, (_, i) => { const t = i / 26, u = 1 - t; return [0, 1].map((k) => u * u * from[k] + 2 * u * t * corner[k] + t * t * to[k]); });
    } else if (way.bend === "over") {
      const y = Math.min(a.y - a.h / 2, b.y - b.h / 2) - 24;
      p = [[a.x, a.y - a.h / 2 + into], [a.x, y], [b.x, y], [b.x, b.y - b.h / 2 + into]];
    } else if (way.bend === "under") {
      const y = Math.max(a.y + a.h / 2, b.y + b.h / 2) + 34;
      p = [[a.x, a.y + a.h / 2 - into], [a.x, y], [b.x, y], [b.x, b.y + b.h / 2 - into]];
    } else if (across) {
      const x0 = a.x + right * (a.w / 2 - into), x1 = b.x - right * (b.w / 2 - into), m = (x0 + x1) / 2;
      p = Math.abs(a.y - b.y) < 2 ? [[x0, a.y], [x1, b.y]] : way.bend === "soft" ? curve([x0, a.y], [x1, b.y]) : [[x0, a.y], [m, a.y], [m, b.y], [x1, b.y]];
    } else if ((way.side = this.crowded(a, b))) {
      // Something else stands between the two, as in a list on a phone. The fibre goes around it on the left.
      const x = Math.min(b.x - b.w / 2, ...[...this.bodies.values()].filter((o) => o.element && !o.gone && Math.abs(o.w - b.w) < 2).map((o) => o.x - o.w / 2)) - 12, y0 = a.y + down * (a.h / 2 - into);
      p = [[a.x, y0], [a.x, y0 + down * 22], [x, y0 + down * 22], [x, b.y], [b.x - b.w / 2 + into, b.y]];
    } else {
      const y0 = a.y + down * (a.h / 2 - into), y1 = b.y - down * (b.h / 2 - into), m = (y0 + y1) / 2;
      p = Math.abs(a.x - b.x) < 2 ? [[a.x, y0], [b.x, y1]] : way.bend === "soft" ? curve([a.x, y0], [b.x, y1], true) : [[a.x, y0], [a.x, m], [b.x, m], [b.x, y1]];
    }
    way.points = p.length > 8 ? p : rounded(p, 16);
    let long = 0;
    const along = way.points.map((q, i) => (long += i ? Math.hypot(q[0] - way.points[i - 1][0], q[1] - way.points[i - 1][1]) : 0));
    way.long = Math.max(1, long);
    way.mesh = new Float32Array(way.points.flatMap(([x, y], i) => {
      const [c, d] = [way.points[Math.max(0, i - 1)], way.points[Math.min(way.points.length - 1, i + 1)]], angle = Math.atan2(d[1] - c[1], d[0] - c[0]), t = along[i] / way.long;
      return [x, y, angle, t, -1, way.wide, 0, x, y, angle, t, 1, way.wide, 0];
    }));
    this.along = along;
  }
  crowded(a, b) {
    return Math.abs(a.w - b.w) > 2 && [...this.bodies.values()].some((o) => o.element && !o.gone && o !== a && o !== b && Math.abs(o.x - b.x) < (o.w + b.w) / 2 - 8 && Math.abs(o.w - b.w) < 2 && Math.abs(o.x - b.x) < 2 && (o.y - a.y) * (b.y - a.y) > 0);
  }
  /** The place on a way, from 0 to 1. */
  on(way, part) {
    let gone = 0;
    const goal = part * way.long, p = way.points;
    for (let i = 1; i < p.length; i++) {
      const l = Math.hypot(p[i][0] - p[i - 1][0], p[i][1] - p[i - 1][1]);
      if (gone + l >= goal) { const k = (goal - gone) / (l || 1); return [p[i - 1][0] + (p[i][0] - p[i - 1][0]) * k, p[i - 1][1] + (p[i][1] - p[i - 1][1]) * k]; }
      gone += l;
    }
    return p.at(-1) ?? [0, 0];
  }

  /** Sends light along a way. Resolves when it arrives. */
  send(name) {
    const way = this.ways.get(name);
    if (still.matches || !way) return Promise.resolve();
    wake();
    return new Promise((done) => this.pulses.push({ way, at: 0, done }));
  }
  /** Puts a body that has no element somewhere. */
  move(name, [x, y]) {
    Object.assign(this.bodies.get(name), { x, y });
    this.dirty = true;
    wake();
  }
  light(name, on = 1) {
    const body = this.bodies.get(name);
    if (!body) return;
    body.goal.lit = on;
    body.goal.drawn = 1;
    body.element?.closest(".part")?.classList.toggle("lit", !!on);
    body.element?.classList.toggle("lit", !!on);
    wake();
  }
  /** Lights everything in its order, once. It stays lit. */
  async play() {
    const mine = (this.run = (this.run ?? 0) + 1);
    const ways = [...this.ways.values()];
    for (const body of this.bodies.values()) { body.goal.lit = body.sign ? REST : 0; body.goal.drawn = 1; }
    for (const way of ways) way.goal = 0;
    if ("wave" in this.box.dataset) {
      const names = [...this.bodies.keys()], many = names.length > 20;
      for (const [i, name] of names.entries()) {
        this.light(name);
        // Many small ones go faster than a few large ones.
        if (!still.matches && (!many || i % 5 === 4)) await new Promise((done) => setTimeout(done, many ? 34 : 110));
        if (mine !== this.run) return;
      }
    }
    const order = this.box.dataset.play?.split(" ") ?? [];
    const first = order.length ? order[0].split("+") : [ways[0]?.from ?? this.bodies.keys().next().value];
    if (!("wave" in this.box.dataset)) first.forEach((name) => this.light(name));
    if (order.length) for (const step of order.slice(1)) {
      const names = step.split("+");
      if (!ways.some((w) => names.includes(w.to)) && !still.matches) await new Promise((done) => setTimeout(done, 130));
      await Promise.all(names.map(async (name) => { const some = ways.filter((w) => w.to === name); await Promise.all(some.map((w) => { w.goal = 1; return this.send(w.name); })); if (mine === this.run) this.light(name); }));
      if (mine !== this.run) return;
    } else for (const way of ways) {
      way.goal = 1;
      await this.send(way.name);
      if (mine !== this.run) return;
      this.light(way.to);
      await new Promise((done) => setTimeout(done, still.matches ? 0 : 130));
    }
    this.gleam ??= -0.2;
    for (const body of this.bodies.values()) { body.goal.lit = Math.max(body.goal.lit, 0.55); body.goal.drawn = 1; }
    wake();
  }

  step(passed) {
    let moves = this.dirty;
    this.dirty = false;
    const near = (from, to, speed) => { const next = still.matches ? to : from + (to - from) * (1 - Math.exp(-passed * speed)); return Math.abs(next - to) < 0.004 ? to : next; };
    for (const body of this.bodies.values()) for (const [key, speed] of [["lit", 7], ["lift", 11], ["drawn", 5.5], ["shown", 8], ["dark", 8]]) { const to = body.goal[key]; if (body[key] !== to) { body[key] = near(body[key], to, speed); moves = true; } }
    for (const way of this.ways.values()) if (way.lit !== way.goal) { way.lit = near(way.lit, way.goal, 5); moves = true; }
    for (let i = 0; i < 2; i++) if (this.aim[i] !== this.goal[i]) { this.aim[i] = near(this.aim[i], this.goal[i], 6); moves = true; }
    if (this.gleam !== null) { this.gleam += passed * 0.85; moves = true; if (this.gleam > 1.5) this.gleam = null; }
    for (const pulse of this.pulses) { pulse.at += (passed * PACE) / pulse.way.long; if (pulse.at >= pulse.way.ends) pulse.done(); moves = true; }
    this.pulses = this.pulses.filter((pulse) => pulse.at < pulse.way.ends + 46 / pulse.way.long);
    this.onstep?.(passed);
    if (moves) this.paint();
    return moves || this.dirty || this.goes;
  }
  paint() {
    const sharp = sharpness(), fine = Math.min(3, sharp * 2), [w, h] = this.size;
    if (w < 2 * ROOM + 2) return;
    if (!this.engine.ready()) { this.dirty = true; return; }
    this.soon = false;
    this.box.classList.add("in-glass");
    const bodies = [...this.bodies.values()].filter((b) => !b.gone).map((b) => { const long = Math.max(b.w, b.h), lean = Math.max(Math.min(0.36, 130 / long), Math.min(1, 105 / long)); return { ...b, tone: b.colour, lit: b.lit * b.burns, yaw: (-0.34 + this.aim[0] * 0.3) * lean, pitch: (0.2 + this.aim[1] * 0.22) * Math.max(0.62, lean) }; }).sort((a, b) => (a.front ?? 0) - (b.front ?? 0) || a.lift - b.lift);
    const fibres = [...this.ways.values()].filter((f) => f.mesh.length && (!f.hidden || this.pulses.some((q) => q.way === f))).map((f) => { const p = this.pulses.filter((q) => q.way === f).slice(0, 4).map((q) => q.at); while (p.length < 4) p.push(-1); return { ...f, tone: f.colour, pulses: p }; });
    const drawn = this.engine.draw({ size: this.size, day: day(), gleam: this.gleam === null ? -1e4 : this.gleam * (w + h), bodies, fibres }, fine);
    const W = Math.ceil(w * fine), H = Math.ceil(h * fine);
    wipe(this.pen);
    this.pen.imageSmoothingQuality = "high";
    const top = drawn.height - H, to = this.canvas.width / w;
    // The ground below mirrors what has room there: strips of the lower part, upside down, each fainter than the one before.
    const STRIPS = 7;
    for (const b of bodies) {
      if (b.w > 260 || b.h < 30 || bodies.some((o) => o !== b && Math.abs(o.x - b.x) < (o.w + b.w) / 2 && o.y > b.y && o.y - o.h / 2 < b.y + b.h * 0.9)) continue;
      const foot = b.y + b.h / 2 + 3, high = (b.h * 0.42) / STRIPS, left = b.x - b.w / 2 - 4, wide = b.w + 12;
      for (let i = 0; i < STRIPS; i++) {
        this.pen.globalAlpha = (day() ? 0.16 : 0.24) * (1 - i / STRIPS) ** 1.6 * b.shown;
        this.pen.setTransform(1, 0, 0, -1, 0, 2 * (foot + high * i + high / 2) * to);
        this.pen.drawImage(drawn, left * fine, top + (foot - 3 - high * (i + 1)) * fine, wide * fine, high * fine, left * to, (foot + high * i) * to, wide * to, high * to);
      }
    }
    this.pen.setTransform(1, 0, 0, 1, 0, 0);
    this.pen.globalAlpha = 1;
    this.pen.drawImage(drawn, 0, top, W, H, 0, 0, this.canvas.width, this.canvas.height);
  }
}

function curve([ax, ay], [bx, by], down = false) {
  const made = [];
  for (let i = 0; i <= 26; i++) { const t = i / 26, s = t * t * (3 - 2 * t); made.push(down ? [ax + (bx - ax) * s, ay + (by - ay) * t] : [ax + (bx - ax) * t, ay + (by - ay) * s]); }
  return made;
}
/** A line with its corners cut round. */
function rounded(points, most) {
  const made = [points[0]];
  for (let i = 1; i < points.length - 1; i++) {
    const [a, b, c] = [points[i - 1], points[i], points[i + 1]], la = Math.hypot(a[0] - b[0], a[1] - b[1]), lc = Math.hypot(c[0] - b[0], c[1] - b[1]), r = Math.min(most, la / 2, lc / 2);
    if (r < 1) { made.push(b); continue; }
    const from = [b[0] + ((a[0] - b[0]) / la) * r, b[1] + ((a[1] - b[1]) / la) * r], to = [b[0] + ((c[0] - b[0]) / lc) * r, b[1] + ((c[1] - b[1]) / lc) * r];
    for (let k = 0; k <= 8; k++) { const t = k / 8, u = 1 - t; made.push([u * u * from[0] + 2 * u * t * b[0] + t * t * to[0], u * u * from[1] + 2 * u * t * b[1] + t * t * to[1]]); }
  }
  made.push(points.at(-1));
  return made;
}

/** What makes each diagram that plays by itself when it is seen: one function for each. */
export function scenes() {
  return [...document.querySelectorAll("[data-scene]")].map((box) => () => {
    const scene = new Scene(box);
    new IntersectionObserver(([entry], watcher) => { if (!entry.isIntersecting) return; watcher.disconnect(); scene.play(); }, { threshold: 0.4 }).observe(box);
    const tile = box.closest(".tile") ?? box;
    tile.addEventListener("pointerenter", (event) => { if (event.pointerType === "mouse") { scene.gleam ??= -0.2; wake(); } });
    for (const again of box.parentElement.querySelectorAll("[data-again]")) again.addEventListener("click", () => scene.play());
  });
}
