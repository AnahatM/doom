// The one script of a live page (SPEC.md section 14.15). A form, a link to the same page and the clock ask the server for the
// page as it is now, and only what is different changes: focus, typed text, scrolling and open windows stay. Other pages load
// as ever, and what the script cannot do, the browser does without it. What is sent has no comments and no needless blanks.
//
// What somebody chose, typed or is about to press belongs to a record. If it is not certain that something is the same as
// before, it is something new, and nothing of the old goes over to it.
(() => {
// A field named "action" hides that property of its form, and a picture named "hidden" that of the document. So these are
// asked through the prototype, which nobody can name: $.reset(form) calls the function, whatever is in the form.
const $ = new Proxy({}, { get: (_, name) => (node, ...given) => {
  const own = Reflect.get(Object.getPrototypeOf(node), name, node);
  return typeof own == 'function' ? own.apply(node, given) : own;
} });
const query = (what, page = document) => [...$.querySelectorAll(page, what)];
const said = (node, name) => node instanceof Element ? $.getAttribute(node, name) : null;
const give = (node, name, value) => value == null ? $.removeAttribute(node, name) : $.setAttribute(node, name, value);
const local = (address, url = URL.parse(address, location)) => url?.origin == location.origin && url;
const here = (url) => url?.pathname == location.pathname;
const root = $.documentElement(document), script = $.currentScript(document), busy = (on) => give($.body(document), 'aria-busy', on);
// Nobody may ask more often than every ten seconds.
const often = (seconds) => seconds >= 10 && seconds * 1000;

const FIELDS = 'input:not([type=hidden i]),textarea,select';

let running, changing, native, wrong, timer, typed, quiet, told, stale, shifted, moved, point = [], touched = 0;
let shown = location.search, asked = Date.now(), every = often(said(script, 'data-every')), who = said(script, 'data-session');

// Nothing in an answer may run or lead to code. The policy of the page forbids it as well.
function clean(page) {
  query('script', page).forEach($.remove);
  for (const node of query('*', page)) for (const name of $.getAttributeNames(node))
    if (/^on|doc$/.test(name) || /^(href|src|(form|)action)$/.test(name) && !/^(https?|mailto|tel):/.test(URL.parse(said(node, name), location))) give(node, name);
}

// What a node is, and whether that tells it from others. A link or button that leads elsewhere is another one, so is a choice
// of another value, and a form with another address or other hidden values.
function kind(node) {
  const [tag, type, ...about] = [$.nodeName(node), ...'type id name href action method formaction popovertarget commandfor'.split(' ').map((name) => said(node, name))];
  if (/^(BUTTON|OPTION)$/.test(tag) || /^(hidden|radio|checkbox|submit)$/i.test(type)) about.push(said(node, 'value'));
  if (tag == 'FORM') query('[type=hidden i]', node).forEach((field) => about.push(said(field, 'name'), said(field, 'value')));
  return [[tag, type, ...about].join('\n'), about.some((value) => value != null)];
}

// The first things inside of a node by which its record can be known, and at the end its text.
function marks(node) {
  if (!(node instanceof Element)) return [[]];
  const found = [], inside = $.getElementsByTagName(node, '*');
  let i = 0;
  for (; i < 200 && found.length < 8 && inside[i]; i++) {
    const [mark, certain] = kind(inside[i]);
    if (certain) found.push(mark);
  }
  // Of a large part nobody knows that it is about something else. A field or a button without a mark is not certain at all.
  return [[...found, $.textContent(node)], !inside[i] && (found[0] ? 2 : query('button,' + FIELDS, node)[0] && 1)];
}

// Which old node becomes which new one.
function pairs(before, after) {
  const kinds = new Map(), same = new Map();
  [before, after].forEach((nodes, i) => nodes.forEach((node) => {
    const key = kind(node)[0];
    kinds.has(key) || kinds.set(key, [new Map(), new Map()]);
    kinds.get(key)[i].set(node, marks(node));
  }));
  for (const [old, fresh] of kinds.values()) {
    // Of several that are alike, those are the same that have a mark in common which no other has.
    const [mine, theirs] = [old, fresh].map((nodes) => {
      const owners = new Map();
      nodes.forEach(([all], node) => new Set(all).forEach((mark) => owners.set(mark, owners.has(mark) ? null : node)));
      return owners;
    });
    const alone = old.size + fresh.size == 2;
    old.forEach(([all], node) => {
      const mark = all.find((mark) => mine.get(mark) && theirs.get(mark) && !same.has(theirs.get(mark)));
      if (mark == null) return;
      same.set(theirs.get(mark), node);
      old.delete(node);
      fresh.delete(theirs.get(mark));
    });
    // For the rest their place counts, unless they are about something else, or that is not certain.
    const rest = [...fresh];
    [...old].forEach(([node, [, sure]], i) => {
      const [other, [, also]] = rest[i] ?? [null, []];
      if (other && !(sure == 2 && also == 2 || !alone && (sure == 1 || also == 1))) same.set(other, node);
    });
  }
  return same;
}

// Whether somebody changed this field since the page came.
function filled(field) {
  if ($.nodeName(field) == 'SELECT') {
    const all = [...$.options(field)], given = all.some((option) => $.defaultSelected(option));
    return all.some((option, i) => $.selected(option) != (given || $.multiple(field) ? $.defaultSelected(option) : i == 0));
  }
  return $.value(field) != $.defaultValue(field) || $.checked(field) != $.defaultChecked(field);
}
const fields = (node) => node instanceof Element ? [...($.matches(node, FIELDS) ? [node] : []), ...query(FIELDS, node)] : [];

function change(old, fresh) {
  if ($.isEqualNode(old, fresh)) return;
  if (!(old instanceof Element)) return old.nodeValue = fresh.nodeValue;
  // Whether a window is open is up to the visitor.
  for (const name of [...$.getAttributeNames(old), ...$.getAttributeNames(fresh)])
    if (name != 'open' && said(fresh, name) != said(old, name)) give(old, name, said(fresh, name));
  // What is the same at the end stays, so a new row on top of a long table is only that row.
  const before = [...$.childNodes(old)];
  let after = [...$.childNodes(fresh)], next = null;
  while (before[0] && after[0] && $.isEqualNode(before.at(-1), after.at(-1))) next = before.pop(), after.pop();
  const same = pairs(before, after), stay = new Set(same.values());
  for (const node of before) if (!stay.has(node)) {
    // The clock takes nothing away in which somebody typed. It stands there until it is sent.
    if (quiet && (node == told || fields(node).some(filled))) {
      const again = after.filter((other) => !same.has(other) && ['id', 'action'].some((name) => said(node, name) && said(node, name) == said(other, name)));
      if (!again[1]) after = after.filter((other) => other != again[0]);
    } else shifted = $.remove(node) ?? Date.now();
  }
  for (const other of after.reverse()) {
    const node = same.get(other) ?? other;
    if (node != other) change(node, other);
    if ($.parentNode(node) != old || $.nextSibling(node) != next) {
      if (node instanceof Element) shifted = Date.now();
      $.insertBefore(old, node, next);
    }
    next = node;
  }
}

// Takes the word out of the address for which this page said something, so that a reload does not say it again.
function tidy() {
  const url = new URL(location);
  query('[data-once]').forEach((node) => url.searchParams.delete(said(node, 'data-once')));
  if (url.search != location.search) history.replaceState(null, '', url);
  shown = location.search;
}

// What somebody would press at the place of the pointer.
const under = () => {
  const node = point[1] >= 0 && $.elementFromPoint(document, ...point);
  return node && $.closest(node, 'a,button,input,select,textarea,label,summary');
};

function show(page, by) {
  clean(page);
  quiet = !by;
  const had = $.activeElement(document) ?? root, box = by && $.closest(by, 'dialog,[popover]'), was = under();
  const chosen = query('select').filter((list) => quiet || filled(list)).map((list) => [list, filled(list), [...$.options(list)].filter((option) => $.selected(option))]);
  if (by) {
    told &&= $.remove(told);
    // A message is said again, also if it is the same one.
    query('output').forEach((node) => node.textContent = '');
  }
  change(root, $.documentElement(page));
  // A list forgets its choice when it is put into another order, and takes the first one if the choice is gone. Nobody has to
  // touch a choice to agree with it, so also then it becomes no other, unless the server says which.
  for (const [list, mine, options] of chosen) if ($.isConnected(list)) {
    const all = [...$.options(list)], given = !mine && all.filter((option) => $.defaultSelected(option));
    const left = given[0] ? given : options.filter((option) => all.includes(option));
    all.forEach((option) => option.selected = left.includes(option));
    if (!left[0]) list.selectedIndex = -1;
  }
  const lost = !$.isConnected(had);
  // Whoever is moved loses the focus.
  if (!lost && $.activeElement(document) != had) $.focus(had, { preventScroll: true });
  const now = under(), other = now != was;
  if (!by) return moved = other;
  // The second half of a double click must not reach the button of the next record.
  moved = other && now && $.matches(now, 'button,input') && 2;
  shifted = 0;
  // The server has what was typed into this form, and the address has what a search asks for, unless somebody is still typing.
  query('form').forEach((form) => $.matches(form, form == by ? '[method=get i]' : '[method=post i],:has(input:focus)') || $.reset(form));
  if (box && !wrong) $.nodeName(box) == 'DIALOG' ? $.close(box) : $.hidePopover(box);
  if (wrong || lost) query(wrong ? '[autofocus]' : 'main').forEach((node) => $.focus(node));
}

// Loads a page as ever, and leaves nothing that somebody typed for whoever comes next.
function leave(url) {
  query('form').forEach($.reset);
  fields(root).forEach((field) => $.matches(field, 'textarea,input') && (field.value = $.defaultValue(field)));
  location.assign(url);
}

// Says beside the button what became of a form.
function tell(by, id, text) {
  told &&= $.remove(told);
  told = $.createElement(document, 'p');
  told.textContent = $.textContent(query('#' + id)[0] ?? told) || text;
  give(told, 'role', 'alert');
  $.append(by, told);
}

// `by` is the form or link that asks, or the page if the visitor goes back. Without one it is the clock.
function ask(url, by, data, button) {
  if (changing) return;
  // What somebody does counts more than a search that was still to come.
  by && clearTimeout(timer);
  const last = running, xhr = running = new XMLHttpRequest();
  last?.abort();
  changing = data;
  asked = Date.now();
  stale = false;
  // Neither a change nor each letter of a search is a place to go back to.
  const way = data || typed ? 'replaceState' : 'pushState';
  xhr.open(data ? 'POST' : 'GET', url);
  xhr.responseType = 'document';
  xhr.timeout = 30000;
  xhr.setRequestHeader('Doom-Live', by ? 'page' : 'refresh');
  by && busy(true);
  xhr.onloadend = () => {
    // Only the last request counts.
    if (running != xhr) return;
    running = changing = null;
    const { status, response } = xhr, to = local(xhr.responseURL || 'data:'), [answers, rate] = xhr.getResponseHeader('Doom-Live')?.split(' ') ?? [];
    // Nothing was run, because this route is not live.
    if (status == 412) return native = true, $.requestSubmit(by, button);
    if (to && answers && response?.contentType == 'text/html' && (here(to) || answers == 'POST')) {
      // Somebody else is signed in now, or nobody. This page belongs to whoever was here before.
      if (xhr.getResponseHeader('Doom-Session') != who) return leave(answers == 'POST' ? location : to);
      // Nothing changes under the hands of somebody. The clock tries it again soon.
      if (!by && Date.now() - touched < 1000) return stale = true;
      every = often(rate);
      wrong = answers == 'POST';
      wrong || to.search == location.search || history[way](null, '', to);
      show(response, by);
      return tidy();
    }
    if (!by) {
      // The question for the password waits until somebody does something: they may be typing here. A session that is over
      // ends this page.
      if (status == 406) /\/again$/.test(to.pathname) ? every = 0 : location.assign(to || url);
      return;
    }
    // Another page, such as the one for signing in, loads as ever: 406 is always the answer to a GET. A POST that failed is not sent twice.
    if (status == 406 || !data || to && to.href != url.href) return location.assign(to || url);
    busy();
    // Without an answer nobody knows whether it was done. The page as it is now may show it.
    if (![0, 502, 504].includes(status)) return tell(by, 'live-failed', 'Error ' + status);
    tell(by, 'live-lost', 'No answer came. It may be done all the same, so look before you send it again.');
    stale = true;
  };
  xhr.send(data);
}

onclick = (e) => {
  // Something else came below the pointer, or just now something moved. Nobody meant to press this.
  const other = moved == 2 ? e.detail > 1 : e.detail && (moved || Date.now() - shifted < 300);
  moved = shifted = 0;
  if (other) return e.preventDefault();
  const by = $.closest(e.target, 'a[href]:not([target],[download])'), url = by && local(said(by, 'href'));
  if (!here(url) || url.hash || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
  e.preventDefault();
  ask(url, by);
};

onsubmit = (e) => {
  const { target: by, submitter: button } = e, wants = (name) => said(button, 'form' + name) ?? said(by, name) ?? '';
  const url = local(wants('action')), post = /post/i.test(wants('method'));
  if (native || !url || wants('target') || !post && (!here(url) || wants('method') == 'dialog')) return;
  e.preventDefault();
  let data = new FormData(by, button);
  // Lines end as a browser sends them.
  if (!/multi/.test(wants('enctype'))) data = new URLSearchParams([...data].map(([name, value]) => [name, (value.name ?? value).replace(/\r?\n/g, '\r\n')]));
  if (!post) url.search = data;
  ask(url, by, post && data, button);
};

// A form that follows the typing asks when there is a short rest.
oninput = (e) => {
  const form = $.closest(e.target, '[data-typing=true]');
  clearTimeout(timer);
  if (form) timer = setTimeout(() => { typed = true; $.requestSubmit(form); typed = false; }, 300);
};

onpointermove = onpointerdown = (e) => {
  touched = Date.now();
  if (e.clientX != point[0] || e.clientY != point[1]) moved = false;
  point = [e.clientX, e.clientY];
};
onkeydown = () => touched = Date.now();
onpopstate = () => location.search == shown || ask(local(''), root);
// A page from before a log-out must not come back from the memory of the browser.
onpageshow = (e) => e.persisted && location.reload();
setInterval(() => (stale || every && Date.now() - asked > every) && Date.now() - touched > 1000 && !($.hidden(document) || running || wrong || query(':active')[0]) && ask(local('')), 1000);
tidy();
})();
