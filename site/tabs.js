// Tabs, with the arrow keys as people expect them. A list says which tab was chosen with the event "chosen".

/** The raised piece of glass below what is chosen. It follows, whoever changes the choice. */
function glides(list) {
  const piece = document.createElement("i");
  piece.className = "glider";
  piece.setAttribute("aria-hidden", "true");
  list.prepend(piece);
  const rest = (shows) => {
    const chosen = list.querySelector("[aria-selected=true], [aria-pressed=true]");
    if (!chosen?.offsetWidth) return;
    piece.style.setProperty("--left", `${chosen.offsetLeft}px`);
    piece.style.setProperty("--wide", `${chosen.offsetWidth}px`);
    list.classList.add("glides");
    // A long row moves so that the chosen one is seen whole, and the page stays where it is.
    if (shows) list.scrollTo({ left: chosen.offsetLeft - (list.clientWidth - chosen.offsetWidth) / 2, behavior: "smooth" });
  };
  new MutationObserver(() => rest(true)).observe(list, { subtree: true, attributeFilter: ["aria-selected", "aria-pressed"] });
  new ResizeObserver(() => rest(false)).observe(list);
  document.fonts?.ready.then(() => rest(false));
  rest(false);
  if (list.getAttribute("role") === "tablist") return;
  // Buttons that filter or choose something answer to the arrow keys too.
  list.addEventListener("keydown", (event) => {
    const some = [...list.querySelectorAll("button")], step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const next = some[(some.indexOf(document.activeElement) + step + some.length) % some.length];
    next.focus();
    next.click();
  });
}

export function tabs() {
  for (const list of document.querySelectorAll(".tabs")) glides(list);
  for (const list of document.querySelectorAll("[role=tablist]")) {
    const all = [...list.querySelectorAll("[role=tab]")];
    const choose = (tab) => {
      for (const other of all) {
        other.setAttribute("aria-selected", String(other === tab));
        other.tabIndex = other === tab ? 0 : -1;
        const panel = document.getElementById(other.getAttribute("aria-controls"));
        // Some browsers find words in what is closed, and say so before they show it.
        panel.hidden = other === tab ? false : "findable" in panel.dataset ? "until-found" : true;
      }
      list.dispatchEvent(new CustomEvent("chosen", { detail: tab }));
    };
    for (const tab of all) document.getElementById(tab.getAttribute("aria-controls")).addEventListener("beforematch", () => choose(tab));
    // An address can name a panel, or something in it.
    const named = () => {
      const goal = location.hash.length > 1 && document.getElementById(decodeURIComponent(location.hash.slice(1)));
      const tab = goal && all.find((one) => document.getElementById(one.getAttribute("aria-controls")).contains(goal));
      if (tab) choose(tab);
    };
    addEventListener("hashchange", named);
    named();
    list.addEventListener("click", (event) => {
      const tab = event.target.closest("[role=tab]");
      if (tab) choose(tab);
    });
    list.addEventListener("keydown", (event) => {
      const at = all.indexOf(document.activeElement);
      const to = { ArrowRight: at + 1, ArrowDown: at + 1, ArrowLeft: at - 1, ArrowUp: at - 1, Home: 0, End: all.length - 1 }[event.key];
      if (to === undefined) return;
      event.preventDefault();
      const next = all[(to + all.length) % all.length];
      choose(next);
      next.focus();
    });
    // The command for the computer that somebody sits at comes first.
    const own = list.querySelector(`[data-system="${/Windows/.test(navigator.userAgent) ? "windows" : "unix"}"]`);
    if (own && own.getAttribute("aria-selected") !== "true") choose(own);
  }
}
