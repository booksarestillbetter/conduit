// web/src/components/BandwidthInput.tsx
import React, { useEffect, useState } from 'react';

/**
 * Parses human-friendly bandwidth strings into KiB/s (the integer unit expected by
 * Transmission / Synapse session APIs).
 *
 * Examples:
 * - "200k", "200 kb", "200 KB/s" -> 200
 * - "20mb", "20m", "20 MiB/s"    -> 20480
 * - "200mbit", "200 mbps"        -> 24414 (200 * 10^6 / 8 / 1024)
 * - "1gbit", "1 gbps"            -> 122070
 * - "5000"                       -> 5000 (bare numbers default to KB/s)
 */
export function parseBandwidthToKiB(input: string | number): number | null {
  if (typeof input === 'number') {
    return Number.isFinite(input) && input >= 0 ? Math.round(input) : null;
  }
  const trimmed = input.trim().toLowerCase();
  if (!trimmed) return null;

  const match = trimmed.match(/^(\d+(?:\.\d+)?)\s*([a-z/]*)$/);
  if (!match) return null;

  const num = parseFloat(match[1]);
  if (!Number.isFinite(num) || num < 0) return null;

  const unit = match[2].replace(/\/s(ec)?$/, '').replace(/\s+/g, '');

  // Bits per second (decimal SI: 1 Mbit = 1,000,000 bits/s -> / 8 / 1024 KiB/s)
  if (unit === 'b' || unit === 'bytes') {
    return Math.round(num / 1024);
  }
  if (unit === 'bit' || unit === 'bits' || unit === 'bps') {
    return Math.round(num / 8 / 1024);
  }
  if (unit === 'kbit' || unit === 'kbps' || unit === 'kbp') {
    return Math.round((num * 1000) / 8 / 1024);
  }
  if (unit === 'mbit' || unit === 'mbps' || unit === 'mbp') {
    return Math.round((num * 1_000_000) / 8 / 1024);
  }
  if (unit === 'gbit' || unit === 'gbps' || unit === 'gbp') {
    return Math.round((num * 1_000_000_000) / 8 / 1024);
  }

  // Bytes per second (binary KiB/s base)
  if (unit === '' || unit === 'k' || unit === 'kb' || unit === 'kib') {
    return Math.round(num);
  }
  if (unit === 'm' || unit === 'mb' || unit === 'mib') {
    return Math.round(num * 1024);
  }
  if (unit === 'g' || unit === 'gb' || unit === 'gib') {
    return Math.round(num * 1024 * 1024);
  }

  return null;
}

export function formatBandwidthDisplay(kib: number): string {
  const n = Number(kib);
  if (!Number.isFinite(n) || n <= 0) return '0 KB/s';
  if (n >= 1024 * 1024 && n % (1024 * 1024) === 0) {
    return `${n / (1024 * 1024)} GB/s`;
  }
  if (n >= 1024) {
    const mb = n / 1024;
    const formatted = Number.isInteger(mb) ? `${mb}` : mb.toFixed(2).replace(/\.?0+$/, '');
    return `${formatted} MB/s`;
  }
  return `${Math.round(n)} KB/s`;
}

function formatMbpsHint(kib: number): string {
  if (!Number.isFinite(kib) || kib <= 0) return '0 Mbps';
  const mbps = (kib * 1024 * 8) / 1_000_000;
  return `${mbps >= 10 ? mbps.toFixed(1) : mbps.toFixed(2).replace(/\.?0+$/, '')} Mbps`;
}

interface BandwidthInputProps {
  value: number | string;
  onChange: (kib: number) => void;
  placeholder?: string;
  className?: string;
}

export const BandwidthInput: React.FC<BandwidthInputProps> = ({
  value,
  onChange,
  placeholder = 'e.g. 20mb, 200mbit, 500k',
  className = '',
}) => {
  const numericVal = Math.max(0, Math.round(Number(value) || 0));
  const [text, setText] = useState(() => formatBandwidthDisplay(numericVal));
  const [focused, setFocused] = useState(false);

  useEffect(() => {
    if (!focused) {
      setText(formatBandwidthDisplay(numericVal));
    }
  }, [numericVal, focused]);

  const parsedPreview = parseBandwidthToKiB(text);

  const commit = () => {
    setFocused(false);
    const parsed = parseBandwidthToKiB(text);
    if (parsed !== null) {
      onChange(parsed);
      setText(formatBandwidthDisplay(parsed));
    } else {
      setText(formatBandwidthDisplay(numericVal));
    }
  };

  return (
    <div className={className}>
      <input
        type="text"
        value={text}
        placeholder={placeholder}
        onFocus={(e) => {
          setFocused(true);
          e.currentTarget.select();
        }}
        onChange={(e) => {
          const next = e.target.value;
          setText(next);
          const parsed = parseBandwidthToKiB(next);
          if (parsed !== null) {
            onChange(parsed);
          }
        }}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            commit();
            e.currentTarget.blur();
          }
        }}
        className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm font-mono text-slate-200 placeholder-slate-500 focus:border-brand-500 focus:outline-none"
      />
      <div className="mt-1 flex items-center justify-between text-[11px] font-mono">
        {parsedPreview !== null ? (
          <span className="text-slate-500">
            = {parsedPreview.toLocaleString()} KB/s ({formatMbpsHint(parsedPreview)})
          </span>
        ) : (
          <span className="text-rose-400">
            Use units like 200k, 20mb, 200mbit, 1gbit
          </span>
        )}
      </div>
    </div>
  );
};
