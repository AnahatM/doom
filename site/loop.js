// One round between an agent, Doom and a person, in glass. A page goes along the fibres and carries how many findings are left. It
// plays once when it is seen. Each step can be pressed, and without the script they are a list to read.

import { near } from "./frame.js";
import { still } from "./heat.js";
import { Scene } from "./scene.js";
import { time } from "./tokens.js";

const WAYS = { ask: "you>agent", write: "agent>doom", refuse: "doom>agent", seal: "doom>you" };

export function loop() {
  const stage = document.querySelector(".trip-of");
  if (!stage) return;
  const steps = [...stage.querySelectorAll(".legs button")];
  const left = stage.querySelector(".left-over");
  const scene = new Scene(stage.querySelector(".trip"));
  let run = 0, at = [WAYS.ask, 0];

  if (scene.engine) {
    scene.way("you", "agent", { bend: "turn", flat: true });
    scene.way("agent", "doom", { bend: "arch" });
    scene.way("doom", "agent", { bend: "bow" });
    scene.way("doom", "you", { bend: "turn" });
    // The page stops beside a place, and not on its name.
    scene.add(null, { name: "page", kind: "sheet", place: () => { const [x, y] = scene.on(scene.ways.get(at[0]), 0.16 + at[1] * 0.66); return { x, y, w: 42, h: 52 }; } });
    scene.bodies.get("page").front = 1;
    scene.measure();
  }
  function put(way, part) {
    at = [way, part];
    const [x, y] = scene.on(scene.ways.get(way), 0.16 + part * 0.66);
    scene.move("page", [x, y]);
    left.style.translate = `${x - scene.room}px ${y - scene.room}px`;
  }
  function show(step) {
    for (const other of steps) other.setAttribute("aria-current", other === step ? "step" : "false");
    left.textContent = step.dataset.left;
    if (!scene.engine) return;
    const way = WAYS[step.dataset.way];
    for (const [name, one] of scene.ways) one.goal = name === way ? 1 : 0.12;
    for (const name of ["you", "agent", "doom"]) scene.light(name, way.includes(name) ? 1 : 0.15);
    const page = scene.bodies.get("page");
    page.tone = step.dataset.kind || undefined;
    page.goal.lit = 1;
    scene.dress();
  }
  /** Moves the page to where a step ends. Says whether nobody asked for something else meanwhile. */
  async function go(step) {
    const mine = ++run;
    show(step);
    if (!scene.engine) return true;
    const way = WAYS[step.dataset.way];
    if (still.matches) return put(way, 1), true;
    const long = time("slow") * 2.4, began = performance.now();
    return new Promise((done) => {
      requestAnimationFrame(function move(now) {
        if (mine !== run) return done(false);
        const part = Math.min(1, Math.max(0, (now - began) / long));
        put(way, 1 - (1 - part) ** 3);
        if (part < 1) requestAnimationFrame(move);
        else done(true);
      });
    });
  }
  async function play() {
    for (const step of steps) {
      if (!(await go(step))) return;
      const mine = run;
      await new Promise((done) => setTimeout(done, time("slow") * 3.2));
      if (mine !== run) return;
    }
  }
  show(steps[0]);
  if (scene.engine) put(WAYS.ask, 0);
  for (const step of steps) step.addEventListener("click", () => go(step));
  stage.querySelector("[data-again]").addEventListener("click", play);
  near(stage.querySelector(".stage"), () => (still.matches ? go(steps.at(-1)) : play()), "-25%");
}
