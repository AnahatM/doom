// What every page does, whatever is on it: the panels of the bar, day and night, the search, and the name at the foot.

import { copies, wire } from "./copy.js";
import { menu } from "./menu.js";
import { moved } from "./moved.js";
import { tabs } from "./tabs.js";
import { touch } from "./touch.js";

const $ = (selector) => document.querySelector(selector);

/** Does something once, when an element comes into view, or so much earlier. */
export function near(element, then, before = "400px") {
  if (!element) return;
  new IntersectionObserver(([entry], watcher) => {
    if (!entry.isIntersecting) return;
    watcher.disconnect();
    then(element);
  }, { rootMargin: before }).observe(element);
}

/** The panels below the words of the bar. They open under the pointer, with a click and with the keyboard. */
function panels() {
  const menu = $("#menu");
  const wide = matchMedia("(min-width: 52.01rem)");
  const words = [...menu.querySelectorAll(".lid")];
  const buttons = words.filter((word) => word.matches("button"));
  const marker = menu.querySelector("i");
  let over = null;
  let waiting;

  /** The light rests at the word that is open, or under the pointer, or where this page belongs. */
  function rest() {
    const shown = buttons.find((b) => b.getAttribute("aria-expanded") === "true") ?? over ?? menu.querySelector(".lid:is([aria-current], [data-here])");
    marker.style.setProperty("--shown", shown ? 1 : 0);
    if (!shown) return;
    marker.style.setProperty("--left", `${shown.parentElement.offsetLeft}px`);
    marker.style.setProperty("--wide", `${shown.offsetWidth}px`);
  }
  function open(button, on = true) {
    clearTimeout(waiting);
    for (const other of buttons) other.setAttribute("aria-expanded", String(other === button && on));
    rest();
  }
  const soon = (then, wait) => {
    clearTimeout(waiting);
    waiting = setTimeout(then, wait);
  };

  for (const word of words) {
    const head = word.parentElement;
    word.addEventListener("pointerenter", () => { over = word; rest(); });
    word.addEventListener("pointerleave", () => { over = null; rest(); });
    if (!word.matches("button")) continue;
    let byPointer = false;
    head.addEventListener("pointerenter", (event) => {
      if (event.pointerType !== "mouse" || !wide.matches) return;
      const already = buttons.some((b) => b.getAttribute("aria-expanded") === "true");
      soon(() => { byPointer = true; open(word); setTimeout(() => (byPointer = false), 300); }, already ? 0 : 90);
    });
    head.addEventListener("pointerleave", (event) => {
      if (event.pointerType === "mouse" && wide.matches) soon(() => open(null), 200);
    });
    word.addEventListener("click", () => {
      // Whoever points and clicks at once wants it open, not open and shut again.
      if (byPointer) return;
      open(word, word.getAttribute("aria-expanded") !== "true");
    });
    head.addEventListener("keydown", (event) => {
      const links = [...head.querySelectorAll(".drop a")];
      const at = links.indexOf(document.activeElement);
      if (event.key === "Escape" && wide.matches && word.getAttribute("aria-expanded") === "true") {
        event.preventDefault();
        open(null);
        word.focus();
      } else if (event.key === "ArrowDown" || (event.key === "ArrowUp" && at >= 0)) {
        event.preventDefault();
        if (at < 0) open(word);
        // A panel that was hidden takes the focus only after it is shown.
        const next = at + (event.key === "ArrowDown" ? 1 : -1);
        requestAnimationFrame(() => (next < 0 ? word : links[Math.min(next, links.length - 1)]).focus());
      }
    });
    head.addEventListener("focusout", (event) => {
      if (wide.matches && !head.contains(event.relatedTarget) && !head.matches(":hover")) open(null);
    });
  }
  menu.addEventListener("keydown", (event) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!step || !wide.matches) return;
    const at = words.indexOf(document.activeElement.closest(".head")?.querySelector(".lid"));
    event.preventDefault();
    words[(at + step + words.length) % words.length].focus();
  });
  document.addEventListener("pointerdown", (event) => { if (wide.matches && !menu.contains(event.target)) open(null); });
  wide.addEventListener("change", () => { open(null); if (menu.matches(":popover-open")) menu.hidePopover(); });
  // A link to a place on this page closes the menu of the phone.
  menu.addEventListener("click", (event) => { if (event.target.closest("a") && menu.matches(":popover-open")) menu.hidePopover(); });
  // It tells the first size too, once the page is laid out. Asking for one here would hold up everything else.
  const sizes = new ResizeObserver(rest);
  for (const word of words) sizes.observe(word);
}

/** What is wider than its place says so: it fades out at the side where it goes on, until somebody has scrolled there. */
function overflow() {
  const WIDE = ".code pre, .sheet pre, .scroll, .case pre, .tabs, .filter fieldset div, .jumps, .deck, .works pre, .attacks";
  const tell = (box) => box.classList.toggle("goes-on", box.scrollWidth - box.clientWidth - box.scrollLeft > 4);
  const size = new ResizeObserver((entries) => entries.forEach(({ target }) => tell(target)));
  for (const box of document.querySelectorAll(WIDE)) {
    size.observe(box);
    box.addEventListener("scroll", () => tell(box), { passive: true });
  }
}

/** The line below the bar shows how far down the page somebody is. */
function progress() {
  const read = $(".bar .read");
  const show = () => read.style.setProperty("--read", (scrollY / Math.max(1, document.documentElement.scrollHeight - innerHeight)).toFixed(4));
  addEventListener("scroll", show, { passive: true });
  show();
}

function day() {
  const button = $("#turn");
  const name = () => button.setAttribute("aria-label", document.documentElement.dataset.theme === "light" ? "Change to dark" : "Change to light");
  button.addEventListener("click", () => document.documentElement.turn());
  document.addEventListener("theme", name);
  name();
}

/** The search is a module of its own, and is fetched when somebody reaches for it. */
function seeking() {
  const load = () => import("./search.js");
  const field = $("[data-search]");
  const open = async () => (await load()).open();
  const shown = () => field && field.getBoundingClientRect().bottom > 0;
  if (field) {
    const ready = load().then((search) => search.settle(field));
    ready.catch(() => {});
  }
  // A page that has the search in its text uses that one, while it can be seen.
  const go = () => (shown() ? field.querySelector("input").focus() : open());
  $("#seek").addEventListener("click", go);
  for (const kind of ["pointerenter", "focus"]) $("#seek").addEventListener(kind, () => load().then((search) => search.fetched()), { once: true });
  if (!field && new URLSearchParams(location.search).has("q")) open();
  addEventListener("keydown", (event) => {
    const command = (event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "k";
    const typing = event.target.closest?.("input, textarea, select, [contenteditable]");
    const slash = event.key === "/" && !event.ctrlKey && !event.metaKey && !event.altKey && !typing;
    if (!command && !slash) return;
    event.preventDefault();
    go();
  });
}

moved();
wire();
overflow();
tabs();
panels();
menu();
progress();
day();
seeking();
touch();
near($(".foot"), async (foot_) => {
  const { foot, decode } = await import("./glyphs.js");
  foot(foot_, $("#carved-name"));
  decode($(".last"));
}, "300px");
for (const box of document.querySelectorAll("[data-cells]")) near(box, async () => (await import("./cells.js")).cells(box));

export { copies };
