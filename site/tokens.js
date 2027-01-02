// The values of css/tokens.css for the scripts that draw. A colour comes back resolved for day or night.

let probe;

/** A colour by its name without the dashes, as `rgb(...)`. */
export function colour(name) {
  if (!probe) {
    probe = document.createElement("i");
    probe.hidden = true;
    document.body.append(probe);
  }
  probe.style.color = `var(--${name})`;
  return getComputedStyle(probe).color;
}

/** A colour as its parts from 0 to 255. */
export const parts = (name) => colour(name).match(/[\d.]+/g).slice(0, 3).map(Number);

/** A plain number. */
export const number = (name) => Number(getComputedStyle(document.documentElement).getPropertyValue(`--${name}`));

/** A time in milliseconds. */
export const time = (name) => parseFloat(getComputedStyle(document.documentElement).getPropertyValue(`--${name}`)) * 1000;

export const day = () => document.documentElement.dataset.theme === "light";
