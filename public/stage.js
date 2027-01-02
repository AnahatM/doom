// The parts of css/stage.css that need a script: the gates light up with the step that is read, the guards show who keeps what, and
// the bars race.

import { near } from "./frame.js";
import { still } from "./heat.js";
import { Scene } from "./scene.js";

/** Which gate the step in the middle of the window belongs to. */
function gates() {
  const way = document.querySelector(".passage");
  if (!way) return;
  const all = [...way.querySelectorAll("[data-gate]")];
  const steps = [...way.querySelectorAll(".journey > li")];
  const line = way.querySelector(".gates");
  const glass = new Scene(line);
  let was = null;
  const show = () => {
    const middle = innerHeight * 0.55;
    const now = steps.findLast((step) => step.getBoundingClientRect().top < middle);
    const at = all.findIndex((gate) => gate.dataset.gate === now?.dataset.by);
    all.forEach((gate, i) => {
      gate.classList.toggle("here", i === at);
      gate.classList.toggle("passed", i < at);
    });
    if (glass.engine && was !== at) { was = at; all.forEach((gate, i) => glass.light(gate.dataset.gate, i === at ? 1 : i < at ? 0.35 : 0.05)); }
    const box = way.getBoundingClientRect();
    line.style.setProperty("--read", Math.min(1, Math.max(0, (middle - box.top) / box.height)).toFixed(3));
  };
  addEventListener("scroll", show, { passive: true });
  show();
}

function guards() {
  const chips = [...document.querySelectorAll("[data-guard]")];
  const list = document.querySelector(".guards");
  if (!list) return;
  const all = [...list.children], glass = new Scene(list);
  const light = (kind) => all.forEach((guard, i) => setTimeout(() => glass.engine && glass.light(guard.id, !kind || guard.dataset.by.split(" ").includes(kind) ? 1 : 0.04), still.matches ? 0 : i * 70));
  near(list, () => light(""), "-15%");
  for (const chip of chips) {
    chip.addEventListener("click", () => {
      for (const other of chips) other.setAttribute("aria-pressed", String(other === chip));
      light(chip.dataset.guard);
      for (const guard of all) guard.classList.toggle("asleep", !!chip.dataset.guard && !guard.dataset.by.split(" ").includes(chip.dataset.guard));
    });
  }
}

/** One attack in every language: the panes light up one after the other, and those that let it through stay dark. */
function attacks() {
  const board = document.querySelector(".results");
  if (!board) return;
  const glass = new Scene(board);
  if (!glass.engine) return;
  let run = 0;
  const show = async () => {
    const mine = ++run;
    glass.measure();
    const rows = [...board.querySelectorAll("[role=tabpanel]:not([hidden]) li")];
    for (const row of rows) glass.light(row.dataset.part, 0);
    for (const row of rows) {
      await new Promise((done) => setTimeout(done, still.matches ? 0 : 90));
      if (mine !== run) return;
      glass.light(row.dataset.part, row.classList.contains("is-sealed") ? 1 : 0.5);
    }
  };
  document.querySelector(".attacks").addEventListener("chosen", show);
  near(board, show, "-15%");
}

/** Every bar takes as long as its program did, four times slower, so that an eye can follow. */
function race() {
  const track = document.querySelector(".track");
  if (!track) return;
  const SLOWER = 4;
  const glass = new Scene(track);
  const lanes = [...track.querySelectorAll("[data-time]")];
  lanes.forEach((lane, i) => {
    lane.part = 1;
    if (!glass.engine) return;
    const bar = lane.querySelector(".length"), share = bar.querySelector("rect").width.baseVal.value / 100;
    bar.classList.add("as-glass");
    lane.body = glass.add(null, { name: `lane-${i}`, kind: "block", tone: lane.classList.contains("own") ? undefined : "text-quiet", place: () => {
      const r = bar.getBoundingClientRect(), at = track.getBoundingClientRect(), w = Math.max(9, r.width * share * lane.part);
      return { x: r.left - at.left + glass.room + w / 2, y: r.top - at.top + glass.room + r.height / 2, w, h: r.height, gone: !r.width };
    } });
  });
  let runs = 0;
  const run = () => {
    const mine = ++runs, began = performance.now(), now_ = lanes.filter((lane) => lane.offsetParent);
    if (glass.engine) glass.measure();
    const longest = Math.max(...now_.map((lane) => lane.dataset.time * SLOWER));
    (function move() {
      if (mine !== runs) return;
      const gone = still.matches ? Infinity : performance.now() - began;
      for (const lane of now_) {
        lane.part = Math.min(1, gone / (lane.dataset.time * SLOWER));
        lane.querySelector("b").style.opacity = lane.part < 1 ? 0 : 1;
        if (!glass.engine) lane.querySelector("rect").style.transform = `scaleX(${lane.part})`;
        else { Object.assign(lane.body, lane.body.place()); glass.light(lane.body.name, lane.part < 1 ? 0.3 : lane.classList.contains("own") ? 1 : 0.15); glass.dirty = true; }
      }
      if (gone < longest) requestAnimationFrame(move);
    })();
  };
  track.querySelector("[role=tablist]").addEventListener("chosen", run);
  track.querySelector("[data-race]").addEventListener("click", run);
  near(track, run, "-20%");
}

/** Questions with the words that somebody types. */
function sift() {
  const field = document.querySelector("[data-sift]");
  if (!field) return;
  const all = [...document.querySelectorAll(".questions details")];
  const texts = all.map((one) => one.textContent.toLowerCase());
  field.addEventListener("input", () => {
    const words = field.value.toLowerCase().split(/\s+/).filter(Boolean);
    all.forEach((one, i) => { one.hidden = !words.every((word) => texts[i].includes(word)); });
    for (const group of document.querySelectorAll(".ask-group")) group.hidden = ![...group.querySelectorAll("details")].some((one) => !one.hidden);
    document.querySelector(".questions .none").hidden = all.some((one) => !one.hidden);
  });
}

export function stage() {
  sift();
  gates();
  guards();
  attacks();
  race();
}
