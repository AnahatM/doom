// The name at the foot of every page: four letters of thick glass that stand in front of the field of heat. They have a side, a
// bright rim towards the light and a dark hollow around them, and the heat of the field glows inside of them far stronger than
// around them. glyphs.js says when to draw.

import { sharpness, wipe } from "./canvas.js";
import { ALPHABET, rune } from "./runes.js";
import { colour } from "./tokens.js";

const [WIDE, HIGH] = [358, 100];
// How far the side of the letters goes down and to the right, and how much room the hollow needs around them (foot.css).
const DEEP = 5;
const ROOM = 26;
// The heat in the glass is made of round spots of this size that melt into each other.
const SPOT = 9;

export function name(holder, box, heat) {
  const canvas = document.createElement("canvas");
  const pen = canvas.getContext("2d");
  const drawing = holder.querySelector("svg > g");
  if (!pen || !drawing) return null;
  // The letters as they stand in the page, so their shape has one home.
  const shape = new Path2D();
  const [left, top, large] = drawing.getAttribute("transform").match(/-?[\d.]+/g).map(Number);
  for (const path of drawing.querySelectorAll("path")) {
    const [x, y] = path.getAttribute("transform").match(/-?[\d.]+/g).map(Number);
    shape.addPath(new Path2D(path.getAttribute("d")), new DOMMatrix([large, 0, 0, large, left + x * large, top + y * large]));
  }
  let [scale, unit, runes, from, paint] = [1, 1, [], [0, 0], {}];
  // What never moves is drawn once: the hollow with the side of the letters, the rims, and one spot of heat.
  const [under, over, spot] = Array.from({ length: 3 }, () => document.createElement("canvas"));
  holder.append(canvas);
  holder.classList.add("lit");

  const ready = (context) => {
    context.setTransform(scale, 0, 0, scale, ROOM * scale, ROOM * scale);
    wipe(context);
  };
  function measure() {
    unit = holder.clientWidth / WIDE;
    scale = unit * sharpness();
    for (const sheet of [canvas, under, over]) {
      sheet.width = Math.round((WIDE + 2 * ROOM) * scale);
      sheet.height = Math.round((HIGH + 2 * ROOM) * scale);
    }
    const [own, all] = [holder.getBoundingClientRect(), box.getBoundingClientRect()];
    from = [own.left - all.left, own.top - all.top];
    paint = Object.fromEntries(["top", "foot", "rune", "hot", "rim", "shade", "side", "hollow"].map((part) => [part, colour(`name-${part}`)]));
    const step = Math.max(WIDE / 62, 26 / unit);
    runes = [];
    for (let y = step / 2, row = 0; y < HIGH; y += step, row++) {
      for (let x = step / 2 + (row % 2) * step * 0.3, i = 0; x < WIDE; x += step, i++) runes.push([x, y, ALPHABET[(i * 7 + row * 11 + ((i * row) % 5)) % ALPHABET.length], step * 0.5]);
    }
    below();
    rims();
    spot.width = spot.height = 64;
    const c = spot.getContext("2d");
    const glow = c.createRadialGradient(32, 32, 0, 32, 32, 32);
    glow.addColorStop(0, paint.hot);
    glow.addColorStop(1, paint.hot.replace(/^rgb\(|^rgba\(/, "rgba(").replace(/(?:, *[\d.]+)?\)$/, (end) => (paint.hot.startsWith("rgba") ? ", 0)" : `${end.slice(0, -1)}, 0)`)));
    c.fillStyle = glow;
    c.fillRect(0, 0, 64, 64);
  }
  function below() {
    const pen_ = under.getContext("2d");
    ready(pen_);
    // The hollow is a shadow without an offset, so it has no edge.
    pen_.shadowColor = pen_.fillStyle = paint.hollow;
    for (const wide of [17, 9]) {
      pen_.shadowBlur = wide * scale;
      pen_.fill(shape, "evenodd");
    }
    pen_.shadowColor = "transparent";
    pen_.fillStyle = paint.side;
    for (let i = DEEP * 2; i > 0; i--) {
      pen_.setTransform(scale, 0, 0, scale, (ROOM + i * 0.28) * scale, (ROOM + i * 0.5) * scale);
      pen_.fill(shape, "evenodd");
    }
  }
  function rims() {
    const pen_ = over.getContext("2d");
    ready(pen_);
    pen_.save();
    pen_.clip(shape, "evenodd");
    // Light that goes through the body: slanted bands, as in a thick pane, and a glow that gathers along the inner edges.
    const bands = pen_.createLinearGradient(0, 0, WIDE, HIGH * 1.9);
    for (let i = 0; i <= 24; i++) bands.addColorStop(i / 24, i % 4 === 1 ? paint.hot : paint.hot.replace(/^rgba?\(([\d.]+), ([\d.]+), ([\d.]+).*$/, "rgba($1, $2, $3, 0)"));
    pen_.globalAlpha = 0.34;
    pen_.fillStyle = bands;
    pen_.fillRect(0, 0, WIDE, HIGH);
    pen_.strokeStyle = paint.hot;
    for (const [wide, much] of [[13, 0.1], [8, 0.16], [4.5, 0.26]]) {
      pen_.globalAlpha = much;
      pen_.lineWidth = wide;
      pen_.stroke(shape);
    }
    pen_.globalAlpha = 1;
    pen_.lineWidth = 2.6;
    pen_.strokeStyle = paint.shade;
    pen_.translate(-0.8, -1);
    pen_.stroke(shape);
    pen_.translate(1.4, 1.7);
    pen_.lineWidth = 1.5;
    pen_.strokeStyle = paint.rim;
    pen_.stroke(shape);
    pen_.restore();
    pen_.lineWidth = 0.35;
    pen_.strokeStyle = paint.rim;
    pen_.globalAlpha = 0.5;
    pen_.stroke(shape);
  }
  function draw() {
    if (!canvas.width) return;
    ready(pen);
    pen.drawImage(under, -ROOM, -ROOM, WIDE + 2 * ROOM, HIGH + 2 * ROOM);
    pen.save();
    pen.clip(shape, "evenodd");
    const body = pen.createLinearGradient(0, 0, WIDE * 0.12, HIGH);
    body.addColorStop(0, paint.top);
    body.addColorStop(1, paint.foot);
    pen.fillStyle = body;
    pen.fillRect(0, 0, WIDE, HIGH);
    for (let y = SPOT / 2; y < HIGH; y += SPOT) {
      for (let x = SPOT / 2; x < WIDE; x += SPOT) {
        const warm = heat.at(from[0] + x * unit, from[1] + y * unit);
        if (warm < 0.3) continue;
        pen.globalAlpha = Math.min(0.55, (warm - 0.3) * 0.8);
        pen.drawImage(spot, x - SPOT * 1.5, y - SPOT * 1.5, SPOT * 3, SPOT * 3);
      }
    }
    pen.strokeStyle = paint.rune;
    for (const [x, y, letter, size] of runes) {
      const warm = heat.at(from[0] + x * unit, from[1] + y * unit);
      pen.globalAlpha = 0.4 + Math.min(0.6, warm);
      pen.lineWidth = 0.3 + warm * 0.2;
      pen.beginPath();
      rune(pen, letter, x, y, size * (1 + warm * 0.25));
      pen.stroke();
    }
    pen.restore();
    pen.globalAlpha = 1;
    pen.drawImage(over, -ROOM, -ROOM, WIDE + 2 * ROOM, HIGH + 2 * ROOM);
  }
  return { measure, draw };
}
