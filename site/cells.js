// A grid of cells behind a head or a section, lying on a field of heat (heat.js). Where it is warm a cell opens, turns and glows.

import { sharpness, wipe } from "./canvas.js";
import { Heat, beats, behind, tone } from "./heat.js";
import { number } from "./tokens.js";

export function cells(box) {
  const canvas = behind(box);
  const pen = canvas.getContext("2d");
  const heat = new Heat(box, { much: () => 0.5, clear: 0.34 });
  const size = number("cell");
  let sharp = 1;
  function measure() {
    sharp = sharpness();
    canvas.width = Math.round(box.clientWidth * sharp);
    canvas.height = Math.round(box.clientHeight * sharp);
    heat.measure();
  }
  beats(box, () => {
    heat.step();
    wipe(pen);
    pen.setTransform(1, 0, 0, 1, 0, 0);
    pen.imageSmoothingQuality = "high";
    pen.drawImage(heat.paint(), 0, 0, canvas.width, canvas.height);
    for (let y = size / 2; y < box.clientHeight + size; y += size) {
      for (let x = size / 2; x < box.clientWidth + size; x += size) {
        const warm = heat.at(x, y);
        if (warm < 0.07) continue;
        const side = 2 + Math.min(1, warm * 1.25) * (size - 14);
        pen.setTransform(sharp, 0, 0, sharp, x * sharp, y * sharp);
        pen.rotate(Math.min(1, warm * 1.15) * Math.PI * 0.5);
        pen.strokeStyle = tone(Math.min(1, warm + 0.3));
        pen.globalAlpha = Math.min(1, 0.12 + warm * 0.75) * heat.shown(x, y);
        pen.strokeRect(-side / 2, -side / 2, side, side);
        if (warm > 0.55) {
          pen.fillStyle = tone(warm);
          pen.globalAlpha = (warm - 0.55) * 0.9;
          pen.fillRect(-side / 2, -side / 2, side, side);
        }
        pen.globalAlpha = 1;
      }
    }
  }, measure);
}
