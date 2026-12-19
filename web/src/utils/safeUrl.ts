/**
 * Returns the URL only if it is an http(s) address, so settings or search results can never
 * turn a link into `javascript:` or `data:` code. Anything else becomes undefined.
 */
export function safeHttpUrl(url: string | null | undefined): string | undefined {
  if (!url) return undefined;
  try {
    const u = new URL(url, window.location.origin);
    return u.protocol === 'http:' || u.protocol === 'https:' ? u.toString() : undefined;
  } catch {
    return undefined;
  }
}
