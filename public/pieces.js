// The parts that stand on more than one page and do something: programs in colour, the machine step by step, the words with their
// pictures, the value flow, the water and the inscriptions. Each starts only where it is, and shortly before it is seen.

import { colour, doom as coloured } from "./colour.js";
import { near } from "./frame.js";

const $ = (selector) => document.querySelector(selector);
const all = (selector) => document.querySelectorAll(selector);
const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

export function element(name, className, text) {
  const made = document.createElement(name);
  if (className) made.className = className;
  if (text) made.textContent = text;
  return made;
}

/** Three windows, one behind the other. A button or a window brings itself to the front. */
function deck(stage) {
  const windows = [...stage.querySelectorAll("picture")];
  const buttons = [...document.querySelectorAll("[data-window]")];
  const front = (chosen) => {
    windows.forEach((w, i) => (w.dataset.at = (i - chosen + windows.length) % windows.length));
    buttons.forEach((b, i) => b.setAttribute("aria-pressed", String(i === chosen)));
  };
  buttons.forEach((button, i) => button.addEventListener("click", () => {
    front(i);
    // On a telephone the buttons are below the windows.
    stage.scrollIntoView({ block: "nearest" });
  }));
  windows.forEach((window, i) => window.addEventListener("click", () => front(i)));
}

/** Plays the hand-written bytecode, one instruction at a time. The page shows its last step without this. */
function machine(rig) {
  const steps = [...rig.querySelectorAll(".tape li")];
  const stack = rig.querySelector(".stack");
  const end = stack.innerHTML;
  const values = [['"q"', "trusted"], ['"SELECT * FROM users"', "untrusted"], ["[ ]", "trusted"]];
  // What is on the stack after each instruction, newest first.
  const after = [[0], [1], [2, 1]];
  let timer;
  function play() {
    clearTimeout(timer);
    let at = 0;
    rig.classList.add("running");
    rig.classList.remove("doomed");
    stack.replaceChildren();
    const tick = () => {
      steps.forEach((step, i) => step.classList.toggle("now", i === at));
      if (at < after.length) {
        stack.replaceChildren(
          ...after[at].map((v) => {
            const item = element("li", values[v][1] === "untrusted" ? "foreign" : "");
            item.append(element("code", "", values[v][0]), element("b", "", values[v][1]));
            return item;
          }),
        );
        at++;
        timer = setTimeout(tick, 900);
      } else {
        stack.innerHTML = end;
        rig.classList.remove("running");
        rig.classList.add("doomed");
      }
    };
    timer = setTimeout(tick, 250);
  }
  rig.querySelector("#replay").addEventListener("click", play);
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  new IntersectionObserver(([entry], watcher) => {
    if (!entry.isIntersecting) return;
    watcher.disconnect();
    play();
  }, { threshold: 0.5 }).observe(rig);
}

/** The first word of the lexicon is shown in letters, the others in dots. */
function lexicon(list) {
  let show;
  list.addEventListener("chosen", async ({ detail }) => {
    const scene = Number(document.getElementById(detail.getAttribute("aria-controls")).dataset.scene);
    $("#carved").hidden = scene >= 0;
    $("#relic").hidden = scene < 0;
    if (scene < 0) return;
    show ??= import("./relic.js").then(({ relic }) => relic($("#relic")));
    (await show)(scene);
  });
}

/** The great lines are lit word by word as they come up the page. */
function oaths() {
  if (still()) return;
  const lines = [...all(".oath p")].map((line) => {
    line.innerHTML = line.innerHTML.replace(/[^\s<>]+(?![^<]*>)/g, "<i>$&</i>");
    return [line, [...line.querySelectorAll("i")]];
  });
  if (!lines.length) return;
  const light = () => {
    for (const [line, words] of lines) {
      const box = line.getBoundingClientRect();
      if (box.top > innerHeight || box.bottom < 0) continue;
      const come = (innerHeight * 0.95 - box.top) / (innerHeight * 0.38);
      words.forEach((word, i) => word.style.setProperty("--lit", Math.min(1, Math.max(0.14, come * (words.length + 2) - i)).toFixed(2)));
    }
  };
  addEventListener("scroll", light, { passive: true });
  light();
}

export function pieces() {
  for (const block of all("code.doom:not(.numbered), code.data, code.typed, code.sh, #install, #shell, #power")) near(block, colour, "900px");
  // A program with marked lines keeps them: each line gets its colours by itself.
  for (const line of all(".numbered .line")) line.innerHTML = coloured(line.textContent)[0] || " ";
  if ($("#rig")) machine($("#rig"));
  if ($(".deck")) deck($(".deck"));
  if ($("#words")) lexicon($("#words"));
  oaths();
  near($("#flow"), async (figure) => (await import("./flow.js")).flow(figure), "1600px");
  // The head, because one of its two pictures is hidden.
  near($(".art")?.parentElement, async () => (await import("./art.js")).art());
  near($("#carved"), async (sheet) => (await import("./ascii.js")).carve(sheet));
  for (const field of all(".tide")) near(field, async (sheet) => (await import("./ascii.js")).tide(sheet));
  for (const box of all("[data-runes]")) near(box, async () => (await import("./runes.js")).inscribe([box]));
}
