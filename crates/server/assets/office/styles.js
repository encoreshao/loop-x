// The office styles: which there are, which one this browser shows, and loading one. Each is a
// building of its own in styles/<id>.js; only the one shown is downloaded.

const V = new URL(import.meta.url).search, KEY = "loopx_office_style";

export const STYLES = ["riverside", "orchard", "campus", "skyline", "greenhouse", "loft", "kyoto"];

/// The style kept in this browser; anything unknown is the first one.
export function savedStyle() {
  try {
    const id = localStorage.getItem(KEY);
    if (STYLES.includes(id)) return id;
  } catch {}
  return STYLES[0];
}
export function keepStyle(id) {
  try {
    localStorage.setItem(KEY, id);
  } catch {}
}
/// The building description of `id`. A failed download can be tried again: browsers remember a
/// failed import for its exact address.
let tries = 0;
export async function loadStyle(id) {
  const url = `./styles/${id}.js${V}`;
  try {
    return (await import(tries ? `${url}${V ? "&" : "?"}try=${tries}` : url)).default;
  } catch (e) {
    tries += 1;
    throw e;
  }
}
