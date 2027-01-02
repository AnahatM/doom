// Pictures that play once when somebody sees them, and the small page that two windows share.

import { still } from "./heat.js";

/** A picture waits until it is seen. The pointer plays it again. */
function plays() {
  if (still.matches) return;
  const play = (tile) => {
    tile.classList.remove("waits", "plays");
    void tile.offsetWidth;
    tile.classList.add("plays");
  };
  const watcher = new IntersectionObserver((entries) => {
    for (const { target, isIntersecting } of entries) {
      if (!isIntersecting) continue;
      watcher.unobserve(target);
      play(target);
    }
  }, { threshold: 0.08 });
  for (const tile of document.querySelectorAll("[data-plays]")) {
    tile.classList.add("waits");
    watcher.observe(tile);
    tile.addEventListener("pointerenter", (event) => {
      if (event.pointerType === "mouse" && !tile.classList.contains("waits")) play(tile);
    });
  }
}

/** What one window pins is on both. A text stays a text, as on a page of Doom. */
function twins() {
  const pair = document.querySelector(".twins");
  if (!pair) return;
  pair.addEventListener("submit", (event) => {
    event.preventDefault();
    const field = event.target.elements.text;
    const says = field.value.trim();
    if (!says) return field.focus();
    field.value = "";
    for (const list of pair.querySelectorAll("ul")) {
      const note = document.createElement("li");
      note.textContent = says;
      note.className = "fresh";
      list.prepend(note);
      while (list.children.length > 3) list.lastChild.remove();
    }
  });
}

export function mosaic() {
  plays();
  twins();
}
