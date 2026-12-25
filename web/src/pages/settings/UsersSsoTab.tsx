import { Smartphone, Trash2, Users } from 'lucide-react';
import { PairedDevices } from '../../components/PairedDevices';
import { listUsers, createUserAccount, updateUserRole, deleteUserAccount } from '../../services/api';
import { notify } from '../../context/ToastContext';
import type { AppConfig } from '../../types';
import type { SettingsState } from './state';

/** Settings → the "users_sso" tab. */
export default function UsersSsoTab({ s, config }: { s: SettingsState; config: AppConfig }) {
  const {
    setConfig,
    usersList,
    setUsersList,
    newUserUsername,
    setNewUserUsername,
    newUserPassword,
    setNewUserPassword,
    newUserRole,
    setNewUserRole,
  } = s;
  return (
    <>
      <div className="space-y-6 max-w-4xl">
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
          <h2 className="text-base font-bold text-slate-200 flex items-center space-x-2">
            <Users className="h-5 w-5 text-brand-400" />
            <span>Multi-User RBAC</span>
          </h2>
          <p className="text-xs text-slate-400">
            Roles: <strong className="text-slate-200">admin</strong> (full access),{' '}
            <strong className="text-slate-200">operator</strong> (torrents, sync, arr),{' '}
            <strong className="text-slate-200">requester</strong> (read + arr search/grab),{' '}
            <strong className="text-slate-200">viewer</strong> (read-only).
          </p>

          <div className="grid grid-cols-1 sm:grid-cols-4 gap-3">
            <input
              type="text"
              placeholder="Username"
              value={newUserUsername}
              onChange={(e) => setNewUserUsername(e.target.value)}
              className="rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            />
            <input
              type="password"
              placeholder="Password (8+ chars)"
              value={newUserPassword}
              onChange={(e) => setNewUserPassword(e.target.value)}
              className="rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            />
            <select
              value={newUserRole}
              onChange={(e) => setNewUserRole(e.target.value as any)}
              className="rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            >
              <option value="viewer">Viewer</option>
              <option value="requester">Requester</option>
              <option value="operator">Operator</option>
              <option value="admin">Admin</option>
            </select>
            <button
              type="button"
              onClick={async () => {
                try {
                  await createUserAccount({
                    username: newUserUsername.trim(),
                    password: newUserPassword,
                    role: newUserRole,
                  });
                  setNewUserUsername('');
                  setNewUserPassword('');
                  const updated = await listUsers();
                  setUsersList(updated);
                } catch (err: any) {
                  notify(err.message);
                }
              }}
              className="rounded-xl bg-brand-600 hover:bg-brand-500 px-4 py-2 text-sm font-semibold text-white"
            >
              Add User
            </button>
          </div>

          <div className="divide-y divide-slate-800 rounded-xl border border-slate-800 bg-slate-950/50">
            {usersList.map((u) => (
              <div key={u.id} className="flex items-center justify-between px-4 py-3 text-sm">
                <div>
                  <span className="font-semibold text-slate-100">{u.username}</span>
                  {u.totp_enabled && (
                    <span className="ml-2 rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-300">
                      2FA
                    </span>
                  )}
                </div>
                <div className="flex items-center space-x-2">
                  <select
                    value={u.role || (u.is_admin ? 'admin' : 'viewer')}
                    onChange={async (e) => {
                      try {
                        await updateUserRole(u.id, e.target.value);
                        const updated = await listUsers();
                        setUsersList(updated);
                      } catch (err: any) {
                        notify(err.message);
                      }
                    }}
                    className="rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1 text-xs text-slate-200"
                  >
                    <option value="viewer">viewer</option>
                    <option value="requester">requester</option>
                    <option value="operator">operator</option>
                    <option value="admin">admin</option>
                  </select>
                  <button
                    type="button"
                    onClick={async () => {
                      if (!window.confirm(`Delete user '${u.username}'?`)) return;
                      try {
                        await deleteUserAccount(u.id);
                        const updated = await listUsers();
                        setUsersList(updated);
                      } catch (err: any) {
                        notify(err.message);
                      }
                    }}
                    className="rounded-lg p-1.5 text-slate-400 hover:bg-rose-500/15 hover:text-rose-400"
                    title="Delete user"
                  >
                    <Trash2 className="h-4 w-4" />
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>

        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
          <h2 className="text-base font-bold text-slate-200 flex items-center space-x-2">
            <Smartphone className="h-5 w-5 text-brand-400" />
            <span>Paired devices</span>
          </h2>
          <p className="text-xs text-slate-400">
            Every phone and tablet signed in with the mobile app, for all users. Revoke one that was lost. To pair your own, click your username at the top right, then <strong className="text-slate-200">Mobile App</strong>.
          </p>
          <PairedDevices all />
        </div>

        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
          <div className="flex items-center justify-between">
            <div>
              <h2 className="text-base font-bold text-slate-200">OIDC / SSO Login</h2>
              <p className="text-xs text-slate-400">
                Connect Authentik, Authelia, Keycloak, or any OpenID Connect provider (Authorization Code + PKCE).
              </p>
            </div>
            <label className="flex items-center space-x-2 text-xs font-semibold text-slate-300">
              <input
                type="checkbox"
                checked={!!config.oidc?.enabled}
                onChange={(e) =>
                  setConfig({
                    ...config,
                    oidc: {
                      enabled: e.target.checked,
                      provider_name: config.oidc?.provider_name ?? 'SSO',
                      issuer_url: config.oidc?.issuer_url ?? '',
                      client_id: config.oidc?.client_id ?? '',
                      client_secret: config.oidc?.client_secret ?? '',
                      redirect_url: config.oidc?.redirect_url ?? '',
                      scopes: config.oidc?.scopes ?? 'openid profile email',
                      auto_provision_users: config.oidc?.auto_provision_users ?? true,
                      default_role: config.oidc?.default_role ?? 'viewer',
                      admin_groups: config.oidc?.admin_groups ?? [],
                    },
                  })
                }
                className="rounded border-slate-700 bg-slate-800 text-brand-500"
              />
              <span>Enable OIDC</span>
            </label>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-4 text-xs">
            <div>
              <label className="block font-semibold text-slate-400 mb-1">Provider Label</label>
              <input
                type="text"
                value={config.oidc?.provider_name ?? 'SSO'}
                onChange={(e) =>
                  setConfig({ ...config, oidc: { ...(config.oidc as any), provider_name: e.target.value } })
                }
                className="w-full rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200"
              />
            </div>
            <div>
              <label className="block font-semibold text-slate-400 mb-1">Issuer URL</label>
              <input
                type="url"
                placeholder="https://auth.example.com/application/o/conduit/"
                value={config.oidc?.issuer_url ?? ''}
                onChange={(e) =>
                  setConfig({ ...config, oidc: { ...(config.oidc as any), issuer_url: e.target.value } })
                }
                className="w-full rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200"
              />
            </div>
            <div>
              <label className="block font-semibold text-slate-400 mb-1">Client ID</label>
              <input
                type="text"
                value={config.oidc?.client_id ?? ''}
                onChange={(e) =>
                  setConfig({ ...config, oidc: { ...(config.oidc as any), client_id: e.target.value } })
                }
                className="w-full rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200"
              />
            </div>
            <div>
              <label className="block font-semibold text-slate-400 mb-1">Client Secret</label>
              <input
                type="password"
                value={config.oidc?.client_secret ?? ''}
                onChange={(e) =>
                  setConfig({ ...config, oidc: { ...(config.oidc as any), client_secret: e.target.value } })
                }
                className="w-full rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200"
              />
            </div>
            <div>
              <label className="block font-semibold text-slate-400 mb-1">Default Role for New OIDC Users</label>
              <select
                value={config.oidc?.default_role ?? 'viewer'}
                onChange={(e) =>
                  setConfig({ ...config, oidc: { ...(config.oidc as any), default_role: e.target.value } })
                }
                className="w-full rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200"
              >
                <option value="viewer">viewer</option>
                <option value="requester">requester</option>
                <option value="operator">operator</option>
                <option value="admin">admin</option>
              </select>
            </div>
            <div>
              <label className="block font-semibold text-slate-400 mb-1">Redirect URI (optional override)</label>
              <input
                type="url"
                placeholder={`${window.location.origin}/api/auth/oidc/callback`}
                value={config.oidc?.redirect_url ?? ''}
                onChange={(e) =>
                  setConfig({ ...config, oidc: { ...(config.oidc as any), redirect_url: e.target.value } })
                }
                className="w-full rounded-xl border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200"
              />
            </div>
          </div>
        </div>
      </div>
    </>
  );
}
