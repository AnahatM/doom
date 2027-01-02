// The menu of a phone: a sheet over the page. While it is open the rest of the page rests. A swipe to the right, the back button,
// Escape and the button that opened it all close it.

const LEAVES = 90; // Pixels that a thumb has to go before the sheet is let go.

export function menu() {
  const sheet = document.querySelector("#menu");
  const bar = document.querySelector("#bar");
  const rest = [document.querySelector(".skip"), document.querySelector("main"), document.querySelector(".foot"), ...bar.querySelectorAll(".brand, .seek:not(#menu *), #turn")].filter(Boolean);
  const open = () => sheet.matches(":popover-open");
  const narrow = matchMedia("(max-width: 52rem)");

  sheet.addEventListener("toggle", (event) => {
    const on = event.newState === "open";
    for (const part of rest) part.inert = on && narrow.matches;
    if (on) sheet.scrollTop = 0;
  });

  sheet.querySelector(".seek").addEventListener("click", () => {
    sheet.hidePopover();
    document.querySelector("#seek").click();
  });

  let from = null;
  const pull = (by) => sheet.style.setProperty("--pull", `${by}px`);
  sheet.addEventListener("touchstart", ({ touches: [touch] }) => { from = { x: touch.clientX, y: touch.clientY, side: null }; }, { passive: true });
  sheet.addEventListener("touchmove", ({ touches: [touch] }) => {
    if (!from) return;
    const [x, y] = [touch.clientX - from.x, touch.clientY - from.y];
    // The first movement decides whether somebody scrolls or closes.
    if (from.side === null && Math.hypot(x, y) > 10) from.side = x > Math.abs(y) * 1.4;
    if (!from.side) return;
    from.by = Math.max(0, x);
    sheet.classList.add("pulled");
    pull(from.by);
  }, { passive: true });
  for (const end of ["touchend", "touchcancel"]) sheet.addEventListener(end, () => {
    sheet.classList.remove("pulled");
    if (from?.by > LEAVES) sheet.hidePopover();
    pull(0);
    from = null;
  });

  // Browsers with CloseWatcher let the back button close a popover by themselves. For the others it is a step in the history.
  if ("CloseWatcher" in window) return;
  let step = false;
  sheet.addEventListener("toggle", (event) => {
    if (event.newState === "open" && narrow.matches) {
      history.pushState({ menu: true }, "");
      step = true;
    } else if (step) {
      step = false;
      history.back();
    }
  });
  addEventListener("popstate", () => {
    step = false;
    if (open()) sheet.hidePopover();
  });
  sheet.addEventListener("click", (event) => {
    const link = event.target.closest("a");
    if (!link || !step || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    addEventListener("popstate", () => location.assign(link.href), { once: true });
    sheet.hidePopover();
  }, { capture: true });
}
