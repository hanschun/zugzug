// The live room test: the relay, a built page, a desktop and a phone client in one room.
// Build the page first, then: PLAYWRIGHT=<path to playwright-core's index.mjs> bun relay/room.mjs [dist]
// It prints a report, writes screenshots to target/room/, and exits 1 on a desync or a mismatch.
import { mkdirSync } from 'node:fs';
const { chromium } = await import(process.env.PLAYWRIGHT ?? 'playwright-core');
const repo = new URL('..', import.meta.url).pathname;
const dist = process.argv[2] ?? repo + 'web/dist';
const out = process.env.ROOM_OUT ?? repo + 'target/room';
mkdirSync(out, { recursive: true });
const relay = Bun.spawn(['bun', repo + 'relay/server.mjs'], { env: { ...process.env, PORT: '8790' }, stdout: 'inherit', stderr: 'inherit' });
const server = Bun.serve({ port: 8791, async fetch(req) {
  let path = new URL(req.url).pathname; if (path === '/') path = '/index.html';
  const f = Bun.file(dist + path); return (await f.exists()) ? new Response(f) : new Response('no', { status: 404 });
} });
const sleep = ms => new Promise(r => setTimeout(r, ms));
await sleep(500);
const software = process.env.SOFT !== '0';
// Each client gets its own browser, so the two never share one software GPU.
const launch = () => chromium.launch({ headless: true, channel: 'chromium', args: ['--enable-unsafe-webgpu', '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows', ...(software ? ['--use-angle=swiftshader', '--use-webgpu-adapter=swiftshader'] : [])] });
const browser = await launch(), browser2 = await launch();
// Every page records what its WebSocket hears and sends.
const tap = () => {
  window.zz = { heard: [], sent: [] };
  const Real = window.WebSocket;
  window.WebSocket = class extends Real {
    constructor(...a) { super(...a); this.addEventListener('message', e => { try { const m = JSON.parse(e.data); window.zz.heard.push(m.t === 'welcome' ? { ...m, turns: m.turns.length, snapshot: m.snapshot && { turn: m.snapshot.turn, bytes: m.snapshot.data.length } } : m); } catch {} }); }
    send(d) { try { const m = JSON.parse(d); window.zz.sent.push(m.t === 'snapshot' ? { t: 'snapshot', turn: m.turn, bytes: m.data.length } : m); } catch {} return super.send(d); }
  };
};
const desktop = await browser.newContext({ viewport: { width: 1280, height: 800 } });
const phone = await browser2.newContext({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, deviceScaleFactor: 3 });
const report = { errors: [] };
const watch = (p, name) => { p.on('pageerror', e => report.errors.push(name + ': ' + e.message)); p.on('console', m => { if (m.type() === 'error') report.errors.push(name + ' console: ' + m.text()); }); };
const base = 'http://localhost:8791/?allow-fallback&relay=ws://localhost:8790';
const a = await desktop.newPage(); watch(a, 'desktop'); await a.addInitScript(tap);
await a.goto(base); await sleep(3000);
await a.click('#host');
await a.waitForFunction(() => window.zz.heard.some(m => m.t === 'welcome'), null, { timeout: 15000 });
const code = await a.evaluate(() => window.zz.heard.find(m => m.t === 'welcome').room);
const b = await phone.newPage(); watch(b, 'phone'); await b.addInitScript(tap);
await b.goto(base + '&room=' + code);
await b.waitForFunction(() => window.zz.heard.some(m => m.t === 'welcome'), null, { timeout: 15000 });
await sleep(2500);
const status = async p => p.evaluate(() => [document.querySelector('#mode').textContent, document.querySelector('#status').textContent]);
report.room = code;
report.seats = { desktop: await a.evaluate(() => window.zz.heard.find(m => m.t === 'welcome').seat), phone: await b.evaluate(() => window.zz.heard.find(m => m.t === 'welcome').seat) };
// Desktop: click its digger at (7, 17), right-click the ground to the north-east.
await a.mouse.click(752, 344); await sleep(400);
await a.mouse.click(864, 176, { button: 'right' }); await sleep(400);
// Phone: tap its porter at (28, 4), then tap the ground to the south-west.
await b.touchscreen.tap(265, 387); await sleep(400);
await b.touchscreen.tap(160, 520); await sleep(400);
await sleep(12000);
const orders = p => p.evaluate(() => window.zz.heard.filter(m => m.t === 'turn').flatMap(t => t.orders.map(o => ({ n: t.n, seat: o.seat, units: o.units.length, command: o.command.name }))));
report.ordersSeenByDesktop = await orders(a); report.ordersSeenByPhone = await orders(b);
const hashes = p => p.evaluate(() => Object.fromEntries(window.zz.sent.filter(m => m.t === 'hash_check').map(m => [m.tick, m.hash])));
const compare = (x, y) => { const ticks = Object.keys(x).filter(t => t in y); return { ticks: ticks.length, last: Math.max(0, ...ticks.map(Number)), mismatched: ticks.filter(t => x[t] !== y[t]) }; };
report.hashes = compare(await hashes(a), await hashes(b));
report.desyncs = (await a.evaluate(() => window.zz.heard.filter(m => m.t === 'desync').length)) + (await b.evaluate(() => window.zz.heard.filter(m => m.t === 'desync').length));
report.snapshotsSent = { desktop: await a.evaluate(() => window.zz.sent.filter(m => m.t === 'snapshot').map(m => [m.turn, m.bytes])), phone: await b.evaluate(() => window.zz.sent.filter(m => m.t === 'snapshot').map(m => [m.turn, m.bytes])) };
report.status = { desktop: await status(a), phone: await status(b) };
await a.screenshot({ path: out + '/desktop.png' }); await b.screenshot({ path: out + '/phone.png' });
// The phone reloads: it reconnects with its token, loads the snapshot, and stays in step.
const before = await hashes(a);
await b.reload(); await b.waitForFunction(() => window.zz.heard.some(m => m.t === 'welcome'), null, { timeout: 15000 });
report.rejoin = await b.evaluate(() => { const w = window.zz.heard.find(m => m.t === 'welcome'); return { seat: w.seat, snapshot: w.snapshot, turnsReplayed: w.turns }; });
await sleep(10000);
report.rejoinHashes = compare(await hashes(a), await hashes(b));
report.rejoinDesyncs = (await a.evaluate(() => window.zz.heard.filter(m => m.t === 'desync').length)) + (await b.evaluate(() => window.zz.heard.filter(m => m.t === 'desync').length));
report.rejoinStatus = await status(b);
await b.screenshot({ path: out + '/phone-rejoined.png' });
console.log(JSON.stringify(report, null, 1));
await browser.close(); await browser2.close(); server.stop(true); relay.kill();
const errors = report.errors.filter(e => !e.includes('404'));
const ok = report.hashes.ticks > 0 && report.hashes.mismatched.length === 0 && report.rejoinHashes.ticks > 0 && report.rejoinHashes.last > report.hashes.last && report.rejoinHashes.mismatched.length === 0 && report.desyncs + report.rejoinDesyncs === 0 && errors.length === 0;
console.log(ok ? 'room: pass' : 'room: FAIL');
process.exit(ok ? 0 : 1);
