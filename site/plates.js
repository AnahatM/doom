// Draws a diagram of glass with plain lines and fills, where there is no graphics card. It takes what glass.js takes and gives back
// the same, so a diagram has all its parts, signs and lines everywhere.

import { OUTLINES } from "./glass.js";

const mix = (colour, much) => `rgb(${colour.map((v) => Math.round(v * 255)).join(" ")} / ${much})`;

export function plates() {
  const canvas = document.createElement("canvas");
  const pen = canvas.getContext("2d");
  function outline(points, shrink = 1) {
    pen.beginPath();
    for (const [x, y] of points) pen.lineTo(x * shrink, -y * shrink);
    pen.closePath();
  }
  function draw(scene, sharp) {
    const [w, h] = scene.size, high = Math.ceil(h * sharp);
    if (canvas.width < w * sharp || canvas.height !== high) { canvas.width = Math.max(canvas.width, Math.ceil(w * sharp)); canvas.height = high; }
    pen.setTransform(1, 0, 0, 1, 0, 0);
    pen.clearRect(0, 0, canvas.width, canvas.height);
    pen.lineJoin = pen.lineCap = "round";
    for (const f of scene.fibres) {
      if (!f.points?.length) continue;
      const last = Math.max(1, Math.round((f.points.length - 1) * (f.ends ?? 1)));
      pen.setTransform(sharp, 0, 0, sharp, 0, 0);
      for (const [wide, colour] of [[5, mix(scene.day ? [0.72, 0.8, 0.72] : [0.1, 0.2, 0.12], 1)], [1.8, mix(f.tone, 0.35 + f.lit * 0.65)]]) {
        pen.beginPath();
        for (const [x, y] of f.points.slice(0, last + 1)) pen.lineTo(x, y);
        pen.lineWidth = wide;
        pen.strokeStyle = colour;
        pen.stroke();
      }
      for (const at of f.pulses) {
        if (at < 0 || at > (f.ends ?? 1)) continue;
        const [x, y] = f.points[Math.round(at * (f.points.length - 1))];
        pen.beginPath();
        pen.arc(x, y, 4, 0, 7);
        pen.fillStyle = mix(f.tone, 1);
        pen.fill();
      }
    }
    for (const b of scene.bodies) {
      if (b.shown < 0.02) continue;
      const points = OUTLINES[b.kind](b.w / 2, b.h / 2), night = !scene.day;
      pen.setTransform(sharp, 0, 0, sharp, b.x * sharp, (b.y - b.lift * 3) * sharp);
      pen.globalAlpha = b.shown;
      outline(points);
      pen.fillStyle = night ? "rgb(6 22 13)" : "rgb(250 254 244)";
      pen.fill();
      const fill = pen.createLinearGradient(0, -b.h / 2, b.w * 0.2, b.h / 2);
      fill.addColorStop(0, mix(b.tone, (night ? 0.3 : 0.2) * (1 - b.dark * 0.6) + b.lit * 0.25));
      fill.addColorStop(1, mix(b.tone, 0.06 + b.lit * 0.14));
      pen.fillStyle = fill;
      pen.fill();
      pen.lineWidth = 1.5;
      pen.strokeStyle = mix(b.tone, 0.75);
      pen.stroke();
      if (Math.min(b.w, b.h) > 30) {
        const edge = 1 - 9 / Math.min(b.w, b.h);
        pen.save();
        pen.scale(1 - 9 / b.w, edge);
        outline(points);
        pen.restore();
        pen.lineWidth = 1;
        pen.strokeStyle = night ? "rgb(240 255 220 / 0.16)" : "rgb(255 255 255 / 0.9)";
        pen.stroke();
      }
      if (b.strokes) {
        pen.beginPath();
        for (let i = 0; i < b.strokes.length; i += 4) { pen.moveTo(b.strokes[i], b.strokes[i + 1]); pen.lineTo(b.strokes[i + 2], b.strokes[i + 3]); }
        pen.lineWidth = b.thick * 2;
        pen.strokeStyle = mix(b.ink, 0.55 + Math.min(0.45, b.lit * 0.6));
        pen.stroke();
      }
      pen.globalAlpha = 1;
    }
    return canvas;
  }
  return { draw, ready: () => true };
}
