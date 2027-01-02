// Every page outside of the documentation: the bar and the foot, the parts that it has, and the map of the knowledge.

import { art } from "./art.js";
import { deck } from "./deck.js";
import { near } from "./frame.js";
import { loop } from "./loop.js";
import { mosaic } from "./mosaic.js";
import { pieces } from "./pieces.js";
import { scenes } from "./scene.js";
import { stage } from "./stage.js";

pieces();
art();
mosaic();
loop();
deck();
stage();
scenes();
near(document.querySelector("#globe"), async (map) => (await import("./graph.js")).globe(map));
