import { Sliders, CheckCircle2, XCircle, Gauge, Terminal } from 'lucide-react';
import { DataCheckPanel } from '../../components/DataCheckPanel';
import type { AppConfig } from '../../types';
import type { SettingsState } from './state';

/** Settings → the "rules" tab. */
export default function RulesTab({ s, config }: { s: SettingsState; config: AppConfig }) {
  const {
    setConfig,
    regexTestStr,
    setRegexTestStr,
    regexResult,
    evaluatingRegex,
    handleTestRegex,
  } = s;
  return (
    <>
      <div className="space-y-8 max-w-5xl">
        {/* Error Pipeline & MediaReplacer Engine */}
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-5">
          <div className="flex items-center justify-between border-b border-slate-800 pb-3">
            <div className="flex items-center space-x-2.5">
              <div className="rounded-lg bg-rose-500/10 p-2 text-rose-400 border border-rose-500/20">
                <Sliders className="h-5 w-5" />
              </div>
              <div>
                <h2 className="text-base font-bold text-slate-100">Error Pipeline & MediaReplacer Engine</h2>
                <p className="text-xs text-slate-400">Automate detection and re-search of trumped / unregistered torrents.</p>
              </div>
            </div>
            <label className="flex items-center space-x-2 text-sm text-slate-300">
              <input
                type="checkbox"
                checked={config.rule_pipeline.enabled}
                onChange={(e) => setConfig({
                  ...config,
                  rule_pipeline: { ...config.rule_pipeline, enabled: e.target.checked },
                })}
                className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
              />
              <span>Enable Rule Pipeline</span>
            </label>
          </div>

          <div className="space-y-4">
            <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
              <label className="flex items-center space-x-2.5 text-sm text-slate-300">
                <input
                  type="checkbox"
                  checked={config.rule_pipeline.auto_delete_unregistered}
                  onChange={(e) => setConfig({
                    ...config,
                    rule_pipeline: { ...config.rule_pipeline, auto_delete_unregistered: e.target.checked },
                  })}
                  className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                />
                <span>Auto-delete unregistered torrents and their downloaded data from the fetcher (never the library)</span>
              </label>

              <label className="flex items-center space-x-2.5 text-sm text-slate-300">
                <input
                  type="checkbox"
                  checked={config.rule_pipeline.auto_trigger_media_replacer}
                  onChange={(e) => setConfig({
                    ...config,
                    rule_pipeline: { ...config.rule_pipeline, auto_trigger_media_replacer: e.target.checked },
                  })}
                  className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                />
                <span>Ask Sonarr/Radarr to search for a replacement</span>
              </label>

              <label className="flex items-center space-x-2.5 text-sm text-slate-300">
                <input
                  type="checkbox"
                  checked={config.rule_pipeline.auto_verify_corrupt ?? true}
                  onChange={(e) => setConfig({
                    ...config,
                    rule_pipeline: { ...config.rule_pipeline, auto_verify_corrupt: e.target.checked },
                  })}
                  className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                />
                <span>Repair damaged downloads: verify them, so the fetcher downloads the bad pieces again, then replace the library's copy</span>
              </label>
            </div>

            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Unregistered / Dead Tracker Error Regex Pattern
              </label>
              <input
                type="text"
                value={config.rule_pipeline.unregistered_pattern}
                onChange={(e) => setConfig({
                  ...config,
                  rule_pipeline: { ...config.rule_pipeline, unregistered_pattern: e.target.value },
                })}
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm font-mono text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>

            {/* Interactive Regex Tester Simulator */}
            <div className="rounded-xl border border-slate-800 bg-slate-800/30 p-4 space-y-3">
              <div className="flex items-center justify-between">
                <span className="text-xs font-bold uppercase tracking-wider text-slate-400 flex items-center space-x-1.5">
                  <Terminal className="h-3.5 w-3.5 text-brand-400" />
                  <span>Interactive Regex Tester Simulator</span>
                </span>
                <button
                  type="button"
                  onClick={handleTestRegex}
                  disabled={evaluatingRegex}
                  className="rounded-lg bg-slate-800 px-3 py-1 text-xs font-semibold text-brand-400 hover:bg-slate-700 disabled:opacity-50"
                >
                  {evaluatingRegex ? 'Evaluating...' : 'Evaluate Regex'}
                </button>
              </div>

              <input
                type="text"
                value={regexTestStr}
                onChange={(e) => setRegexTestStr(e.target.value)}
                placeholder="Enter sample tracker error message here..."
                className="w-full rounded-lg border border-slate-700 bg-slate-900 py-1.5 px-3 text-xs font-mono text-slate-200 focus:border-brand-500 focus:outline-none"
              />

              {regexResult && (
                <div className={`rounded-lg p-2.5 text-xs font-mono flex items-center space-x-2 ${
                  regexResult.matched
                    ? 'bg-emerald-500/10 border border-emerald-500/30 text-emerald-400'
                    : 'bg-rose-500/10 border border-rose-500/30 text-rose-400'
                }`}>
                  {regexResult.matched ? (
                    <>
                      <CheckCircle2 className="h-4 w-4 shrink-0" />
                      <span>MATCHED! Error message triggers auto-purge and MediaReplacer re-search.</span>
                    </>
                  ) : (
                    <>
                      <XCircle className="h-4 w-4 shrink-0" />
                      <span>NO MATCH. {regexResult.error ? `Regex Error: ${regexResult.error}` : 'String did not match pattern.'}</span>
                    </>
                  )}
                </div>
              )}
            </div>
          </div>
        </div>

        <DataCheckPanel config={config} setConfig={setConfig} />

        {/* Space Management & Auto-Purge Engine */}
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-5">
          <div className="flex items-center justify-between border-b border-slate-800 pb-3">
            <div className="flex items-center space-x-2.5">
              <div className="rounded-lg bg-purple-500/10 p-2 text-purple-400 border border-purple-500/20">
                <Gauge className="h-5 w-5" />
              </div>
              <div>
                <h2 className="text-base font-bold text-slate-100">Space Management & Auto-Purge Engine</h2>
                <p className="text-xs text-slate-400">Frees disk space when it runs low by removing the most-seeded torrents first.</p>
              </div>
            </div>
            <label className="flex items-center space-x-2 text-sm text-slate-300">
              <input
                type="checkbox"
                checked={config.space_manager.enabled}
                onChange={(e) => setConfig({
                  ...config,
                  space_manager: { ...config.space_manager, enabled: e.target.checked },
                })}
                className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
              />
              <span>Enable Space Manager</span>
            </label>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Global Min Free Space (GB)
              </label>
              <input
                type="number"
                value={config.space_manager.global_min_space_gb}
                onChange={(e) => setConfig({
                  ...config,
                  space_manager: { ...config.space_manager, global_min_space_gb: Number(e.target.value) },
                })}
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Check Interval (Seconds)
              </label>
              <input
                type="number"
                value={config.space_manager.check_interval_secs}
                onChange={(e) => setConfig({
                  ...config,
                  space_manager: { ...config.space_manager, check_interval_secs: Number(e.target.value) },
                })}
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Max Purges Per Cycle
              </label>
              <input
                type="number"
                value={config.space_manager.max_purges_per_cycle}
                onChange={(e) => setConfig({
                  ...config,
                  space_manager: { ...config.space_manager, max_purges_per_cycle: Number(e.target.value) },
                })}
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>
          </div>

          <div className="pt-4 border-t border-slate-800/80 space-y-3">
            <h3 className="text-xs font-bold text-slate-300 uppercase tracking-wider">What Can Be Removed</h3>
            <p className="text-xs text-slate-400 leading-relaxed">
              Torrents with both the longest seed time and the highest ratio go first, and only as many as needed to get back above the minimum. Nodes sharing the same storage are handled together.
            </p>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-3 pt-2">
              <div>
                <label className="block text-xs font-semibold text-slate-400 mb-1">
                  Minimum Seed Time (Days)
                </label>
                <input
                  type="number"
                  min="0"
                  step="1"
                  value={config.space_manager.min_seed_days}
                  onChange={(e) => setConfig({
                    ...config,
                    space_manager: { ...config.space_manager, min_seed_days: Number(e.target.value) },
                  })}
                  className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                />
                <span className="text-[10px] text-slate-500 mt-0.5 block">Never remove a torrent that has seeded for less than this</span>
              </div>

              <div>
                <label className="block text-xs font-semibold text-slate-400 mb-1">
                  Minimum Ratio
                </label>
                <input
                  type="number"
                  min="0"
                  step="0.1"
                  value={config.space_manager.min_seed_ratio}
                  onChange={(e) => setConfig({
                    ...config,
                    space_manager: { ...config.space_manager, min_seed_ratio: Number(e.target.value) },
                  })}
                  className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                />
                <span className="text-[10px] text-slate-500 mt-0.5 block">Never remove a torrent below this ratio. 0 = no minimum</span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </>
  );
}
