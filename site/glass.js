// Glass for the diagrams. Every body is a convex piece with bevelled edges. The shader follows a ray into it, from face to face, and
// out again, so that it bends what lies behind it and catches the light of a room that is not in the picture. Between the bodies
// run fibres with light inside.
//
// There is one WebGL context for the whole page. A scene is drawn into it and then copied to the canvas of its diagram (scene.js).
// Units are pixels of the page, x to the right, y down, z towards the reader.

import { plates } from "./plates.js";

const PLANES = 20;
const STROKES = 12;
const FAR = 6000; // How far away the eye is. Nearer, and the long edges of a plate would run together and break into steps.
const UNIT = 110; // So many pixels are 1 for the light: cards around a body have a size of about 1.

const SCREEN = `#version 300 es
in vec2 corner; uniform vec4 box; uniform vec2 size; out vec2 at;
void main() { at = mix(box.xy, box.zw, corner); gl_Position = vec4(at.x / size.x * 2. - 1., 1. - at.y / size.y * 2., 0., 1.); }`;
const HEAD = `#version 300 es
precision highp float; precision highp int;
`;

const LIGHT = `
uniform vec4 planes[${PLANES}]; uniform int count; uniform float day, lift, lit, clear, spread; uniform vec3 tone;
// A soft card somewhere around the body. c: where its middle is, wide and high: half of its size as seen from the body, soft: its edge.
float card(vec3 d, vec3 c, vec3 up, float wide, float high, float soft) { float z = dot(d, c); if (z <= .02) return 0.; vec3 r = normalize(cross(up, c)), u = cross(c, r); vec2 q = abs(vec2(dot(d, r), dot(d, u)) / z) / vec2(wide, high); vec2 e = 1. - smoothstep(vec2(1. - soft), vec2(1.), q); return e.x * e.y; }
const vec3 PALE = vec3(.92, 1., .88), LEAF = vec3(.66, 1., .56);
// What a ray meets outside of the body: light, and how much it hides of the page. q: where on the body it leaves. The cards are near, so this
// moves their light over each face: without it every facet has one flat colour.
vec4 room(vec3 d, vec3 q) { d = normalize(d + q * .62 * spread); const vec3 Y = vec3(0, 1, 0);
  vec3 left = normalize(vec3(-.86, .16, -.42)), right = normalize(vec3(.86, .10, -.44)), low = normalize(vec3(-.05, -.62, -.78)), top = normalize(vec3(-.06, .98, -.12)), sl = normalize(vec3(-.94, .24, .30)), sr = normalize(vec3(.90, .28, .36)), front = normalize(vec3(.24, .46, .85)), back = vec3(0, 0, -1);
  if (day > .5) { float dark = max(max(card(d, left, Y, .46, 1.3, .5), .8 * card(d, right, Y, .40, 1.3, .5)), max(card(d, top, back, .9, .22, .6), .9 * card(d, low, Y, 1.1, .22, .6))); return vec4(vec3(.012, .11, .028) * dark, dark * .86) + vec4(vec3(.10) * card(d, sl, Y, .10, 1., .7), 0.); }
  float fall = clamp(.42 - d.x * .80 + d.y * .45, 0., 1.);
  return vec4(LEAF * (.16 * fall * fall * fall * smoothstep(-.1, .9, -d.z) + 2.7 * card(d, left, Y, .34, 1., .9) + 1.5 * card(d, right, Y, .26, 1., .9) + 1.1 * card(d, low, Y, 1., .22, .9)) + PALE * (6.5 * card(d, sl, Y, .085, .8, .7) + 4.6 * card(d, sr, Y, .06, .7, .7) + 3.4 * card(d, top, back, .5, .16, .8) + 2. * card(d, front, Y, .12, .08, .8)), 0.); }
float leave(vec3 o, vec3 d, out vec3 n) { float t = 1e9; n = vec3(0, 0, 1); for (int i = 0; i < count; i++) { float a = dot(planes[i].xyz, d); if (a > 1e-5) { float k = (planes[i].w - dot(planes[i].xyz, o)) / a; if (k < t) { t = k; n = planes[i].xyz; } } } return max(t, 0.); }
// own, normal and view in the space of the body, turn: from there to the world. near: 0 at a real edge, 1 far from it.
vec4 glass(vec3 own, vec3 n, vec3 v, mat3 turn, float near) {
  vec3 sigma = mix(vec3(.70, .03, .85), vec3(.62, .05, .74), day) * mix(vec3(1.), 1.6 - tone, .5), glow = mix(LEAF, tone, step(.01, distance(tone, vec3(1)))) * (lit + .10 * lift);
  float f = .035 + .965 * pow(1. - max(dot(n, v), 0.), 5.); vec4 o = room(turn * reflect(-v, n), turn * own) * f; vec3 through = vec3(1. - f), seen = vec3(0), d = refract(-v, n, .68), p = own;
  for (int i = 0; i < 4; i++) { vec3 m; float t = leave(p, d, m); p += d * t; vec3 keep = exp(-sigma * t * 2.); o.rgb += through * glow * (1. - exp(-t * 2.2)) * mix(1., .25, day); through *= keep;
    vec3 out_ = refract(d, -m, 1.47); float r = 1.; if (dot(out_, out_) > .1) { r = .035 + .965 * pow(1. - max(dot(out_, m), 0.), 5.); vec4 w = room(turn * out_, turn * p); w.rgb *= mix(vec3(1.), tone, .6 * (1. - day)); o += vec4(w.rgb * through, w.a * dot(through, vec3(.33))) * (1. - r); seen += through * (1. - r) * (1. - w.a) * mix(vec3(1.), tone, .30 * day); } through *= r; if (max(through.g, through.r) < .02) break; d = reflect(d, m); }
  // Light that is still inside after four turns comes out somewhere. Without this small corners are black dots.
  seen += through * .85; o.rgb += through * LEAF * .05 * (1. - day);
  // What is left of white behind the body, as one alpha: the part that all colours lose hides the page, and the rest is put back as colour.
  seen = pow(clamp(seen, 0., 1.), vec3(1. / 2.2)); float least = min(min(seen.r, seen.g), seen.b), hide = 1. - least; vec3 back_ = day > .5 ? seen - least : vec3(0); hide = mix(hide * .30, hide, day);
  // Edges that look to the upper left catch the light, the others stay quiet.
  float line = 1. - smoothstep(0., 1., near), sun = smoothstep(-.25, .95, dot(turn * n, normalize(vec3(-.55, .68, .48)))); sun = mix(.05, 1.15, sun * sun); vec3 rim = day > .5 ? vec3(.02, .22, .06) * tone : mix(PALE, tone, .75); o.rgb += rim * line * (day > .5 ? .5 : (.62 + 1.3 * lift) * sun + .10 * lift); hide = max(hide, line * (day > .5 ? .62 - .34 * sun + .3 * lift : .2));
  vec3 c = o.rgb; if (day < .5) { float top = max(max(c.r, c.g), c.b), to = top > .7 ? .7 + .3 * (1. - exp(-(top - .7) / .45)) : top; c *= to / max(top, 1e-4); c = mix(c, vec3(max(max(c.r, c.g), c.b)), clamp((top - 1.) * .25, 0., .65)); }
  c = pow(max(c, 0.), vec3(1. / 2.2)); float a = clamp(max(hide * clear, max(max(c.r, c.g), c.b)), 0., 1.); if (day > .5) { a = clamp(hide * clear, 0., 1.); c = min(c * .8 + back_, vec3(a)); }
  return vec4(c, a); }`;

const BODY = HEAD + LIGHT + `
in vec2 at; out vec4 o;
uniform vec3 mid, ink; uniform mat3 turning; uniform float deep, dark, shown, pixel, gleam, glow, glint, drawn, thick; uniform vec2 size, sheet;
uniform vec4 stroke[${STROKES}]; uniform int strokes; uniform sampler2D back;
bool enter(vec3 p, vec3 v, out float t, out vec3 n) {
  float a = -1e9, b = 1e9; n = vec3(0, 0, 1);
  for (int i = 0; i < count; i++) { float s = dot(planes[i].xyz, v), h = planes[i].w - dot(planes[i].xyz, p);
    if (abs(s) < 1e-6) { if (h < 0.) return false; continue; }
    float k = h / s; if (s < 0.) { if (k > a) { a = k; n = planes[i].xyz; } } else b = min(b, k); }
  t = a; return a < b && b > 0.; }
// How close a point of the surface is to the next edge.
float edge(vec3 p, vec3 n) { float d = 1e9; for (int i = 0; i < count; i++) { if (dot(planes[i].xyz, n) > .999) continue; d = min(d, planes[i].w - dot(planes[i].xyz, p)); } return d; }
// A sign of light inside of the glass: strokes from .xy to .zw, drawn one after the other.
float sign_(vec2 q, out float soft) { float d = 1e9, gone = 0., all = 0.; for (int i = 0; i < strokes; i++) all += distance(stroke[i].xy, stroke[i].zw);
  for (int i = 0; i < strokes; i++) { vec2 a = stroke[i].xy, b = stroke[i].zw; float l = distance(a, b), k = clamp((drawn * all - gone) / max(l, 1e-3), 0., 1.); gone += l; if (k <= 0.) continue;
    b = mix(a, b, k); vec2 w = q - a, e = b - a; d = min(d, length(w - e * clamp(dot(w, e) / max(dot(e, e), 1e-4), 0., 1.))); }
  soft = exp(-max(d - thick, 0.) / (thick * 2.2)); return 1. - smoothstep(thick - .7, thick + .7, d); }
// What one ray shows: light multiplied with its alpha. near: how close it is to an edge, in pixels of the canvas.
vec4 follow(vec3 p, vec3 w, vec3 n, float t, out float near) {
  p += w * t; float rim = edge(p, n) * ${UNIT}.; near = rim / pixel; vec4 g = glass(p, n, -w, turning, rim / (1.15 * pixel + .4));
  vec3 into = refract(w, n, .68), m; float run = leave(p, into, m);
  // The middle of a pane is clear, and what light it has gathers at the edges.
  float rand = exp(-rim / 9.), clearly = mix(.52, 1., rand); g *= mix(clearly, 1., day); g.rgb *= mix(1.55, 1., day);
  // What is shut is a dark stopper with a thin edge of its own colour.
  float shut = dark * mix(1., .1, day); g.rgb *= 1. - shut * .72 * (1. - exp(-rim / 1.6)); g.a = mix(g.a, max(g.a, mix(.80, .5, day)), shut);
  // What burns inside, strongest in the middle and along the edges.
  vec2 heart = (p + into * run * .5).xy; float warm = glow * (.035 + .15 * exp(-dot(heart, heart) * 6.) + .17 * rand); g.rgb += tone * warm * (1. - day); if (day > .5) { g.rgb = mix(g.rgb, tone * .8 * max(g.a, .25), warm); g.a = max(g.a, warm * .6); }
  // By day the faces are clear and pale, so that words stand well on them, and the body is in its edges.
  if (day > .5) { vec3 pale = mix(vec3(.985, 1., .965), tone, .05 + .09 * glow + .05 * dark); g = mix(g, vec4(pale * .8, .8), (1. - rand) * .74); }
  // One sharp light on the front. It wanders when the body turns, and a gleam passes over all of it.
  float streak = dot(p.xy, vec2(.86, .51)) + .17 - (turning[0][2] + .34) * 1.6 + turning[1][2] * .4, front = smoothstep(.9, .99, n.z); g.rgb += vec3(.93, 1., .92) * front * glint * (exp(-streak * streak * 2600.) * .42 + exp(-pow(streak - .075, 2.) * 9000.) * .22 + exp(-streak * streak * 60.) * .035) * (.55 + .45 * lift) * mix(1., .8, day);
  float pass = mid.x + (turning * p).x * ${UNIT}. + (mid.y + (turning * p).y * ${UNIT}.) * .45 - gleam; g.rgb += vec3(.85, 1., .88) * exp(-pass * pass / 1100.) * .12 * mix(1., .6, day);
  if (strokes > 0) { float halo, k = -p.z / min(into.z, -1e-3); vec2 s = (p + into * k).xy * ${UNIT}.; float line = sign_(vec2(s.x, -s.y), halo); if (day > .5) { g = mix(g, vec4(ink, 1.), line); } else { float burns = clamp(glow * 2.2, 0., 1.); g.rgb = mix(g.rgb, mix(tone * .8, ink, burns), line * mix(.8, .96, burns)) + tone * halo * mix(.2, .42, burns) * (1. - line); } }
  g.rgb = clamp(g.rgb, 0., 1.); g.a = clamp(max(g.a, day > .5 ? g.a : max(g.r, max(g.g, g.b))), 0., 1.);
  // What stands behind, bent by the glass.
  vec2 off = (turning * into).xy * run * ${UNIT}. * .8; vec4 b = texture(back, vec2(at.x + off.x, size.y - at.y + off.y) * sheet);
  return vec4(g.rgb + b.rgb * (1. - g.a), g.a + b.a * (1. - g.a)); }
void main() {
  // The eye stands in front of each body, so that all of them show the same sides wherever they are. In here everything is measured in units.
  // Four rays for each pixel. Inside of a face one of them is enough, and at an edge all of them are followed, so that it is smooth.
  vec3 eye = vec3(mid.xy, ${FAR}.), from = transpose(turning) * (eye - mid) / ${UNIT}.; vec4 sum = vec4(0); float covers = 0., near = 1e9;
  for (int i = 0; i < 4; i++) { vec2 a = at + pixel * (vec2(i & 1, i >> 1) - .5) * .58; vec3 w = transpose(turning) * normalize(vec3(a.x, -a.y, 0.) - eye), n; float t; if (!enter(from, w, t, n)) { near = 0.; continue; }
    sum += follow(from, w, n, t, near); covers += 1.; if (i == 0 && near > 4.) { sum *= 4.; covers = 4.; break; } }
  if (covers == 0.) discard;
  o = mix(texture(back, vec2(at.x, size.y - at.y) * sheet), sum / covers, shown * covers * .25);
}`;

const SHADE = HEAD + `
in vec2 at; out vec4 o; uniform vec4 rest; uniform float soft, much; // rest: middle and half size
void main() { vec2 q = abs(at - rest.xy) - rest.zw; float d = length(max(q, 0.)) + min(max(q.x, q.y), 0.); float a = much * (1. - smoothstep(-soft * .6, soft, d)); o = vec4(0, 0, 0, a * a / max(much, .01)); }`;

const RIBBON = `#version 300 es
in vec4 knot; in vec3 side; uniform vec2 size; out vec2 v; out vec2 n2;
void main() { v = vec2(side.x, knot.w); n2 = vec2(-sin(knot.z), cos(knot.z)); vec2 p = knot.xy + n2 * side.x * side.y; gl_Position = vec4(p.x / size.x * 2. - 1., 1. - p.y / size.y * 2., 0., 1.); }`;
const FIBRE = HEAD + `
in vec2 v, n2; out vec4 o; uniform vec3 tone; uniform float day, lit, long_, ends; uniform vec4 pulse;
void main() { if (v.y > ends) discard; float s = v.x, h = sqrt(max(0., 1. - s * s)), x = v.y * long_, body = 1. - smoothstep(.84, 1., abs(s)); vec3 n = normalize(vec3(n2.x * s, -n2.y * s, h));
  float top = smoothstep(.72, .97, dot(n, normalize(vec3(-.5, .75, .45)))), low = smoothstep(.55, .95, dot(n, normalize(vec3(.6, -.7, .35)))), core = exp(-s * s * 6.), run = 0., rest = .13 + .10 * smoothstep(.6, 1., sin(x * .021 + 1.)) ;
  for (int i = 0; i < 4; i++) if (pulse[i] > -.5) { float d = pulse[i] * long_ - x; run += d > 0. ? exp(-d / 42.) : exp(d * .4); }
  run = min(run, 1.6);
  if (day > .5) { vec3 c = mix(vec3(.62, .72, .63), tone, clamp(core * (lit * .8 + run), 0., 1.)) * (1. - .3 * low) + top * .35; float a = clamp(.34 + .25 * (1. - h) + core * (lit * .5 + run * .7), 0., 1.) * body; o = vec4(min(c, 1.) * a, a); return; }
  vec3 c = vec3(.07, .11, .075) * (1.2 - h) + vec3(.80, .95, .80) * top * .62 + vec3(.30, .48, .30) * low * .5 + tone * core * (rest + lit * .55 + run * 1.15) + vec3(1) * run * exp(-s * s * 22.) * .55;
  o = vec4(min(c, 1.) * body, clamp(.45 * (1.3 - h) + top * .4 + core * (lit * .4 + run), 0., 1.) * body); }`;

/** The outline of each kind of body, for half its width and height, going around it. */
export const OUTLINES = {
  block: (w, h) => cut(w, h, Math.min(w, h, 50) * 0.16),
  plate: (w, h) => cut(w, h, Math.min(w, h, 50) * 0.12),
  station: (w, h) => cut(w, h, Math.min(w, h) * 0.58),
  sheet: (w, h) => { const c = Math.min(w, h) * 0.5; return [[-w, h], [w, h], [w, -h + c], [w - c, -h], [-w, -h]]; },
  prism: (w, h) => [[-w, h * 0.86], [w, h * 0.86], [0, -h]],
  hex: (w, h) => [[-w, 0], [-w * 0.5, h], [w * 0.5, h], [w, 0], [w * 0.5, -h], [-w * 0.5, -h]],
};
function cut(w, h, c) { return [[-w, h - c], [-w + c, h], [w - c, h], [w, h - c], [w, -h + c], [w - c, -h], [-w + c, -h], [-w, -h + c]]; }
// How thick each of them is, and how wide its bevel, in pixels.
const DEPTHS = { block: [34, 5], plate: [16, 3], station: [34, 8], sheet: [10, 2.2], prism: [30, 3], hex: [30, 7] };

/** The faces of a body: front and back, its sides, and the bevels between. In here y goes up. */
function faces(kind, w, h) {
  const points = OUTLINES[kind](w / 2, h / 2).map(([x, y]) => [x / UNIT, -y / UNIT]);
  const deep = Math.min(DEPTHS[kind][0], Math.min(w, h) * 0.5) / UNIT, bevel = Math.min(DEPTHS[kind][1], Math.min(w, h) * 0.12) / UNIT, half = deep / 2;
  const all = [[0, 0, 1, half], [0, 0, -1, half]];
  points.forEach(([x, y], i) => {
    const [a, b] = points[(i + 1) % points.length], long = Math.hypot(a - x, b - y);
    let n = [(b - y) / long, -(a - x) / long];
    let far = n[0] * x + n[1] * y;
    // The outline can go around either way, and the middle is always inside.
    if (far < 0) { n = [-n[0], -n[1]]; far = -far; }
    const k = Math.SQRT1_2;
    all.push([n[0], n[1], 0, far], [n[0] * k, n[1] * k, k, (far + half - bevel) * k]);
  });
  return { planes: new Float32Array(all.slice(0, PLANES).flat()), count: Math.min(all.length, PLANES), deep: deep * UNIT };
}

let one = null;
/** The renderer. Without a graphics card it is a plain one (plates.js). Its shaders are made ready beside everything else, and `ready()` says when they
    are. Whoever calls this early, when the page rests, has the glass at once later. */
export function glass() {
  if (one) return one;
  const canvas = document.createElement("canvas");
  // Without a graphics card each picture would hold up the page for a second or more. The panes of the style sheet stand in there.
  const gl = canvas.getContext("webgl2", { alpha: true, premultipliedAlpha: true, antialias: false, powerPreference: "low-power", failIfMajorPerformanceCaveat: true });
  // Some browsers say nothing about it, but the renderer has the name of a program and not of a card.
  const made = gl && String(gl.getParameter(gl.getExtension("WEBGL_debug_renderer_info")?.UNMASKED_RENDERER_WEBGL ?? gl.RENDERER));
  if (!gl || /swiftshader|llvmpipe|softpipe|basic render|software/i.test(made)) return (one = plates());
  const build = (vertex, fragment) => {
    const program = gl.createProgram();
    for (const [kind, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
      const shader = gl.createShader(kind);
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    return { program, at: {} };
  };
  /** Asking a program for anything waits until it is made, so that comes last. */
  const ask = ({ program, at }) => {
    if (!gl.getProgramParameter(program, gl.LINK_STATUS) && !gl.isContextLost()) console.error(gl.getProgramInfoLog(program), ...gl.getAttachedShaders(program).map((shader) => gl.getShaderInfoLog(shader)));
    for (let i = 0, n = gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS) ?? 0; i < n; i++) {
      const name = gl.getActiveUniform(program, i).name;
      at[name.replace("[0]", "")] = gl.getUniformLocation(program, name);
    }
  };
  const beside = gl.getExtension("KHR_parallel_shader_compile");
  const body = build(SCREEN, BODY), shade = build(SCREEN, SHADE), fibre = build(RIBBON, FIBRE);
  const attributes = (program, list, stride) => { for (const [name, count, from] of list) { const slot = gl.getAttribLocation(program, name); if (slot < 0) continue; gl.enableVertexAttribArray(slot); gl.vertexAttribPointer(slot, count, gl.FLOAT, false, stride, from); } };
  const knots = gl.createBuffer();
  const corners = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, corners);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), gl.STATIC_DRAW);
  let done = false;
  const ready = () => {
    if (done) return true;
    if (beside && ![body, shade, fibre].every(({ program }) => gl.getProgramParameter(program, beside.COMPLETION_STATUS_KHR))) return false;
    setUp();
    return (done = true);
  };
  function setUp() {
    [body, shade, fibre].forEach(ask);
    for (const part of [body, shade]) { part.mesh = gl.createVertexArray(); gl.bindVertexArray(part.mesh); gl.bindBuffer(gl.ARRAY_BUFFER, corners); attributes(part.program, [["corner", 2, 0]], 0); }
    fibre.mesh = gl.createVertexArray();
    gl.bindVertexArray(fibre.mesh);
    gl.bindBuffer(gl.ARRAY_BUFFER, knots);
    attributes(fibre.program, [["knot", 4, 0], ["side", 3, 16]], 28);
  }
  const behind = gl.createTexture();
  let stored = 0;
  const shapes = new Map();
  const shape = (kind, w, h) => {
    const key = `${kind} ${w} ${h}`;
    if (!shapes.has(key)) { if (shapes.size > 200) shapes.clear(); shapes.set(key, faces(kind, w, h)); }
    return shapes.get(key);
  };

  /** Draws `scene` and gives the canvas that holds it in its lower left corner. `sharp`: pixels of the canvas for one of the page. */
  function draw(scene, sharp) {
    const [w, h] = scene.size, W = Math.ceil(w * sharp), H = Math.ceil(h * sharp);
    if (canvas.width < W || canvas.height < H) { canvas.width = Math.max(canvas.width, W); canvas.height = Math.max(canvas.height, H); }
    gl.bindTexture(gl.TEXTURE_2D, behind);
    if (stored !== canvas.width * 1e5 + canvas.height) {
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, canvas.width, canvas.height, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
      for (const [name, value] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, name, value);
      stored = canvas.width * 1e5 + canvas.height;
    }
    gl.viewport(0, 0, W, H);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    const start = ({ program, at, mesh }) => { gl.useProgram(program); gl.bindVertexArray(mesh); gl.uniform2f(at.size, w, h); gl.uniform1f(at.day, scene.day ? 1 : 0); return at; };
    const bodies = scene.bodies.filter((b) => b.shown > 0.01);
    // Shadows first: softer and farther away the higher a body stands.
    let at = start(shade);
    for (const b of bodies) {
      gl.uniform4f(at.rest, b.x + 6, b.y + 12 + b.lift * 12, Math.max(2, b.w / 2 - 8), Math.max(2, b.h / 2 - 8));
      gl.uniform4f(at.box, b.x - b.w / 2 - 50, b.y - b.h / 2 - 50, b.x + b.w / 2 + 60, b.y + b.h / 2 + 76);
      gl.uniform1f(at.soft, 26 + b.lift * 10);
      gl.uniform1f(at.much, (scene.day ? 0.26 : 0.75) * b.shown);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }
    at = start(fibre);
    gl.bindBuffer(gl.ARRAY_BUFFER, knots);
    for (const f of scene.fibres) {
      gl.bufferData(gl.ARRAY_BUFFER, f.mesh, gl.DYNAMIC_DRAW);
      gl.uniform3fv(at.tone, f.tone);
      gl.uniform1f(at.lit, f.lit);
      gl.uniform1f(at.long_, f.long);
      gl.uniform1f(at.ends, f.ends ?? 1);
      gl.uniform4fv(at.pulse, f.pulses);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, f.mesh.length / 7);
    }
    gl.disable(gl.BLEND);
    at = start(body);
    gl.uniform2f(at.sheet, sharp / canvas.width, sharp / canvas.height);
    gl.uniform1f(at.pixel, 1 / sharp);
    gl.uniform1f(at.gleam, scene.gleam ?? -1e4);
    for (const b of bodies) {
      const s = shape(b.kind, Math.round(b.w), Math.round(b.h)), r = s.deep + 4 + Math.hypot(b.w, b.h) * 0.03;
      const box = [b.x - b.w / 2 - r, b.y - b.h / 2 - r, b.x + b.w / 2 + r, b.y + b.h / 2 + r];
      const x = Math.max(0, Math.floor(box[0] * sharp) - 20), y = Math.max(0, Math.floor((h - box[3]) * sharp) - 20);
      const wide = Math.min(W - x, Math.ceil((box[2] - box[0]) * sharp) + 42), high = Math.min(H - y, Math.ceil((box[3] - box[1]) * sharp) + 42);
      if (wide <= 0 || high <= 0) continue;
      gl.copyTexSubImage2D(gl.TEXTURE_2D, 0, x, y, x, y, wide, high);
      const [cy, sy, cx, sx] = [Math.cos(b.yaw), Math.sin(b.yaw), Math.cos(b.pitch), Math.sin(b.pitch)];
      gl.uniform4fv(at.planes, s.planes);
      gl.uniform1i(at.count, s.count);
      gl.uniform3f(at.mid, b.x, -b.y, b.lift * 26);
      gl.uniformMatrix3fv(at.turning, false, [cy, sx * sy, -cx * sy, 0, cx, sx, sy, -sx * cy, cx * cy]);
      gl.uniform4f(at.box, ...box);
      gl.uniform1f(at.deep, s.deep);
      gl.uniform1f(at.spread, Math.min(1, (0.62 * UNIT) / (Math.max(b.w, b.h) / 2)));
      gl.uniform1f(at.lit, 0.002 + b.lit * 0.012);
      gl.uniform1f(at.glow, b.lit);
      gl.uniform1f(at.glint, b.glint ?? 1);
      gl.uniform1f(at.lift, b.lift);
      gl.uniform1f(at.clear, 1);
      gl.uniform1f(at.dark, b.dark ?? 0);
      gl.uniform1f(at.shown, b.shown);
      gl.uniform3fv(at.tone, b.tone);
      gl.uniform3fv(at.ink, b.ink ?? b.tone);
      gl.uniform1i(at.strokes, b.strokes ? b.strokes.length / 4 : 0);
      if (b.strokes) gl.uniform4fv(at.stroke, b.strokes);
      gl.uniform1f(at.drawn, b.drawn ?? 1);
      gl.uniform1f(at.thick, b.thick ?? 1.8);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }
    return canvas;
  }
  // A card that gives up is followed by the plain one.
  canvas.addEventListener("webglcontextlost", () => { one = plates(); document.dispatchEvent(new Event("glass-gone")); });
  return (one = { draw, ready });
}
