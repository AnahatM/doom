// The tools around an agent, and the cards that turn.

import { Scene } from "./scene.js";

/** The agent in the middle, and a fibre to each tool. Light goes to the chosen one and comes back with its answer. */
function ring() {
  const box = document.querySelector(".orbit .ring");
  if (!box) return;
  const scene = new Scene(box);
  if (!scene.engine) return;
  const tools = [...box.querySelectorAll("[data-tool]")];
  for (const { dataset } of tools) { scene.way("agent", dataset.tool, { bend: "line" }); scene.way(dataset.tool, "agent", { bend: "line" }).hidden = true; }
  scene.measure();
  let run = 0;
  const light = async ({ dataset: { tool } }) => {
    const mine = ++run;
    for (const other of tools) { scene.light(other.dataset.tool, 0.1); scene.ways.get(`agent>${other.dataset.tool}`).goal = other.dataset.tool === tool ? 1 : 0.08; }
    scene.light("agent", 1);
    await scene.send(`agent>${tool}`);
    if (mine !== run) return;
    scene.light(tool, 1);
    await scene.send(`${tool}>agent`);
  };
  light(box.querySelector("[aria-selected=true]"));
  box.querySelector(".seats").addEventListener("chosen", (event) => light(event.detail));
}

function cards() {
  const deck = document.querySelector(".deck");
  if (!deck) return;
  const all = document.querySelector("[data-turn-all]");
  const turned = [...deck.querySelectorAll(".turns")];
  const turn = (card, on) => card.setAttribute("aria-pressed", String(on));
  deck.classList.add("turning");
  deck.addEventListener("click", (event) => {
    const card = event.target.closest(".turns");
    if (card) turn(card, card.getAttribute("aria-pressed") !== "true");
  });
  all.addEventListener("click", () => {
    const on = all.getAttribute("aria-pressed") !== "true";
    turn(all, on);
    all.textContent = on ? "Turn all back" : "Turn all";
    for (const card of turned) turn(card, on);
  });
  const chips = [...document.querySelectorAll(".tabs [data-known]")];
  for (const chip of chips) {
    chip.addEventListener("click", () => {
      for (const other of chips) turn(other, other === chip);
      for (const item of deck.children) item.hidden = !!chip.dataset.known && !item.dataset.known.split(" ").includes(chip.dataset.known);
    });
  }
}

export function deck() {
  ring();
  cards();
}
