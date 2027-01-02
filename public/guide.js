// What the documentation does beyond showing text. The pages read well without this file, and it loads the search, the filter
// and the ornaments only where and when they are used.

import { colour } from "./colour.js";
import { copies } from "./frame.js";

const $ = (selector) => document.querySelector(selector);
const all = (selector) => document.querySelectorAll(selector);

/** Says something to a screen reader. */
const told = document.body.appendChild(Object.assign(document.createElement("p"), { className: "hide" }));
told.setAttribute("role", "status");

/** Colours a program, and gives it a copy button. Lines that are marked keep their mark. */
function dress(pre) {
  const code = pre.querySelector("code");
  const text = code.textContent;
  const marks = [...code.querySelectorAll(".was, .now")].map((line) => [line.className, line.textContent]);
  colour(code);
  if (marks.length) {
    const lines = code.innerHTML.split("\n");
    const plain = text.split("\n");
    let from = 0;
    for (const [look, line] of marks) {
      const at = plain.indexOf(line, from);
      lines[at] = `<span class="${look}">${lines[at]}</span>`;
      from = at + 1;
    }
    code.innerHTML = lines.join("\n");
  }
  if (pre.parentElement.classList.contains("code")) {
    const button = Object.assign(document.createElement("button"), { type: "button", className: "button deep small copy", textContent: "Copy" });
    copies(button, () => text);
    pre.after(button);
  }
  // Only what scrolls needs a stop of the keyboard.
  if (pre.scrollWidth <= pre.clientWidth && pre.scrollHeight <= pre.clientHeight) pre.removeAttribute("tabindex");
}

/** A long page has a hundred programs, so each one is dressed when it comes near. */
function programs() {
  const waiting = new Set(all("pre:has(> code)"));
  const near = new IntersectionObserver((entries) => {
    for (const { target, isIntersecting } of entries) if (isIntersecting) once(target);
  }, { rootMargin: "600px" });
  const once = (pre) => {
    near.unobserve(pre);
    if (waiting.delete(pre)) dress(pre);
  };
  for (const pre of waiting) near.observe(pre);
}

/** A heading is a link to itself. A click also copies the address. */
function anchors() {
  document.addEventListener("click", async (event) => {
    const link = event.target.closest(".anchor");
    if (!link || event.ctrlKey || event.metaKey || event.shiftKey) return;
    try {
      await navigator.clipboard.writeText(link.href);
    } catch {
      return;
    }
    link.classList.add("copied");
    told.textContent = "Link copied";
    setTimeout(() => {
      link.classList.remove("copied");
      told.textContent = "";
    }, 1600);
  });
}

/** Marks the heading that is being read in the list beside the text. */
function whereabouts() {
  const list = $(".here");
  if (!list) return;
  const links = [...list.querySelectorAll("a")];
  const heads = links.map((link) => document.getElementById(decodeURIComponent(link.hash.slice(1))));
  let shown = null;
  let frame = 0;
  const mark = () => {
    frame = 0;
    const end = innerHeight + scrollY >= document.documentElement.scrollHeight - 2;
    // The headings are in order, so the place is found by halves.
    let low = 0, high = heads.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (heads[middle].getBoundingClientRect().top < 140) low = middle + 1;
      else high = middle;
    }
    const link = links[end ? links.length - 1 : low - 1] ?? null;
    if (link === shown) return;
    shown?.removeAttribute("aria-current");
    for (const item of list.querySelectorAll(".now")) item.classList.remove("now");
    shown = link;
    if (!link) return;
    link.setAttribute("aria-current", "location");
    for (let item = link.closest("li"); item; item = item.parentElement.closest("li")) item.classList.add("now");
    const top = link.offsetTop - list.offsetTop;
    if (list.scrollHeight > list.clientHeight && (top < list.scrollTop + 60 || top > list.scrollTop + list.clientHeight - 60)) list.scrollTop = top - list.clientHeight / 2;
  };
  addEventListener("scroll", () => (frame ||= requestAnimationFrame(mark)), { passive: true });
  mark();
}

/** The list of all pages: what somebody types narrows it, and a group that was closed stays closed. */
function pages() {
  const list = $("#pages");
  const field = $("#sift");
  const groups = [...list.querySelectorAll("details")];
  const items = [...list.querySelectorAll("li[data-words]")].map((item) => [item, `${item.textContent} ${item.dataset.words}`.toLowerCase()]);
  const closed = new Set((sessionStorage.getItem("closed") ?? "").split(" ").filter(Boolean));
  for (const group of groups) {
    group.open = !closed.has(group.dataset.id) || Boolean(group.querySelector("[aria-current]"));
    group.firstElementChild.addEventListener("click", () => {
      closed[group.open ? "add" : "delete"](group.dataset.id);
      sessionStorage.setItem("closed", [...closed].join(" "));
    });
  }
  field.addEventListener("input", () => {
    const typed = field.value.toLowerCase().split(/\s+/).filter(Boolean);
    let shown = 0;
    for (const [item, words] of items) {
      item.hidden = !typed.every((word) => words.includes(word));
      if (!item.hidden) shown++;
    }
    for (const group of groups) {
      group.hidden = !group.querySelector("li:not([hidden])");
      if (typed.length) group.open = true;
    }
    list.querySelector(".nowhere").hidden = shown > 0;
  });
  field.addEventListener("keydown", (event) => {
    const first = list.querySelector("details:not([hidden]) li:not([hidden]) a");
    if (event.key === "Enter" && field.value && first) first.click();
  });
  list.querySelector(".nowhere button").addEventListener("click", async () => (await import("./search.js")).open(field.value));
  // A link to a place on this page closes the drawer.
  list.addEventListener("click", (event) => { if (event.target.closest('a[href^="#"]') && list.matches(":popover-open")) list.hidePopover(); });
  /** The page that is open is in view, without moving the page itself. */
  const show = () => {
    const now = list.querySelector("[aria-current]");
    if (now && (now.offsetTop > list.clientHeight - 80)) list.scrollTop = now.offsetTop - list.clientHeight / 3;
  };
  list.addEventListener("toggle", show);
  show();
}

/** What is on this page is open where there is room beside the text. */
function unfold() {
  const fold = $(".here .fold");
  if (!fold) return;
  const wide = matchMedia("(min-width: 64.01rem)");
  const fit = () => {
    fold.open = wide.matches;
    fold.firstElementChild.tabIndex = wide.matches ? -1 : 0;
  };
  wide.addEventListener("change", fit);
  fit();
}

/** On the start page: a code leads to its explanation. */
$("#jump")?.addEventListener("submit", (event) => {
  event.preventDefault();
  const code = new FormData(event.target).get("code").trim();
  const [, phase, number] = /^([bjr])(\d{1,3})$/i.exec(code) ?? [];
  location.href = phase ? `errors#${phase.toLowerCase()}${number.padStart(3, "0")}` : `errors?find=${encodeURIComponent(code)}`;
});

/** What is only there to be looked at comes last. */
function ornaments() {
  if ($("[data-runes]")) import("./runes.js").then((runes) => runes.inscribe());
  if ($(".tide")) import("./ascii.js").then(({ tide }) => all(".tide").forEach(tide));
}

if ($(".filter")) import("./filter.js").then((filter) => filter.start($(".filter")));
programs();
anchors();
pages();
unfold();
whereabouts();
if (document.readyState === "complete") ornaments();
else addEventListener("load", ornaments);
