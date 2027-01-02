// The loop over the still at the top of a page. It is fetched when the page has come to rest and the picture can be seen, plays as
// long as it is seen, and never for people who want less motion or fewer bytes.

import { still } from "./heat.js";

export function art() {
  if (still.matches || navigator.connection?.saveData) return;
  const narrow = matchMedia("(max-width: 54rem)").matches;
  const begin = () => {
    for (const picture of document.querySelectorAll(".art")) {
      const from = narrow ? picture.dataset.phone : picture.dataset.wide;
      if (!from) continue;
      let film = null;
      const make = () => {
        film = Object.assign(document.createElement("video"), { muted: true, loop: true, playsInline: true, src: from });
        film.setAttribute("aria-hidden", "true");
        film.disablePictureInPicture = true;
        film.addEventListener("playing", () => film.classList.add("plays"), { once: true });
        picture.append(film);
      };
      // The picture of the other theme is never seen, until somebody switches.
      new IntersectionObserver(([entry]) => {
        if (!entry.isIntersecting) return film?.pause();
        if (!film) make();
        film.play().catch(() => {});
      }).observe(picture);
    }
  };
  const idle = window.requestIdleCallback ?? ((then) => setTimeout(then, 600));
  if (document.readyState === "complete") idle(begin);
  else addEventListener("load", () => idle(begin), { once: true });
}
