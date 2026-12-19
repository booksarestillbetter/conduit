/** Human-readable size, e.g. 1.50 GB. Handles 0, fractions and anything up to exabytes. */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB', 'PB', 'EB'];
  const i = Math.min(units.length - 1, Math.max(0, Math.floor(Math.log(bytes) / Math.log(1024))));
  return `${(bytes / Math.pow(1024, i)).toFixed(i === 0 ? 0 : 2)} ${units[i]}`;
}

/** TMDB page for a movie or a show (TMDB keeps them under different paths). */
export function tmdbUrl(tmdbId: number | string, itemType?: string | null): string {
  const kind = itemType === 'series' || itemType === 'tv' ? 'tv' : 'movie';
  return `https://www.themoviedb.org/${kind}/${tmdbId}`;
}

/** The Arr app that handles an item type: series → Sonarr, music → Lidarr, otherwise Radarr. */
export function arrAppLabel(itemType?: string | null): string {
  if (itemType === 'series' || itemType === 'tv') return 'Sonarr';
  if (itemType === 'music') return 'Lidarr';
  return 'Radarr';
}
