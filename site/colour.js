// Colours for code: the same words in the editor, the examples and the guides. Gives HTML for one line.

const DOOM =
  /(\/\/.*)|("(?:[^"\\\n]|\\.)*"?)|\b(module|needs|import|fn|let|if|else|while|for|in|return|match|some|none|true|false|struct|pub|route|login|public|guard|shared|requires|ensures|GET|POST|PUT|PATCH|DELETE)\b|\b([A-Z]\w*)\b|\b([a-z_]\w*(?:\.\w+)?)(?=\(|\[\w+(?:\[\w+\])?\]\()|\b(\d+)\b|(=>|->|[=!<>]=|&&|\|\||[{}()[\],;:=<>+*/%-])/g;
const KINDS = ["note", "text", "key", "type", "call", "count", "mark"];
const SHELL = /(#.*|\/\/.*)|("[^"]*"?|'[^']*'?)|(?:^|(?<=[|&;]\s*))(\s*\$?\s*)([\w./~-]+)|(?<=\s)(--?[\w-]+)|(https?:\/\/[^\s|]+)/g;
const DATA = /("(?:[^"\\]|\\.)*")(?=\s*:)|("(?:[^"\\]|\\.)*")|\b(true|false|null)\b|(-?\b\d+\b)|([{}[\],:])/g;

export function escaped(text) {
  return text.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]);
}
const span = (kind, text) => `<span class="${kind}">${escaped(text)}</span>`;

function walk(line, pattern, paint) {
  let out = "";
  let at = 0;
  for (const match of line.matchAll(pattern)) {
    out += escaped(line.slice(at, match.index)) + paint(match);
    at = match.index + match[0].length;
  }
  return out + escaped(line.slice(at));
}

/** A text of the language: the values in it stand out, because they are what the compiler looks at. */
function woven(text) {
  let out = "";
  let at = 0;
  for (const hole of text.matchAll(/\{\{|\}\}|\{(\w+)\}/g)) {
    if (!hole[1]) continue;
    out += span("text", text.slice(at, hole.index)) + span("hole", hole[0]);
    at = hole.index + hole[0].length;
  }
  return out + span("text", text.slice(at));
}

export function doom(line) {
  return walk(line, DOOM, (match) => {
    const kind = KINDS[match.findIndex((group, i) => i > 0 && group !== undefined) - 1];
    return kind === "text" ? woven(match[0]) : span(kind, match[0]);
  });
}

function shell(line) {
  return walk(line, SHELL, ([all, note, text, space, word, flag]) => {
    if (note) return span("note", note);
    if (text) return span("text", text);
    if (word) return span("mark", space) + span("key", word);
    return span(flag ? "type" : "call", all);
  });
}

function data(line) {
  return walk(line, DATA, ([all, name, text, word, number]) => span(name ? "call" : text ? "text" : word ? "key" : number ? "count" : "mark", all));
}

/** Colours a block that is already on the page. What it is written in can be read off it. */
export function colour(block) {
  const text = block.textContent;
  const kind = /^(module|needs|login|route|(pub )?fn|struct|let|import) /m.test(text) ? doom : /^\s*[{["]/.test(text) && /":/.test(text) ? data : /^\s*(\$ |doom |cargo |git |curl |irm |python3? |cd |\.\/)/m.test(text) ? shell : null;
  if (kind) block.innerHTML = text.split("\n").map(kind).join("\n");
}
