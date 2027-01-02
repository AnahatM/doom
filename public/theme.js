// Day or night, before the page is painted. The system decides until somebody presses the switch in the bar, and that choice
// is remembered. Small, and the only script that the page waits for.
(() => {
  const root = document.documentElement;
  const system = matchMedia("(prefers-color-scheme: light)");
  const kept = () => {
    try {
      return localStorage.getItem("theme");
    } catch {
      return null;
    }
  };
  const wanted = () => (system.matches ? "light" : "dark");
  function set() {
    const own = kept();
    const to = own === "light" || own === "dark" ? own : wanted();
    if (root.dataset.theme === to) return;
    root.dataset.theme = to;
    document.dispatchEvent(new Event("theme"));
  }
  /** Changes between the two. Who comes back to what the system says follows the system again. */
  root.turn = () => {
    const to = root.dataset.theme === "light" ? "dark" : "light";
    try {
      if (to === wanted()) localStorage.removeItem("theme");
      else localStorage.setItem("theme", to);
    } catch {
      // Without a place to remember it, it holds for this page.
    }
    root.dataset.theme = to;
    document.dispatchEvent(new Event("theme"));
  };
  system.addEventListener("change", set);
  addEventListener("storage", (event) => event.key === "theme" && set());
  set();
})();
