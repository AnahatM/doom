// The live compiler of the landing page, and what moves on it. The page also reads well without this file.

import { doom as coloured } from "./colour.js";
import { near } from "./frame.js";
import { element, pieces } from "./pieces.js";
import { time } from "./tokens.js";

const $ = (selector) => document.querySelector(selector);

pieces();

/** Loads the compiler and returns a function from source to answer. */
async function compiler() {
  const module = await WebAssembly.compileStreaming(fetch("doom.wasm"));
  let doom = (await WebAssembly.instantiate(module)).exports;
  return (source) => {
    try {
      doom.begin();
      for (const byte of new TextEncoder().encode(source)) doom.put(byte);
      const answer = new Uint8Array(doom.check());
      for (let i = 0; i < answer.length; i++) answer[i] = doom.get(i);
      return JSON.parse(new TextDecoder().decode(answer));
    } catch (problem) {
      // A trap leaves the instance unusable, so the next program gets a new one.
      doom = new WebAssembly.Instance(module).exports;
      throw problem;
    }
  };
}

async function tryIt() {
  const code = $("#code");
  const paint = $("#paint");
  const verdict = $("#verdict");
  const attempts = await (await fetch("attempts.json")).json();
  let check;
  let last = "";
  let changed = false;

  function show(answer) {
    const marks = answer.ok ? answer.hardened : answer.findings;
    const lines = new Set(marks.map((m) => m.line));
    const kind = answer.ok ? "mended" : "wrong";
    paint.innerHTML = coloured(code.value)
      .map((line, i) => `<span class="line${lines.has(i + 1) ? ` ${kind}` : ""}">${line || " "}</span>`)
      .join("");

    const result = answer.ok ? "Sealed" : "Refused";
    const word = element("p", `word ${answer.ok ? "sealed" : "refused"}${result === last || !last ? "" : " cut"}`, result);
    word.dataset.word = result;
    if (!answer.ok && (result !== last || changed)) {
      // The blade falls: the light behind the page flares up once.
      flash();
      strike();
      const count = $("#count");
      count.textContent = Number(count.textContent) + 1;
      for (const ring of document.querySelectorAll(".sigil .ring")) {
        ring.animate([{ rotate: "0deg" }, { rotate: `${ring.matches(".a, .c") ? 150 : -210}deg` }], { duration: 1100, easing: "cubic-bezier(.1,.8,.2,1)", composite: "add" });
      }
    }
    changed = false;
    last = result;
    const said = answer.ok ? (marks.length ? "Repaired for you:" : "Nothing to repair.") : "It never runs.";
    const list = element("ul");
    for (const mark of marks) {
      const item = element("li");
      const line = element("a", "", `Line ${mark.line}`);
      line.href = "#code";
      line.dataset.line = mark.line;
      item.append(line, " ");
      if (mark.code) {
        const rule = element("a", "rule", mark.code);
        rule.href = `docs/errors#${mark.code.toLowerCase()}`;
        item.append(rule, " ");
      }
      item.append(mark.message);
      list.append(item);
    }
    const parts = [word, element("p", "", said), list];
    if (answer.needs) {
      const needs = answer.needs.map((n) => (n.params.length ? `${n.name}(${n.params.map((p) => `"${p}"`).join(", ")})` : n.name));
      parts.push(element("p", "", `It may use: ${needs.join(", ") || "nothing outside itself"}.`));
    }
    verdict.replaceChildren(...parts);
  }

  function run() {
    const known = attempts.find((a) => a.source === code.value);
    try {
      if (check) show(check(code.value));
      else if (known) show(known.answer);
    } catch {
      verdict.replaceChildren(element("p", "", "The compiler stopped at this program. That is a bug: please report it with the code."));
    }
  }

  let waiting;
  code.addEventListener("input", () => {
    // The colours follow at once, and the verdict when the typing pauses.
    for (const button of document.querySelectorAll("[data-attempt]")) button.setAttribute("aria-pressed", "false");
    paint.textContent = code.value + "\n";
    clearTimeout(waiting);
    waiting = setTimeout(run, 120);
  });
  for (const button of document.querySelectorAll("[data-attempt]")) {
    button.addEventListener("click", () => {
      for (const other of document.querySelectorAll("[data-attempt]")) other.setAttribute("aria-pressed", String(other === button));
      code.value = attempts[button.dataset.attempt].source;
      changed = true;
      run();
      // The line that matters may be further down than the editor shows.
      const paper = code.parentElement;
      const marked = paint.querySelector(".wrong, .mended");
      paper.scrollTo(0, marked ? marked.offsetTop - paper.clientHeight / 2 : 0);
    });
  }
  verdict.addEventListener("click", (event) => {
    const link = event.target.closest("[data-line]");
    if (!link) return;
    event.preventDefault();
    const lines = code.value.split("\n");
    const start = lines.slice(0, link.dataset.line - 1).join("\n").length + (link.dataset.line > 1 ? 1 : 0);
    code.focus();
    code.setSelectionRange(start, start + lines[link.dataset.line - 1].length);
  });

  run();
  try {
    check = await compiler();
    run();
  } catch {
    code.readOnly = true;
    $("#where").textContent = "The compiler did not load, so this shows its stored answers.";
  }
}


// The light and the stone are drawn by the graphics card, and what they need is loaded when the page can already be read.
let strike = () => {};
let flash = () => {};
const idle = window.requestIdleCallback ?? ((then) => setTimeout(then, 200));
addEventListener("load", () => idle(async () => {
  const [light, blade] = await Promise.all([import("./light.js"), import("./blade.js")]);
  flash = light.flash;
  light.shine($("#light"));
  strike = await blade.raise($(".spell"));
  // The glass further down needs longer than anybody needs to get there, unless it begins now.
  idle(async () => { const [{ glass }] = await Promise.all([import("./glass.js"), import("./flow.js")]); glass(); });
}), { once: true });


// The spell turns a little towards the pointer.
const spell = $(".spell");
if (spell && matchMedia("(hover: hover) and (prefers-reduced-motion: no-preference)").matches) {
  addEventListener("pointermove", (event) => {
    if (scrollY > innerHeight) return;
    spell.style.setProperty("--x", (event.clientX / innerWidth - 0.5).toFixed(3));
    spell.style.setProperty("--y", (event.clientY / innerHeight - 0.5).toFixed(3));
  }, { passive: true });
}

/** The round of an agent goes on by itself while somebody looks at it, until they take a step themselves. */
function round(list) {
  const PACE = time("pace");
  const steps = [...list.querySelectorAll("[role=tab]")];
  // Below each other the screens have different heights, and the page would jump.
  if (matchMedia("(prefers-reduced-motion: reduce), (max-width: 42rem)").matches) return;
  let timer;
  let own = false;
  const stop = () => {
    clearTimeout(timer);
    list.classList.remove("runs");
  };
  const wait = () => {
    stop();
    list.classList.add("runs");
    timer = setTimeout(() => {
      const at = steps.findIndex((step) => step.getAttribute("aria-selected") === "true");
      own = true;
      steps[(at + 1) % steps.length].click();
      own = false;
      wait();
    }, PACE);
  };
  const watcher = new IntersectionObserver(([entry]) => (entry.isIntersecting ? wait() : stop()), { threshold: 0.6 });
  watcher.observe(list);
  const leave = () => {
    if (own) return;
    watcher.disconnect();
    stop();
  };
  list.addEventListener("chosen", leave);
  for (const kind of ["pointerdown", "keydown"]) list.parentElement.addEventListener(kind, leave);
}
round($(".steps"));

// The compiler is half a megabyte, so it comes only when its place does.
near($("#try"), tryIt, "0px");
