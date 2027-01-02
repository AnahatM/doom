// Where words stand on something that moves. What is drawn there asks for these places and grows calm around them by itself, so
// that no layer, and no edge of one, lies between the words and the picture.

/** [left, top, width, height] on the screen of each part of `.calm` that can be seen or is near, at most so many. */
export function places(within, most, reach) {
  const found = [];
  for (const part of within.querySelectorAll(".calm > *, .calm:not(:has(> *))")) {
    const box = part.getBoundingClientRect();
    if (!box.width || box.bottom < -reach || box.top > innerHeight + reach) continue;
    found.push([box.left, box.top, box.width, box.height]);
    if (found.length === most) break;
  }
  return found;
}

/** How calm a place is, from 0 (far from all words) to 1 (at them). The curve has no corner at either end. */
export function calm(x, y, words, reach) {
  let loud = 1;
  for (const [left, top, wide, high] of words) {
    const near = Math.max(0, 1 - Math.hypot(Math.max(left - x, 0, x - left - wide), Math.max(top - y, 0, y - top - high)) / reach);
    loud *= 1 - near * near * near * (near * (near * 6 - 15) + 10);
  }
  return 1 - loud;
}
