/** Opens the page about one movie or show. Name it by what's at hand. */
export function openTitle(by: { tmdb?: number | null; tvdb?: number | null; grab?: string; download?: string | null }) {
  const found = (['tmdb', 'tvdb', 'grab', 'download'] as const).find((k) => by[k]);
  if (!found) return;
  window.history.pushState(null, '', `/title?${found}=${encodeURIComponent(String(by[found]))}`);
  // App listens for this to follow the address.
  window.dispatchEvent(new PopStateEvent('popstate'));
}
