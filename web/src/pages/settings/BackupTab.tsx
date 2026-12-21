import { Shield, Download, Upload } from 'lucide-react';
import { runOffsiteBackupNow } from '../../services/api';
import { notify } from '../../context/ToastContext';
import type { AppConfig } from '../../types';
import type { SettingsState } from './state';

/** Settings → the "backup" tab. */
export default function BackupTab({ s, config }: { s: SettingsState; config: AppConfig }) {
  const {
    setConfig,
    backupPass,
    setBackupPass,
    restoreBundle,
    setRestoreBundle,
    restorePass,
    setRestorePass,
    offsiteBackupRunning,
    setOffsiteBackupRunning,
    handleExportBackup,
    handleRestoreBackup,
  } = s;
  return (
    <>
      <div className="space-y-6 max-w-4xl">
      <div className="grid grid-cols-1 md:grid-cols-2 gap-6">
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
          <h2 className="text-base font-bold text-slate-200 flex items-center space-x-2">
            <Download className="h-5 w-5 text-brand-400" />
            <span>Export Encrypted Backup</span>
          </h2>
          <p className="text-sm text-slate-400">
            Download your complete Conduit configuration, encrypted with AES-256-GCM and Argon2id.
          </p>
          <div>
            <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
              Passphrase (Required, 8+ characters)
            </label>
            <input
              type="password"
              value={backupPass}
              onChange={(e) => setBackupPass(e.target.value)}
              placeholder="A passphrase is required — the backup contains every API key and secret in plaintext once decrypted"
              className="w-full rounded-xl border border-slate-700 bg-slate-800 py-2 px-4 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            />
          </div>
          <button
            onClick={handleExportBackup}
            className="w-full flex items-center justify-center space-x-2 rounded-xl bg-brand-600 py-2.5 text-sm font-semibold text-white hover:bg-brand-500"
          >
            <Download className="h-4 w-4" />
            <span>Download Backup File</span>
          </button>
        </div>

        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
          <h2 className="text-base font-bold text-slate-200 flex items-center space-x-2">
            <Upload className="h-5 w-5 text-emerald-400" />
            <span>Restore Backup</span>
          </h2>
          <div>
            <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
              Backup JSON Bundle
            </label>
            <textarea
              value={restoreBundle}
              onChange={(e) => setRestoreBundle(e.target.value)}
              rows={3}
              placeholder="Paste backup JSON content here..."
              className="w-full rounded-xl border border-slate-700 bg-slate-800 p-3 text-xs font-mono text-slate-200 focus:border-brand-500 focus:outline-none"
            />
          </div>
          <div>
            <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
              Passphrase (If encrypted)
            </label>
            <input
              type="password"
              value={restorePass}
              onChange={(e) => setRestorePass(e.target.value)}
              className="w-full rounded-xl border border-slate-700 bg-slate-800 py-2 px-4 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            />
          </div>
          <button
            onClick={handleRestoreBackup}
            className="w-full flex items-center justify-center space-x-2 rounded-xl bg-emerald-600 py-2.5 text-sm font-semibold text-white hover:bg-emerald-500"
          >
            <Upload className="h-4 w-4" />
            <span>Restore Configuration</span>
          </button>
        </div>
      </div>

      <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-base font-bold text-slate-200 flex items-center space-x-2">
              <Shield className="h-5 w-5 text-brand-400" />
              <span>Automated Encrypted Off-Site Backups</span>
            </h2>
            <p className="text-xs text-slate-400">
              Periodically encrypts your config (AES-256-GCM) and writes to a local directory or WebDAV/HTTP PUT target.
            </p>
          </div>
          <label className="flex items-center space-x-2 text-xs font-semibold text-slate-300">
            <input
              type="checkbox"
              checked={!!config.offsite_backup?.enabled}
              onChange={(e) =>
                setConfig({
                  ...config,
                  offsite_backup: {
                    enabled: e.target.checked,
                    interval_hours: config.offsite_backup?.interval_hours ?? 24,
                    retain_count: config.offsite_backup?.retain_count ?? 7,
                    target_type: config.offsite_backup?.target_type ?? 'local',
                    destination: config.offsite_backup?.destination ?? '',
                    passphrase: config.offsite_backup?.passphrase ?? '',
                    auth_username: config.offsite_backup?.auth_username ?? '',
                    auth_secret: config.offsite_backup?.auth_secret ?? '',
                  },
                })
              }
              className="rounded border-slate-700 bg-slate-800 text-brand-500"
            />
            <span>Enable Schedule</span>
          </label>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-3 gap-4 text-xs">
          <div>
            <label className="block font-semibold text-slate-400 mb-1">Target Type</label>
            <select
              value={config.offsite_backup?.target_type ?? 'local'}
              onChange={(e) =>
                setConfig({
                  ...config,
                  offsite_backup: { ...(config.offsite_backup as any), target_type: e.target.value },
                })
              }
              className="w-full rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200"
            >
              <option value="local">Local / Mounted Directory</option>
              <option value="webdav">WebDAV (HTTP PUT)</option>
              <option value="s3_http">S3 / HTTP PUT URL</option>
            </select>
          </div>
          <div className="md:col-span-2">
            <label className="block font-semibold text-slate-400 mb-1">Destination Path or URL</label>
            <input
              type="text"
              placeholder="/backups/conduit or https://dav.example.com/conduit"
              value={config.offsite_backup?.destination ?? ''}
              onChange={(e) =>
                setConfig({
                  ...config,
                  offsite_backup: { ...(config.offsite_backup as any), destination: e.target.value },
                })
              }
              className="w-full rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200"
            />
          </div>
          <div>
            <label className="block font-semibold text-slate-400 mb-1">Encryption Passphrase</label>
            <input
              type="password"
              value={config.offsite_backup?.passphrase ?? ''}
              onChange={(e) =>
                setConfig({
                  ...config,
                  offsite_backup: { ...(config.offsite_backup as any), passphrase: e.target.value },
                })
              }
              className="w-full rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200"
            />
          </div>
          <div>
            <label className="block font-semibold text-slate-400 mb-1">Interval (hours)</label>
            <input
              type="number"
              min={1}
              value={config.offsite_backup?.interval_hours ?? 24}
              onChange={(e) =>
                setConfig({
                  ...config,
                  offsite_backup: { ...(config.offsite_backup as any), interval_hours: Number(e.target.value) || 24 },
                })
              }
              className="w-full rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200"
            />
          </div>
          <div>
            <label className="block font-semibold text-slate-400 mb-1">Retain Count (local)</label>
            <input
              type="number"
              min={1}
              value={config.offsite_backup?.retain_count ?? 7}
              onChange={(e) =>
                setConfig({
                  ...config,
                  offsite_backup: { ...(config.offsite_backup as any), retain_count: Number(e.target.value) || 7 },
                })
              }
              className="w-full rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200"
            />
          </div>
        </div>

        <div className="flex justify-end">
          <button
            type="button"
            disabled={offsiteBackupRunning}
            onClick={async () => {
              setOffsiteBackupRunning(true);
              try {
                const res = await runOffsiteBackupNow();
                notify(`Off-site backup saved to ${res.location} (${res.bytes} bytes)`);
              } catch (err: any) {
                notify(`Off-site backup failed: ${err.message}`);
              } finally {
                setOffsiteBackupRunning(false);
              }
            }}
            className="rounded-xl bg-brand-600 hover:bg-brand-500 px-4 py-2 text-xs font-semibold text-white disabled:opacity-50"
          >
            {offsiteBackupRunning ? 'Running Backup...' : 'Run Off-Site Backup Now'}
          </button>
        </div>
      </div>
      </div>
    </>
  );
}
