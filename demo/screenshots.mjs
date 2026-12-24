#!/usr/bin/env node
// Takes the README screenshots from a running demo (demo/run.sh) with headless Chrome.
// No npm packages: it speaks the Chrome DevTools Protocol over Node's built-in WebSocket.
//
//   node demo/screenshots.mjs                    all shots into docs/screenshots/
//   node demo/screenshots.mjs dashboard stats    only these
//   PORT=5000 CHROME=/path/to/chrome node demo/screenshots.mjs
//
// Chrome is told that "conduit.lan" means 127.0.0.1, so pages that show Conduit's own address
// (like the setup guide's webhook list) show a normal network name instead of a loopback one.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync, existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const out = join(here, '..', 'docs', 'screenshots');
const base = `http://conduit.lan:${process.env.PORT || 4343}`;
const chrome = process.env.CHROME || [
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser',
].find(existsSync);
const W = 1600, H = 1000, PORT = 9339;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Helpers available to each shot's page script.
const helpers = `
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const byText = (sel, text) => [...document.querySelectorAll(sel)].find((e) => e.innerText.trim().startsWith(text))
    || [...document.querySelectorAll(sel)].find((e) => e.innerText.trim().replace(/^\\d+\\s*/, '').startsWith(text));
  const clickText = async (text, sel = 'button') => { const e = byText(sel, text); if (!e) throw new Error('no ' + sel + ' "' + text + '"'); e.click(); await sleep(900); };
  const openRow = async (titlePrefix, rowText) => {
    const b = [...document.querySelectorAll('button')].filter((x) => (x.title || '').startsWith(titlePrefix));
    const hit = b.find((x) => { let n = x; for (let i = 0; i < 8 && n; i++, n = n.parentElement) if (n.innerText && n.innerText.includes(rowText) && n.innerText.length < 900) return true; return false; });
    if (!hit) throw new Error('no row ' + rowText); hit.click(); await sleep(1800);
  };
`;

const shots = [
  { name: 'dashboard', path: '/dashboard', run: `await clickText('24h');`, wait: 2500 },
  { name: 'dashboard-media-apps', path: '/dashboard', run: `await clickText('Media Apps'); byText('button','Overview').scrollIntoView({block:'start'}); window.scrollBy(0,-90);`, wait: 2500 },
  { name: 'dashboard-swarm', path: '/dashboard', run: `await clickText('Swarm & Health'); byText('button','Overview').scrollIntoView({block:'start'}); window.scrollBy(0,-90);`, wait: 3000 },
  { name: 'fetchers', path: '/fetchers' },
  { name: 'torrent-details', path: '/fetchers', run: `await openRow('Inspect Torrent', 'Wrath of Kennel');` },
  { name: 'pipeline', path: '/pipeline' },
  { name: 'media-timeline', path: '/pipeline', run: `await openRow('View Media Details', 'Silence of the Labs'); await clickText('Lifecycle & Timeline');` },
  { name: 'release-search', path: '/pipeline', run: `await openRow('View Media Details', 'Barkfast Club'); await clickText('Interactive Release Search');`, wait: 2500 },
  { name: 'title-page', path: '/title?tmdb=927900', wait: 2500 },
  { name: 'add-title', path: '/dashboard', run: `window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', metaKey: true, bubbles: true })); await sleep(800);
    const i = document.querySelector('input[placeholder^="Search fetchers"]'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, 'wrath of kennel');
    i.dispatchEvent(new Event('input', { bubbles: true })); await sleep(2000);
    [...document.querySelectorAll('[role=option]')].find((e) => e.innerText.includes('Add New')).click();`, wait: 2000 },
  { name: 'stats', path: '/stats', run: `await clickText('7d');`, wait: 3000 },
  { name: 'archive', path: '/archive' },
  { name: 'system-log', path: '/logs' },
  { name: 'settings-zones', path: '/settings', run: `await clickText('Zones');` },
  { name: 'setup-connect', path: '/setup', run: `await clickText('Connect apps');` },
];

class Cdp {
  constructor(ws) { this.ws = ws; this.id = 0; this.pending = new Map(); this.waiters = [];
    ws.addEventListener('message', (ev) => { const m = JSON.parse(ev.data);
      if (m.id && this.pending.has(m.id)) { const { ok, fail } = this.pending.get(m.id); this.pending.delete(m.id); m.error ? fail(new Error(m.error.message)) : ok(m.result); }
      else if (m.method) this.waiters = this.waiters.filter((w) => !(w.method === m.method && (w.ok(m.params), true))); }); }
  send(method, params = {}) { const id = ++this.id; this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((ok, fail) => this.pending.set(id, { ok, fail })); }
  once(method, ms = 15000) { return Promise.race([new Promise((ok) => this.waiters.push({ method, ok })), sleep(ms)]); }
  async eval(expression) { const r = await this.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text); return r.result.value; }
  async go(url) { const loaded = this.once('Page.loadEventFired'); await this.send('Page.navigate', { url }); await loaded; }
}

async function main() {
  if (!chrome) throw new Error('Chrome not found; set CHROME=/path/to/chrome');
  const want = process.argv.slice(2);
  const profile = join(here, '.run', 'chrome-profile');
  rmSync(profile, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  const proc = spawn(chrome, ['--headless=new', `--remote-debugging-port=${PORT}`, `--user-data-dir=${profile}`,
    '--hide-scrollbars', '--host-resolver-rules=MAP conduit.lan 127.0.0.1', '--no-first-run', '--no-default-browser-check', '--disable-extensions', `--window-size=${W},${H}`, 'about:blank'],
    { stdio: 'ignore' });
  try {
    let tab;
    for (let i = 0; i < 50 && !tab; i++) {
      await sleep(200);
      tab = await fetch(`http://127.0.0.1:${PORT}/json/new?about:blank`, { method: 'PUT' }).then((r) => r.json()).catch(() => null);
    }
    if (!tab) throw new Error('Chrome did not start');
    const ws = new WebSocket(tab.webSocketDebuggerUrl);
    await new Promise((ok, fail) => { ws.onopen = ok; ws.onerror = fail; });
    const cdp = new Cdp(ws);
    await cdp.send('Page.enable');
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false });
    await cdp.go(base + '/');
    await cdp.eval(`(async () => {
      const r = await fetch('/api/auth/login', { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username: 'demo', password: 'conduit-demo-password' }) }).then((r) => r.json());
      if (!r.token) throw new Error('demo login failed'); })()`);
    for (const s of shots) {
      if (want.length && !want.includes(s.name)) continue;
      await cdp.go(base + s.path);
      await sleep(3500);
      if (s.run) await cdp.eval(`(async () => { ${helpers} ${s.run} })()`);
      await sleep(s.wait || 1500);
      const { data } = await cdp.send('Page.captureScreenshot', { format: 'png' });
      writeFileSync(join(out, `${s.name}.png`), Buffer.from(data, 'base64'));
      console.log(`docs/screenshots/${s.name}.png`);
    }
    ws.close();
  } finally {
    proc.kill();
    await sleep(500);
    rmSync(profile, { recursive: true, force: true });
  }
}

main().catch((e) => { console.error(e.message); process.exit(1); });
