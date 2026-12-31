// The control bar at the left of the Office: zoom, reset, the areas, the styles, what needs you, and help.
// The page renders its markup (`<template id="office-bar">`); this clones it and wires the
// buttons and their keys. The camera moves themselves belong to office.js.

const SEEN = "loopx_office_help";

function firstVisit() {
  try {
    if (localStorage.getItem(SEEN)) return false;
    localStorage.setItem(SEEN, "1");
    return true;
  } catch {
    return false;
  }
}

/// Whether a key pressed on `el` is text for a field, or belongs to the chat or a dialog.
const typing = (el) => !!(el && el.closest && el.closest("input, textarea, select, [contenteditable]:not([contenteditable='false']), #ai-panel, dialog"));

/// `createBar(root, {zoom(factor), reset(), area(index), next(), style(id), autoHelp})` returns
/// `{setNeeds(count), setStyle(id), close(), dispose()}`; null when the page has no bar.
export function createBar(root, { zoom, reset, area, next, style, autoHelp }) {
  const template = document.getElementById("office-bar");
  if (!template) return null;
  const el = template.content.firstElementChild.cloneNode(true);
  const button = (act) => el.querySelector(`[data-act='${act}']`);
  const popovers = { areas: el.querySelector(".office-areas"), styles: el.querySelector(".office-styles"), help: el.querySelector(".office-help") };
  const areas = [...popovers.areas.querySelectorAll("button")];

  /// Opens the popover `name` and closes the other; null closes both. True when one was open.
  function show(name) {
    let was = false;
    for (const [k, p] of Object.entries(popovers)) {
      was = was || !p.hidden;
      p.hidden = k !== name;
      button(k).setAttribute("aria-expanded", String(k === name));
    }
    return was;
  }
  const toggle = (name) => show(popovers[name].hidden ? name : null);
  const go = (i) => {
    show(null);
    area(i);
  };
  const acts = {
    in: () => zoom(0.75),
    out: () => zoom(1 / 0.75),
    reset: () => {
      show(null);
      reset();
    },
    next: () => {
      show(null);
      if (!button("next").hidden) next();
    },
    areas: () => {
      toggle("areas");
    },
    styles: () => toggle("styles"),
    help: () => toggle("help"),
  };
  for (const [act, run] of Object.entries(acts)) button(act).addEventListener("click", run);
  areas.forEach((b, i) =>
    b.addEventListener("click", () => {
      go(i);
      button("areas").focus({ preventScroll: true });
    }),
  );

  for (const b of popovers.styles.querySelectorAll("button")) {
    b.addEventListener("click", () => {
      show(null);
      button("styles").focus({ preventScroll: true });
      style(b.dataset.style);
    });
  }

  const KEYS = { "+": "in", "=": "in", "-": "out", 0: "reset", n: "next", N: "next", s: "styles", S: "styles", "?": "help" };
  function onKey(e) {
    if (e.key === "Escape") {
      // A dialog or the chat closes itself.
      if (e.target && e.target.closest && e.target.closest("dialog, #ai-panel")) return;
      const inside = el.contains(document.activeElement) && document.activeElement;
      const from = Object.keys(popovers).find((k) => !popovers[k].hidden);
      if (!show(null)) return;
      // Only the popover closes, not the card behind it.
      e.preventDefault();
      e.stopImmediatePropagation();
      if (inside) button(from).focus({ preventScroll: true });
      return;
    }
    if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || typing(e.target)) return;
    const n = Number(e.key);
    if (n >= 1 && n <= areas.length) go(n - 1);
    else if (Object.hasOwn(KEYS, e.key)) {
      acts[KEYS[e.key]]();
      // Opened by its key, the menu is worked by keys too.
      if (!popovers.styles.hidden && KEYS[e.key] === "styles") popovers.styles.querySelector("[aria-pressed='true']")?.focus({ preventScroll: true });
    }
    else return;
    e.preventDefault();
  }
  const onDown = (e) => !el.contains(e.target) && show(null);
  document.addEventListener("keydown", onKey, true);
  document.addEventListener("pointerdown", onDown, true);
  root.append(el);
  if (autoHelp && firstVisit()) show("help");

  return {
    /// How many items wait for the user; the button is hidden at none.
    setNeeds(count) {
      const b = button("next");
      b.hidden = !count;
      b.setAttribute("aria-label", (b.dataset.counted || "").replace("{count}", count));
      b.querySelector(".office-bar-count").textContent = count > 99 ? "99+" : String(count);
    },
    /// Marks the style on screen.
    setStyle(id) {
      for (const b of el.querySelectorAll("[data-style]")) b.setAttribute("aria-pressed", String(b.dataset.style === id));
    },
    close: () => show(null),
    dispose() {
      document.removeEventListener("keydown", onKey, true);
      document.removeEventListener("pointerdown", onDown, true);
      el.remove();
    },
  };
}
