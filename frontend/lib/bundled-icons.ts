const iconRoot = "/icons/";
const warmLimit = 12;
const cacheLimit = 48;
const loaded = new Map<string, HTMLImageElement>();
const waiting = new Set<string>();
let active = 0;

/** Speculatively decode only a small group of packaged SVGs. */
export function warmBundledIcons(urls: readonly (string | undefined)[]) {
  if (typeof Image === "undefined" || document.visibilityState === "hidden") return;
  for (const candidate of urls.slice(0, warmLimit)) {
    if (!candidate?.startsWith(iconRoot) || waiting.size >= warmLimit) continue;
    if (!loaded.has(candidate)) waiting.add(candidate);
  }
  start();
}

function start() {
  if (document.visibilityState === "hidden") {
    waiting.clear();
    return;
  }
  while (active < 2 && waiting.size) {
    const url = waiting.values().next().value!;
    waiting.delete(url);
    const image = new Image();
    loaded.set(url, image);
    image.decoding = "async";
    image.src = url;
    active++;
    void image.decode().catch(() => { loaded.delete(url); }).finally(() => {
      active--;
      if (loaded.size > cacheLimit) loaded.delete(loaded.keys().next().value!);
      start();
    });
  }
}
