// web/src/pages/SetupWizard.tsx
import React, { useState } from 'react';
import { KeyRound, User, ArrowRight, ShieldCheck } from 'lucide-react';
import { completeSetup } from '../services/api';
import { UserRecord } from '../types';

interface SetupWizardProps {
  onComplete: (user: UserRecord) => void;
}

export const SetupWizard: React.FC<SetupWizardProps> = ({ onComplete }) => {
  const [username, setUsername] = useState('admin');
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');

  const handleFinish = async () => {
    if (password !== confirmPassword) {
      setError('Passwords do not match');
      return;
    }
    if (password.length < 12) {
      setError('Password must be at least 12 characters');
      return;
    }

    setLoading(true);
    setError('');

    try {
      const payload: any = {
        admin_username: username,
        admin_password: password,
      };


      const res = await completeSetup(payload);
      onComplete(res.user);
    } catch (err: any) {
      setError(err.message || 'Setup failed');
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="flex min-h-screen items-center justify-center bg-slate-950 p-6">
      <div className="w-full max-w-xl rounded-3xl border border-slate-800 bg-slate-900/90 p-8 shadow-2xl backdrop-blur-xl">
        {/* Header */}
        <div className="text-center mb-8">
          <div className="inline-flex h-16 w-16 items-center justify-center rounded-2xl bg-brand-500/10 border border-brand-500/30 text-3xl mb-3">
            🐕
          </div>
          <h1 className="text-2xl font-bold text-slate-100">Welcome to Conduit</h1>
          <p className="text-sm text-slate-400 mt-1">
            Create the admin account first. A short guide then helps you add your daemons, Arr apps, media routing, Plex, notifications and webhooks.
          </p>
        </div>

        {error && (
          <div className="mb-6 rounded-xl bg-rose-500/10 border border-rose-500/20 p-4 text-sm text-rose-400">
            {error}
          </div>
        )}

        {/* Step 1: Admin Account */}
        {(
          <div className="space-y-4">
            <h2 className="text-base font-semibold text-slate-200 flex items-center space-x-2">
              <ShieldCheck className="h-5 w-5 text-brand-400" />
              <span>Create Administrator Account</span>
            </h2>

            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1.5">
                Username
              </label>
              <div className="relative">
                <User className="absolute left-3 top-2.5 h-4 w-4 text-slate-400" />
                <input
                  type="text"
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                  className="w-full rounded-xl border border-slate-700 bg-slate-800 py-2 pl-9 pr-4 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                />
              </div>
            </div>

            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1.5">
                Password
              </label>
              <div className="relative">
                <KeyRound className="absolute left-3 top-2.5 h-4 w-4 text-slate-400" />
                <input
                  type="password"
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  placeholder="At least 12 characters"
                  className="w-full rounded-xl border border-slate-700 bg-slate-800 py-2 pl-9 pr-4 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                />
              </div>
            </div>

            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1.5">
                Confirm Password
              </label>
              <div className="relative">
                <KeyRound className="absolute left-3 top-2.5 h-4 w-4 text-slate-400" />
                <input
                  type="password"
                  value={confirmPassword}
                  onChange={(e) => setConfirmPassword(e.target.value)}
                  className="w-full rounded-xl border border-slate-700 bg-slate-800 py-2 pl-9 pr-4 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                />
              </div>
            </div>

            <button
              type="button"
              onClick={() => {
                if (!password || password !== confirmPassword) {
                  setError('Passwords must match and be non-empty');
                  return;
                }
                setError('');
                handleFinish();
              }}
              disabled={loading}
              className="w-full flex items-center justify-center space-x-2 rounded-xl bg-brand-600 py-2.5 text-sm font-semibold text-white hover:bg-brand-500 transition-colors shadow-lg shadow-brand-500/20 mt-6"
            >
              <span>{loading ? 'Creating account...' : 'Create account & continue'}</span>
              <ArrowRight className="h-4 w-4" />
            </button>
          </div>
        )}

      </div>
    </div>
  );
};
