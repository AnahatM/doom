// The map of the knowledge: a small galaxy. Each group is a cluster of cut stones around its own middle, the larger the more ways
// lead there. The clusters circle around the first steps, and the error codes are a ring around all of it. Nothing has to be
// searched for a place, so the map stands there at once. Fibres of light show the ways of what somebody points at or has chosen.
// The same content stands below the map as a list, which is what the keyboard and screen readers use.

import { sharpness, wipe } from "./canvas.js";
import { still } from "./heat.js";
import { stars } from "./stars.js";
import { colour, day, parts } from "./tokens.js";

const CORE = "start", RING = "errors";
const GOLDEN = 2.39996;
// How far away the eye is when nothing is chosen.
const HOME = 2.95;
const called = (group) => (group === "apis" ? "APIs" : group[0].toUpperCase() + group.slice(1));

/** Where everything is: the middle of each group, and its points in shells around it, those with the most ways inside. */
function settle(nodes, ways) {
  const many = (i) => ways[i].size;
  const names = [...new Set(nodes.map((node) => node.group))];
  const around = names.filter((name) => name !== CORE && name !== RING);
  const middle = new Map([[CORE, [0, 0.02, 0]]]);
  const inner = Math.max(3, Math.round(around.length / 3));
  around.forEach((name, i) => {
    const close = i % 3 === 0 && i / 3 < inner, ring = close ? inner : around.length - inner, k = close ? i / 3 : i - Math.ceil((i + 1) / 3);
    const turn = (k / ring) * Math.PI * 2 + (close ? 0.5 : 0), far = close ? 0.56 : 1.02;
    middle.set(name, [Math.cos(turn) * far, (close ? 0.16 : -0.1) * (k % 2 ? 1 : -1), Math.sin(turn) * far]);
  });
  const place = nodes.map(() => [0, 0, 0]), wide = new Map();
  for (const name of names) {
    const some = nodes.map((_, i) => i).filter((i) => nodes[i].group === name).sort((a, b) => many(b) - many(a));
    if (name === RING) {
      wide.set(name, 1.5);
      some.forEach((i, k) => { const turn = (k / some.length) * Math.PI * 2, far = 1.5 + 0.035 * Math.sin(k * 5.1); place[i] = [Math.cos(turn) * far, 0.03 * Math.sin(k * 2.7), Math.sin(turn) * far]; });
      middle.set(name, [0, 0.05, -1.5]);
      continue;
    }
    const [x, y, z] = middle.get(name), reach = 0.092 * Math.cbrt(some.length) + 0.05;
    wide.set(name, reach);
    // The first one is the middle. The others lie on a sphere, evenly, and the lesser the farther.
    some.forEach((i, k) => {
      if (!k) { place[i] = [x, y, z]; return; }
      const up = 1 - ((k - 0.5) / (some.length - 1)) * 2, flat = Math.sqrt(1 - up * up), far = reach * (0.72 + 0.34 * (k / some.length));
      place[i] = [x + Math.cos(k * GOLDEN) * flat * far, y + up * far, z + Math.sin(k * GOLDEN) * flat * far];
    });
  }
  return { place, middle, wide, names };
}

export async function globe(stage) {
  const canvas = stage.querySelector("canvas");
  const draw = stars(canvas);
  if (!draw) { stage.hidden = true; return; }
  const words = canvas.cloneNode();
  canvas.after(words);
  const pen = words.getContext("2d");
  const card = stage.querySelector(".point");
  const { nodes, links } = await (await fetch("graph.json")).json();
  const at = new Map(nodes.map((node, i) => [node.id, i]));
  const beside = nodes.map(() => new Set());
  for (const [a, b] of links.map((pair) => pair.map((id) => at.get(id)))) { beside[a].add(b); beside[b].add(a); }
  const { place, middle, wide: reach, names } = settle(nodes, beside);
  const hubs = new Map(names.map((name) => [name, nodes.map((_, i) => i).filter((i) => nodes[i].group === name).sort((a, b) => beside[b].size - beside[a].size)[0]]));
  const size = (i) => (i === hubs.get(nodes[i].group) ? 0.078 : 0.026 + Math.min(0.03, Math.sqrt(beside[i].size) * 0.005));

  // A colour for each group, all in the family of the page: from yellow over lime and green to teal.
  const buttons = [...stage.querySelectorAll("[data-group]")];
  const hsl = (h, s, l) => [0, 8, 4].map((n) => { const k = (n + h / 30) % 12; return l - s * Math.min(l, 1 - l) * Math.max(-1, Math.min(k - 3, 9 - k, 1)); });
  let paint, lime, ink, ground;
  function dress() {
    paint = new Map(names.map((name, i) => { const h = 58 + (i / Math.max(1, names.length - 1)) * 116; return [name, day() ? hsl(h, 0.8, 0.27) : hsl(h, 0.92, 0.6)]; }));
    lime = parts("accent").map((v) => v / 255);
    [ink, ground] = [colour("ink"), colour("ground-deep")];
    for (const button of buttons) button.style.setProperty("--own", `rgb(${paint.get(button.dataset.group).map((v) => Math.round(v * 255)).join(" ")})`);
  }

  // How many ways lead from one group to another. They run as one thick fibre, bent through the middle of the map.
  const bundles = new Map();
  for (let a = 0; a < nodes.length; a++) for (const b of beside[a]) if (a < b && nodes[a].group !== nodes[b].group) { const key = [nodes[a].group, nodes[b].group].sort().join(" "); bundles.set(key, (bundles.get(key) ?? 0) + 1); }

  let [turn, nod, over, kept, group, seen, frame, before, wide, high] = [0.5, 0.52, -1, -1, null, false, 0, 0, 0, 0];
  let drag = null, shown = [], view = [];
  const zoom = { far: HOME, at: [0, 0, 0], goal: HOME, to: [0, 0, 0] };
  const glow = new Float32Array(nodes.length).fill(0.35), here = new Float32Array(nodes.length).fill(1);
  const aside = stage.querySelector("[data-aside]");
  const gone = (i) => aside && !aside.checked && nodes[i].group === aside.value && group !== aside.value && !(kept >= 0 && beside[kept].has(i));

  function measure() {
    const sharp = sharpness();
    [wide, high] = [canvas.clientWidth, canvas.clientHeight];
    for (const one of [canvas, words]) { one.width = Math.round(wide * sharp); one.height = Math.round(high * sharp); }
    next();
  }
  /** From the space of the map to the screen. The fourth row carries how near something is. */
  function look() {
    const [cy, sy, cx, sx] = [Math.cos(turn), Math.sin(turn), Math.cos(nod), Math.sin(nod)], f = 2.35, aspect = wide / high, [ox, oy, oz] = zoom.at;
    // On a wide screen the card with the words stands at the left, so the map moves a little to the right.
    const aim = wide > 900 && group === null ? 0.1 : 0;
    const r = [[cy, 0, sy], [sx * sy, cx, -sx * cy], [-cx * sy, sx, cx * cy]];
    const t = r.map((row) => -(row[0] * ox + row[1] * oy + row[2] * oz));
    const narrow = Math.min(1, aspect / 1.35);
    const P = [[(f / aspect) * narrow, 0], [f * narrow, 1]];
    const m = [0, 0, 0, 0].map(() => [0, 0, 0, 0]);
    for (let k = 0; k < 3; k++) { m[k][0] = r[0][k] * P[0][0] - r[2][k] * aim; m[k][1] = r[1][k] * P[1][0] - (group === null ? r[2][k] * 0.06 : 0); m[k][2] = -r[2][k] * 0.1; m[k][3] = -r[2][k]; }
    const z = zoom.far - t[2];
    const lift = group === null ? 0.06 : 0;
    m[3] = [t[0] * P[0][0] + aim * z, t[1] * P[1][0] + lift * z, z * 0.1, z];
    view = new Float32Array(m.flat());
    view.zoom = f * narrow;
    shown = place.map(([x, y, q]) => { const w = m[0][3] * x + m[1][3] * y + m[2][3] * q + m[3][3], X = m[0][0] * x + m[1][0] * y + m[2][0] * q + m[3][0], Y = m[0][1] * x + m[1][1] * y + m[2][1] * q + m[3][1]; return [(X / w * 0.5 + 0.5) * wide, (0.5 - (Y / w) * 0.5) * high, w, (f * narrow * high * 0.5) / w]; });
  }
  const spot = ([x, y, q]) => { const m = view, w = m[3] * x + m[7] * y + m[11] * q + m[15]; return [((m[0] * x + m[4] * y + m[8] * q + m[12]) / w * 0.5 + 0.5) * wide, (0.5 - ((m[1] * x + m[5] * y + m[9] * q + m[13]) / w) * 0.5) * high, w]; };

  function fibres() {
    const made = [], point = over >= 0 ? over : kept;
    const line = (a, b, tint, much, thick, fast = 0, from = 0, to = 1) => made.push(...a, thick, ...b, fast, ...tint, much, from, to);
    const bent = (a, b, lift, tint, much, thick, fast) => {
      const mid = [0, 1, 2].map((k) => (a[k] + b[k]) * 0.34 + (k === 1 ? lift : 0)), on = (t) => [0, 1, 2].map((k) => (1 - t) ** 2 * a[k] + 2 * (1 - t) * t * mid[k] + t * t * b[k]);
      for (let i = 0; i < 12; i++) line(on(i / 12), on((i + 1) / 12), tint, much, thick, fast, i / 12, (i + 1) / 12);
    };
    const quiet = point >= 0 || group !== null;
    for (const [key, count] of bundles) {
      const [a, b] = key.split(" "), chosen = group !== null && (a === group || b === group);
      if ((a === RING || b === RING) && !chosen) continue;
      if (quiet && !chosen) continue;
      bent(middle.get(a), middle.get(b), 0.1, lime, chosen ? 0.09 + Math.min(0.2, count * 0.006) : 0.02 + Math.min(0.12, count * 0.004), chosen ? 2.6 : 1.9, chosen ? 0.22 : 0.06);
    }
    nodes.forEach((node, i) => {
      const hub = hubs.get(node.group);
      if (i === hub || gone(i) || node.group === RING) return;
      line(place[hub], place[i], paint.get(node.group), quiet && node.group !== group ? 0.05 : 0.2, 1.3);
    });
    if (group !== null && point < 0) for (let a = 0; a < nodes.length; a++) if (nodes[a].group === group) for (const b of beside[a]) if (a < b && nodes[b].group === group) line(place[a], place[b], paint.get(group), 0.22, 1.2);
    if (point >= 0) for (const b of beside[point]) if (!gone(b)) (nodes[b].group === nodes[point].group ? line(place[point], place[b], lime, 0.75, 2.2, 0.5) : bent(place[point], place[b], 0.06, lime, 0.5, 2, 0.5));
    return new Float32Array(made);
  }

  function name() {
    const sharp = words.width / wide;
    wipe(pen);
    pen.setTransform(sharp, 0, 0, sharp, 0, 0);
    pen.textAlign = "center";
    pen.textBaseline = "middle";
    pen.lineJoin = "round";
    const family = getComputedStyle(words).fontFamily, taken = [], point = over >= 0 ? over : kept;
    // Gives back whether there was room for it.
    const write = (says, x, y, font, strong = 1) => {
      pen.font = `${font} ${family}`;
      const half = pen.measureText(says).width / 2 + 4, tall = parseInt(font.split(" ")[1], 10) * 0.7 + 2, box = [x - half, y - tall, x + half, y + tall];
      if (box[0] < 2 || box[2] > wide - 2 || taken.some((t) => box[0] < t[2] && box[2] > t[0] && box[1] < t[3] && box[3] > t[1])) return false;
      taken.push(box);
      pen.globalAlpha = strong;
      pen.lineWidth = 5;
      pen.strokeStyle = ground;
      pen.fillStyle = ink;
      pen.strokeText(says, x, y);
      pen.fillText(says, x, y);
      return true;
    };
    if (point >= 0) {
      const some = [point, ...[...beside[point]].filter((i) => !gone(i)).sort((a, b) => beside[b].size - beside[a].size).slice(0, wide < 600 ? 5 : 16)];
      for (const i of some) write(nodes[i].title, shown[i][0], shown[i][1] - size(i) * shown[i][3] - 12, i === point ? "800 16px" : "600 13px");
      return;
    }
    if (group !== null) { for (const i of nodes.map((_, i) => i).filter((i) => nodes[i].group === group).sort((a, b) => beside[b].size - beside[a].size)) write(nodes[i].title, shown[i][0], shown[i][1] - size(i) * shown[i][3] - 11, i === hubs.get(group) ? "800 17px" : "600 13px"); return; }
    for (const title of [...names].sort((a, b) => spot(middle.get(a))[2] - spot(middle.get(b))[2])) {
      if (title === RING && gone(hubs.get(RING))) continue;
      const [x, y, w] = spot(middle.get(title)), up = ((title === RING ? 0.12 : reach.get(title)) * view.zoom * high * 0.5) / w;
      // Above its cluster, or else the next place where no other name is.
      const font = `800 ${wide < 600 ? 13 : 17}px`, strong = Math.max(0.6, Math.min(1, 1.9 - w * 0.3));
      for (const [dx, dy] of [[0, -up - 12], [0, up + 12], [0, -up * 0.55], [up * 0.9, -up * 0.8], [-up * 0.9, -up * 0.8], [0, 0]]) if (write(called(title), x + dx, y + dy, font, strong)) break;
    }
  }

  function paintAll(now) {
    frame = 0;
    const passed = Math.min(50, now - before);
    before = now;
    if (!drag && over < 0 && !still.matches) turn += passed * 0.00008;
    const ease = still.matches ? 1 : 1 - Math.exp(-passed * 0.005);
    zoom.far += (zoom.goal - zoom.far) * ease;
    for (let k = 0; k < 3; k++) zoom.at[k] += (zoom.to[k] - zoom.at[k]) * ease;
    look();
    const point = over >= 0 ? over : kept, lit = (i) => (point >= 0 ? i === point || beside[point].has(i) : group === null || nodes[i].group === group);
    nodes.forEach((_, i) => { glow[i] += ((i === point ? 1.5 : lit(i) ? (point >= 0 || group !== null ? 0.9 : 0.4) : 0) - glow[i]) * ease * 2; here[i] += ((gone(i) ? 0 : lit(i) ? 1 : 0.22) - here[i]) * ease * 2; });
    const stones = nodes.map((_, i) => i).filter((i) => here[i] > 0.02).sort((a, b) => shown[b][2] - shown[a][2]).flatMap((i) => [...place[i], size(i) * (i === point ? 1.3 : 1) * view.zoom, ...paint.get(nodes[i].group), 1, glow[i], Math.min(1, here[i])]);
    const haze = names.filter((title) => title !== RING).flatMap((title) => [...middle.get(title), reach.get(title) * 2.3 * view.zoom, ...paint.get(title), (group === null ? 0.15 : title === group ? 0.22 : 0.05) * (day() ? 0.7 : 1)]);
    haze.push(0, 0, 0, 1.5 * view.zoom, ...lime, day() ? 0.05 : 0.07);
    draw({ view, day: day(), time: still.matches ? 0 : now / 1000, haze: new Float32Array(haze), fibres: fibres(), stones: new Float32Array(stones) });
    name();
    if (!still.matches || drag || Math.abs(zoom.goal - zoom.far) > 0.01) next();
  }
  const next = () => { if (!frame && seen && !document.hidden) frame = requestAnimationFrame(paintAll); };

  const under = (event) => {
    const box = canvas.getBoundingClientRect(), [x, y] = [event.clientX - box.left, event.clientY - box.top];
    let [best, least] = [-1, event.pointerType === "touch" ? 26 : 13];
    shown.forEach(([a, b, w, scale], i) => { if (gone(i)) return; const far = Math.hypot(a - x, b - y) - size(i) * scale + w * 1.5; if (far < least) [best, least] = [i, far]; });
    return best;
  };
  function tell(i) {
    card.hidden = i < 0;
    if (i < 0) return;
    const node = nodes[i];
    card.querySelector("p").textContent = `${node.group}, ${beside[i].size} ways`;
    card.querySelector("h2").textContent = node.title;
    card.querySelector("h2 + p").textContent = node.text ?? "";
    const link = card.querySelector("a");
    link.hidden = !node.url;
    if (node.url) link.href = node.url;
  }
  function choose(name) {
    group = group === name ? null : name;
    kept = -1;
    tell(-1);
    for (const other of buttons) other.setAttribute("aria-pressed", String(other.dataset.group === group));
    zoom.goal = group === null ? HOME : group === RING ? HOME + 0.3 : 1.25 + reach.get(group) * 1.6;
    zoom.to = group === null || group === RING ? [0, 0, 0] : middle.get(group);
    if (still.matches) Object.assign(zoom, { far: zoom.goal, at: [...zoom.to] });
    next();
  }
  words.addEventListener("pointermove", (event) => {
    if (drag) {
      turn -= (event.clientX - drag.x) * 0.006;
      nod = Math.max(-0.2, Math.min(1.4, nod + (event.clientY - drag.y) * 0.005));
      drag.walked += Math.abs(event.clientX - drag.x) + Math.abs(event.clientY - drag.y);
      Object.assign(drag, { x: event.clientX, y: event.clientY });
      return next();
    }
    if (event.pointerType === "touch") return;
    const found = under(event);
    if (found === over) return;
    over = found;
    words.style.cursor = over >= 0 ? "pointer" : "grab";
    tell(over >= 0 ? over : kept);
    next();
  });
  words.addEventListener("pointerdown", (event) => {
    drag = { x: event.clientX, y: event.clientY, walked: 0 };
    words.setPointerCapture(event.pointerId);
  });
  words.addEventListener("pointerup", (event) => {
    if (drag && drag.walked < 6) {
      const found = under(event);
      // The middle of a cluster opens it.
      if (found >= 0 && group === null && found === hubs.get(nodes[found].group)) choose(nodes[found].group);
      else if (found < 0 && group !== null && kept < 0) choose(group);
      else { kept = found === kept ? -1 : found; tell(kept); }
    }
    drag = null;
    next();
  });
  words.addEventListener("pointercancel", () => (drag = null));
  words.addEventListener("pointerleave", () => { if (!drag) { over = -1; tell(kept); next(); } });
  for (const button of buttons) button.addEventListener("click", () => choose(button.dataset.group));
  aside?.addEventListener("change", next);
  document.addEventListener("theme", () => { dress(); next(); });
  document.addEventListener("visibilitychange", next);
  new ResizeObserver(measure).observe(canvas);
  new IntersectionObserver(([entry]) => { seen = entry.isIntersecting; next(); }).observe(canvas);
  dress();
  document.fonts?.ready.then(next);
  measure();
}
