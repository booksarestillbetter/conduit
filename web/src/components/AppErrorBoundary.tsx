import React from 'react';

const RELOAD_KEY = 'conduit.reloadedForUpdate';

/** True for the errors a browser gives when a page file from an older build is gone. */
function isStaleBuildError(err: unknown): boolean {
  const msg = err instanceof Error ? err.message : String(err);
  return /dynamically imported module|Importing a module script failed|error loading dynamically imported|Unable to preload CSS|ChunkLoadError/i.test(msg);
}

/**
 * Reload once when Conduit was updated while this tab was open: the tab asks for page files
 * from the old build, which the server no longer has. The session flag stops a reload loop.
 */
function reloadOnceForNewVersion(): boolean {
  if (sessionStorage.getItem(RELOAD_KEY)) return false;
  sessionStorage.setItem(RELOAD_KEY, String(Date.now()));
  window.location.reload();
  return true;
}

if (typeof window !== 'undefined') {
  window.addEventListener('vite:preloadError', (event) => {
    if (reloadOnceForNewVersion()) event.preventDefault();
  });
  // A good load clears the flag, so the next update can reload again.
  window.addEventListener('load', () => setTimeout(() => sessionStorage.removeItem(RELOAD_KEY), 10_000));
}

interface State {
  error: Error | null;
}

/** Shows what went wrong instead of a blank page when part of the app fails to draw. */
export class AppErrorBoundary extends React.Component<{ children: React.ReactNode }, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: React.ErrorInfo) {
    console.error('Conduit UI error:', error, info.componentStack);
    if (isStaleBuildError(error)) reloadOnceForNewVersion();
  }

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    const stale = isStaleBuildError(error);
    return (
      <div className="min-h-screen flex items-center justify-center bg-slate-950 p-6 text-slate-200">
        <div className="max-w-xl w-full rounded-2xl border border-slate-800 bg-slate-900 p-6 space-y-4">
          <h1 className="text-lg font-semibold text-white">
            {stale ? 'Conduit was updated' : 'Something went wrong on this page'}
          </h1>
          <p className="text-sm text-slate-400">
            {stale
              ? 'This tab was opened before the update. Reload to get the new version.'
              : 'Reloading usually fixes it. If it keeps happening, the message below says what failed.'}
          </p>
          {!stale && (
            <pre className="max-h-48 overflow-auto rounded-lg bg-slate-950 p-3 text-xs text-rose-300 whitespace-pre-wrap">
              {error.message}
            </pre>
          )}
          <div className="flex gap-2">
            <button
              type="button"
              className="rounded-lg bg-sky-600 px-4 py-2 text-sm font-medium text-white hover:bg-sky-500"
              onClick={() => window.location.reload()}
            >
              Reload
            </button>
            {!stale && (
              <button
                type="button"
                className="rounded-lg border border-slate-700 px-4 py-2 text-sm text-slate-300 hover:bg-slate-800"
                onClick={() => {
                  this.setState({ error: null });
                  window.location.assign('/');
                }}
              >
                Go to the dashboard
              </button>
            )}
          </div>
        </div>
      </div>
    );
  }
}
