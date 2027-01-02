// Draws the map of the knowledge: cut stones, fibres of light and the haze of each group, with WebGL 2. graph.js says where all of it
// is. Everything of one kind is one call: a stone is a square on which the shader cuts eight large and six small faces.

const HEAD = "#version 300 es\nprecision highp float;\n";
const EYE = `uniform mat4 view; uniform vec2 size; uniform float day, time;
`;
const STONE = [HEAD + EYE + `in vec2 corner; in vec4 at, tint; in vec2 state; out vec2 q; out vec3 tone; out vec2 lit; flat out float turn;
void main() { vec4 p = view * vec4(at.xyz, 1.); float r = at.w * 1.06; p.xy += corner * r * vec2(size.y / size.x, 1.); q = corner * 1.06; tone = tint.rgb; lit = state; turn = at.x * 9. + at.z * 7. + time * .25 * tint.a; gl_Position = p; }`,
HEAD + `in vec2 q; in vec3 tone; in vec2 lit; flat in float turn; uniform float day; out vec4 o;
// The faces of a stone: eight large ones and six small. Its middle is at 0.
void main() {
  float c = cos(turn), s = sin(turn), a = -9., b = 9., e = 9.; mat3 m = mat3(c, 0, -s, 0, 1, 0, s, 0, c) * mat3(1, 0, 0, 0, .94, .34, 0, -.34, .94); vec3 p = m * vec3(q, 2.), d = m * vec3(0, 0, -1), n, f;
  for (int i = 0; i < 14; i++) {
    vec3 k = i < 8 ? vec3(i & 1, (i >> 1) & 1, i >> 2) * 2. - 1. : i < 10 ? vec3(float(i) * 2. - 17., 0, 0) : i < 12 ? vec3(0, float(i) * 2. - 21., 0) : vec3(0, 0, float(i) * 2. - 25.);
    k *= i < 8 ? .57735 : 1.; float w = i < 8 ? .70 : .86, v = dot(k, d), h = w - dot(k, p);
    if (abs(v) < 1e-4) { if (h < 0.) discard; continue; } float t = h / v; if (v < 0.) { if (t > a) { e = t - a; a = t; n = k; } else e = min(e, a - t); } else if (t < b) { b = t; f = k; } }
  if (a > b) discard;
  vec3 N = transpose(m) * n, F = transpose(m) * f, L = normalize(vec3(-.5, .72, .48)); float front = max(dot(N, L), 0.), back = max(dot(-F, L), 0.), deep = b - a;
  float edge = smoothstep(.10, .0, e) * (.35 + .65 * front), rim = smoothstep(.22, .0, deep), spark = pow(max(dot(reflect(vec3(0, 0, -1), N), L), 0.), 14.);
  vec3 col = tone * (.10 + .42 * front + .30 * back * back + lit.x * .55 * exp(-dot(q, q) * 1.6)) + vec3(.92, 1., .88) * (spark * .75 + edge * .42 + rim * .12); float alpha = .80 + .2 * edge;
  if (day > .5) { col = tone * (.55 + .5 * front) + vec3(1) * (spark * .55 + back * .22) - edge * .12; alpha = .92; }
  o = vec4(clamp(col, 0., 1.) * alpha, alpha) * lit.y; }`];
const FIBRE = [HEAD + EYE + `in vec2 corner; in vec4 a, b; in vec4 tint; in vec2 span; out float s, t; out vec4 tone; out float fast;
void main() { vec4 p = view * vec4(a.xyz, 1.), r = view * vec4(b.xyz, 1.); vec2 P = p.xy / p.w, R = r.xy / r.w, d = (R - P) * vec2(size.x / size.y, 1.); vec2 n = normalize(vec2(-d.y, d.x) + 1e-6) * vec2(size.y / size.x, 1.); float k = corner.x * .5 + .5; vec4 c = mix(p, r, k); c.xy += n * corner.y * a.w * c.w * 2. / size.y; s = corner.y; t = mix(span.x, span.y, k); tone = tint; fast = b.w; gl_Position = c; }`,
HEAD + `in float s, t, fast; in vec4 tone; uniform float time, day; out vec4 o;
void main() { float body = exp(-s * s * 5.), run = fast > 0. ? exp(-pow(fract(t - time * fast) - .5, 2.) * 90.) : 0.; float a = tone.a * body * (1. + run * 2.6); vec3 c = mix(tone.rgb, vec3(.95, 1., .85), run * .7 * (1. - day)); o = day > .5 ? vec4(c * a, a) : vec4(c * a, a * .0); }`];
const HAZE = [HEAD + EYE + `in vec2 corner; in vec4 at, tint; out vec2 q; out vec4 tone; void main() { vec4 p = view * vec4(at.xyz, 1.); p.xy += corner * at.w * vec2(size.y / size.x, 1.); q = corner; tone = tint; gl_Position = p; }`,
HEAD + `in vec2 q; in vec4 tone; uniform float day; out vec4 o; void main() { float a = tone.a * pow(max(0., 1. - dot(q, q)), 2.2); o = vec4(tone.rgb * a, day > .5 ? a : 0.); }`];

export function stars(canvas) {
  const gl = canvas.getContext("webgl2", { alpha: true, premultipliedAlpha: true, antialias: true });
  if (!gl) return null;
  const corners = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, corners);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
  /** One kind of thing: its shader, and what each one of it has. */
  const kind = ([vertex, fragment], fields) => {
    const program = gl.createProgram();
    for (const [type, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
      const shader = gl.createShader(type);
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS) && !gl.isContextLost()) console.error(gl.getShaderInfoLog(shader));
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    const mesh = gl.createVertexArray(), buffer = gl.createBuffer(), stride = fields.reduce((n, [, count]) => n + count, 0);
    gl.bindVertexArray(mesh);
    gl.bindBuffer(gl.ARRAY_BUFFER, corners);
    const corner = gl.getAttribLocation(program, "corner");
    gl.enableVertexAttribArray(corner);
    gl.vertexAttribPointer(corner, 2, gl.FLOAT, false, 0, 0);
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    let from = 0;
    for (const [name, count] of fields) {
      const slot = gl.getAttribLocation(program, name);
      if (slot >= 0) { gl.enableVertexAttribArray(slot); gl.vertexAttribPointer(slot, count, gl.FLOAT, false, stride * 4, from * 4); gl.vertexAttribDivisor(slot, 1); }
      from += count;
    }
    const at = Object.fromEntries(["view", "size", "day", "time"].map((name) => [name, gl.getUniformLocation(program, name)]));
    return (data, { view, day, time }) => {
      if (!data.length) return;
      gl.useProgram(program);
      gl.bindVertexArray(mesh);
      gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
      gl.bufferData(gl.ARRAY_BUFFER, data, gl.DYNAMIC_DRAW);
      gl.uniformMatrix4fv(at.view, false, view);
      gl.uniform2f(at.size, canvas.width, canvas.height);
      gl.uniform1f(at.day, day ? 1 : 0);
      gl.uniform1f(at.time, time);
      gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, data.length / stride);
    };
  };
  const haze = kind(HAZE, [["at", 4], ["tint", 4]]), fibres = kind(FIBRE, [["a", 4], ["b", 4], ["tint", 4], ["span", 2]]), stones = kind(STONE, [["at", 4], ["tint", 4], ["state", 2]]);
  return (scene) => {
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    haze(scene.haze, scene);
    fibres(scene.fibres, scene);
    stones(scene.stones, scene);
  };
}
