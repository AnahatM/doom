// Every page outside of the documentation: the bar and the foot, the parts that it has, and the map of the knowledge.

import { deck } from "./deck.js";
import { near } from "./frame.js";
import { loop } from "./loop.js";
import { mosaic } from "./mosaic.js";
import { pieces } from "./pieces.js";
import { scenes } from "./scene.js";
import { stage } from "./stage.js";

pieces();
mosaic();
near(document.querySelector("#globe"), async (map) => (await import("./graph.js")).globe(map));

// The glass comes when the page can be read and used, one diagram after the other. Until then the panes of the style sheet stand there.
const idle = window.requestIdleCallback ?? ((then) => setTimeout(then, 50));
const parts = [loop, deck, stage, ...scenes()];
const next = () => { parts.shift()?.(); if (parts.length) idle(next, { timeout: 500 }); };
if (document.readyState === "complete") idle(next);
else addEventListener("load", () => idle(next), { once: true });
