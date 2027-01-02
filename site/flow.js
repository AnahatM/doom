// The way of a value, in glass. Light runs from the chosen value through the three judges, and from there to where it may go. What
// the label forbids ends at a closed piece of dark glass, and what is changed on its way passes a prism. The words beside it say
// the same.

import { still } from "./heat.js";
import { Scene } from "./scene.js";

const REST = 1500; // Milliseconds between two values.

export function flow(figure) {
  const sources = [...figure.querySelectorAll("[data-from]")];
  const sinks = [...figure.querySelectorAll("[data-to]")];
  const stations = [...figure.querySelectorAll(".stations [data-part]")].map((station) => station.dataset.part);
  const scene = new Scene(figure);
  const ends = sinks.map((sink) => sink.dataset.part);
  let chosen = sources[0], round = 0;

  if (scene.engine) {
    stations.forEach((name, i) => { if (i) scene.way(stations[i - 1], name); });
    for (const source of sources) scene.way(source.dataset.part, "gate", { bend: "soft", tone: source.dataset.tone });
    for (const end of ends) {
      const way = scene.way("gate", end, { bend: "soft" });
      // Both stand on the way itself, so they move with it.
      for (const [name, kind, part, size] of [["stop", "block", 0.7, [15, 34]], ["prism", "prism", 0.56, [30, 28]]])
        scene.add(null, { name: `${name}-${end}`, kind, tone: name === "stop" ? "refused" : undefined, shown: 0, dark: name === "stop" ? 1 : 0, place: () => { const at = way.side ? 1 - 15 / way.long : part, [x, y] = scene.on(way, at), k = way.side ? 0.62 : 1; if (name === "stop") way.stops = at; return { x, y, w: size[0] * k, h: size[1] * k }; } });
    }
    scene.measure();
  }
  const settle = () => {
    for (const other of sources) other.setAttribute("aria-pressed", String(other === chosen));
    JSON.parse(chosen.dataset.from).forEach((says, i) => {
      const sink = sinks[i], shut = says.startsWith("blocked");
      sink.querySelector("b").textContent = says;
      sink.classList.toggle("shut", shut);
      if (!scene.engine) return;
      const way = scene.ways.get(`gate>${ends[i]}`), body = scene.bodies.get(ends[i]);
      way.ends = shut ? (way.stops ?? 0.7) : 1;
      way.tone = chosen.dataset.tone;
      body.goal.dark = shut ? 1 : 0;
      body.goal.lit = 0;
      way.goal = 0.25;
      scene.bodies.get(`stop-${ends[i]}`).goal.shown = shut ? 1 : 0;
      scene.bodies.get(`prism-${ends[i]}`).goal.shown = /bound|escaped|REDACTED/.test(says) ? 1 : 0;
    });
    if (!scene.engine) return;
    for (const source of sources) { scene.light(source.dataset.part, source === chosen ? 1 : 0.12); scene.ways.get(`${source.dataset.part}>gate`).goal = source === chosen ? 1 : 0.1; }
    scene.dress();
  };
  /** One value on its way, again and again while somebody can see it. */
  async function run() {
    const mine = ++round;
    settle();
    if (!scene.engine) return;
    if (still.matches) { for (const end of ends) scene.light(end, 0.6); return; }
    while (mine === round) {
      if (scene.seen && !document.hidden) {
        let at = 0;
        const along = async () => { for (const name of stations) { if (mine !== round) return; if (at++) await scene.send(`${stations[at - 2]}>${name}`); scene.light(name, 1); setTimeout(() => { if (mine === round) scene.light(name, 0.25); }, 520); } };
        along();
        await scene.send(`${chosen.dataset.part}>gate`);
        if (mine !== round) return;
        scene.light("gate", 1);
        await Promise.all(ends.map(async (end, i) => {
          await scene.send(`gate>${end}`);
          if (mine !== round) return;
          const shut = sinks[i].classList.contains("shut");
          const hit = shut ? `stop-${end}` : end;
          scene.light(hit, 1);
          setTimeout(() => { if (mine === round) scene.light(hit, shut ? 0.1 : 0.35); }, 420);
        }));
        scene.light("gate", 0.4);
      }
      await new Promise((done) => setTimeout(done, REST));
    }
  }
  for (const source of sources) for (const kind of ["click", "pointerenter", "focus"]) source.addEventListener(kind, () => { if (source === chosen) return; chosen = source; run(); });
  run();
}
