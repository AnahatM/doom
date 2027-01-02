// What every drawing on a canvas needs: how many pixels it has for one of the page, and an empty start for each picture.

/** Below 1 when the browser is zoomed out, so nobody may take the pixels of the canvas for those of the page. */
export const sharpness = (most = 2) => Math.min(most, devicePixelRatio || 1);

/** Empties all of a canvas, whatever its drawing was scaled by. */
export function wipe(pen) {
  pen.save();
  pen.setTransform(1, 0, 0, 1, 0, 0);
  pen.clearRect(0, 0, pen.canvas.width, pen.canvas.height);
  pen.restore();
}
