// Phone check (D-101): taps through the web app and checks after every tap that the phone keyboard is down, except
// while the phone keyboard was asked for. No npm packages: Node 22+ (built-in fetch and WebSocket).
//
//   cd crates/nablab && trunk build --release && cd ../..
//   node tools/phone-check.mjs             # an Android phone over USB (USB debugging on, Chrome open)
//   node tools/phone-check.mjs --chromium  # headless Chromium as a phone-sized touch screen (no real keyboard)
//   node tools/phone-check.mjs --firefox   # Firefox on the phone (needs geckodriver here, and Firefox's
//                                          # Settings → Remote debugging via USB on; geckodriver restarts Firefox)
//
// On the phone, every tap is a real one (`adb shell input tap`), and Android itself says whether its keyboard is
// showing (`dumpsys input_method`). Both targets also log every focus change in the page: the browser lets the phone
// keyboard up when its hidden text field gets the focus without `inputmode="none"`.
//
// The app publishes where its controls are in `window.nablabTest` when the address has `?test` (mobile.rs).

import { execFileSync, spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { readFileSync, existsSync } from 'node:fs';
import { join, extname, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const CHROMIUM = process.argv.includes('--chromium');
const FIREFOX = process.argv.includes('--firefox');
const DIST = join(dirname(fileURLToPath(import.meta.url)), '..', 'crates', 'nablab', 'dist');
const PORT = 8765, DEVTOOLS = 9333, GECKODRIVER = 4444, PAUSE = 1200; // pauses over 1 s: the old touch guess failed after them
const sleep = ms => new Promise(r => setTimeout(r, ms));
const adb = (...args) => execFileSync('adb', args, { encoding: 'utf8' });

if (!existsSync(join(DIST, 'index.html'))) {
  console.error(`No web build in ${DIST}: run \`trunk build --release\` in crates/nablab first.`);
  process.exit(2);
}

// --- Serve the build --------------------------------------------------------------------------------------------
const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.css': 'text/css' };
const server = createServer((req, res) => {
  const path = join(DIST, decodeURIComponent(new URL(req.url, 'http://x').pathname).replace(/^\/$/, '/index.html'));
  if (!path.startsWith(DIST) || !existsSync(path)) { res.writeHead(404); res.end(); return; }
  res.writeHead(200, { 'content-type': types[extname(path)] ?? 'application/octet-stream', 'cache-control': 'no-store' });
  res.end(readFileSync(path));
}).listen(PORT);

// --- Connect to a browser tab -----------------------------------------------------------------------------------
// The focus log. Listeners on the window in the bubble phase run after the page's own (index.html marks the field).
const FOCUS_LOG = `
  window.__focus = []; window.__open = [];
  const field = e => e && e.tagName === 'INPUT' && e.type === 'text';
  const opens = e => field(e) && e.getAttribute('inputmode') !== 'none';
  window.addEventListener('focusin', e => { if (opens(e.target)) __open.push('focus with inputmode=' + e.target.getAttribute('inputmode')); });
  new MutationObserver(ms => ms.forEach(m => { if (document.activeElement === m.target && opens(m.target)) __open.push('inputmode=' + m.target.getAttribute('inputmode') + ' while focused'); }))
    .observe(document, { subtree: true, attributes: true, attributeFilter: ['inputmode'] });
  window.addEventListener('pointerdown', e => { window.__lastDown = [e.clientX, e.clientY]; }, true);
  // The phone keyboard resizes the page as it comes up and goes down: a quick down-and-up is a flash.
  window.__heights = [];
  window.addEventListener('resize', () => __heights.push([Math.round(performance.now()), innerHeight]));
`;
let chrome, wsUrl, closeTab, send, evaluate;
const url = `http://localhost:${PORT}/?test`;
if (!CHROMIUM) {
  const devices = adb('devices').split('\n').slice(1).filter(l => l.trim().endsWith('device'));
  if (devices.length !== 1) {
    console.error('Connect one Android phone with USB debugging on (`adb devices` should list it as "device").');
    process.exit(2);
  }
  adb('reverse', `tcp:${PORT}`, `tcp:${PORT}`); // the phone's localhost:8765 is this computer's
}
if (FIREFOX) {
  // WebDriver through geckodriver, which starts Firefox on the phone over adb. Script runs in the page through
  // `execute/sync`; the focus log goes in once the page has loaded (index.html covers the field's first focus).
  process.on('exit', () => chrome?.kill());
  chrome = spawn('geckodriver', ['--port', String(GECKODRIVER)], { stdio: 'ignore' });
  const wd = async (method, path, body) => {
    const r = await fetch(`http://127.0.0.1:${GECKODRIVER}${path}`, { method, headers: { 'content-type': 'application/json' }, body: body && JSON.stringify(body) });
    const j = await r.json();
    if (j.value?.error) throw new Error(`${j.value.error}: ${j.value.message}`);
    return j.value;
  };
  for (let i = 0; i < 40; i++) { try { await fetch(`http://127.0.0.1:${GECKODRIVER}/status`); break; } catch { await sleep(250); } }
  const serial = adb('get-serialno').trim();
  const session = await wd('POST', '/session', { capabilities: { alwaysMatch: { 'moz:firefoxOptions': { androidPackage: 'org.mozilla.firefox', androidDeviceSerial: serial } } } });
  const sid = session.sessionId;
  closeTab = () => wd('DELETE', `/session/${sid}`);
  evaluate = async expr => wd('POST', `/session/${sid}/execute/sync`, { script: `return (${expr});`, args: [] });
  await wd('POST', `/session/${sid}/url`, { url });
  await wd('POST', `/session/${sid}/execute/sync`, { script: FOCUS_LOG, args: [] });
} else {
  if (CHROMIUM) {
    process.on('exit', () => chrome?.kill()); // also when the script fails
    chrome = spawn('chromium', ['--headless=new', `--remote-debugging-port=${DEVTOOLS}`, '--user-data-dir=/tmp/nablab-phone-check',
      '--enable-unsafe-swiftshader', '--use-angle=swiftshader', '--no-first-run', 'about:blank'], { stdio: 'ignore' });
    for (let i = 0; i < 50 && !wsUrl; i++) {
      try { wsUrl = (await (await fetch(`http://127.0.0.1:${DEVTOOLS}/json`)).json()).find(t => t.type === 'page').webSocketDebuggerUrl; }
      catch { await sleep(200); }
    }
  } else {
    adb('forward', `tcp:${DEVTOOLS}`, 'localabstract:chrome_devtools_remote');
    // Open the app in Chrome, in front (tabs in the background don't run), with a mark to find its tab by; then
    // connect to that tab. (Chrome on Android doesn't take /json/new.)
    const mark = `run=${Date.now()}`;
    adb('shell', 'am', 'start', '-a', 'android.intent.action.VIEW', '-d', `'${url}&${mark}'`, 'com.android.chrome');
    for (let i = 0; i < 40 && !wsUrl; i++) {
      await sleep(250);
      const tab = (await (await fetch(`http://127.0.0.1:${DEVTOOLS}/json/list`)).json()).find(t => t.url.includes(mark));
      if (tab) {
        wsUrl = tab.webSocketDebuggerUrl;
        closeTab = () => fetch(`http://127.0.0.1:${DEVTOOLS}/json/close/${tab.id}`);
      }
    }
    if (!wsUrl) { console.error('Chrome on the phone did not open the page.'); process.exit(2); }
  }
  const ws = new WebSocket(wsUrl);
  await new Promise((ok, fail) => { ws.onopen = ok; ws.onerror = fail; });
  process.on('exit', () => ws.close());
  let nextId = 0;
  const waiting = new Map();
  ws.onmessage = m => { const d = JSON.parse(m.data); waiting.get(d.id)?.(d); waiting.delete(d.id); };
  send = (method, params = {}) => new Promise(ok => { const id = ++nextId; waiting.set(id, ok); ws.send(JSON.stringify({ id, method, params })); });
  evaluate = async expr => (await send('Runtime.evaluate', { expression: expr, returnByValue: true })).result?.result?.value;
  await send('Page.enable');
  await send('Runtime.enable');
  if (CHROMIUM) {
    await send('Emulation.setDeviceMetricsOverride', { width: 412, height: 915, deviceScaleFactor: 1, mobile: true });
    await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
    await send('Emulation.setFocusEmulationEnabled', { enabled: true });
  }
  await send('Page.addScriptToEvaluateOnNewDocument', { source: FOCUS_LOG });
  await send('Page.navigate', { url });
}
for (let i = 0; i < 60 && !(await evaluate('window.nablabTest')); i++) await sleep(250);
if (!(await evaluate('window.nablabTest'))) { console.error('The app did not start (no window.nablabTest).'); finish(2); }
await sleep(1000);

// --- Tapping ----------------------------------------------------------------------------------------------------
const state = async () => JSON.parse(await evaluate('window.nablabTest'));
let toScreen = null; // CSS px → the phone's screen pixels
if (!CHROMIUM) {
  // Calibrate with a tap on the graph (top of the page): where it landed in the page gives the browser's offset.
  const [w, h] = adb('shell', 'wm', 'size').match(/(\d+)x(\d+)/).slice(1).map(Number);
  const dpr = await evaluate('devicePixelRatio');
  const [px, py] = [Math.round(w / 2), Math.round(h * 0.25)];
  // The first tap after the page opens is sometimes lost (the browser is still settling): try a few times.
  let down = null;
  for (let i = 0; i < 5 && !down; i++) {
    adb('shell', 'input', 'tap', String(px), String(py));
    await sleep(500 + 500 * i);
    down = await evaluate('window.__lastDown');
  }
  if (!down) { console.error('Taps on the phone did not reach the page (is the screen on and unlocked?).'); finish(2); }
  const [cx, cy] = down;
  const [ox, oy] = [px - cx * dpr, py - cy * dpr];
  toScreen = (x, y) => [Math.round(ox + x * dpr), Math.round(oy + y * dpr)];
  if (process.env.DEBUG) console.log(`calibration: screen ${w}x${h}, dpr ${dpr}, tapped ${px},${py} → page ${cx},${cy}, offset ${ox},${oy}`);
}
async function touch(x, y, holdMs) {
  if (CHROMIUM) {
    await send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
    await sleep(holdMs ?? Number(process.env.TAP_MS ?? 0)); // a quick tap, like a finger's (TAP_MS to slow it)
    await send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  } else {
    const [sx, sy] = toScreen(x, y).map(String);
    if (process.env.DEBUG) console.log(`       tap css ${x.toFixed(0)},${y.toFixed(0)} → screen ${sx},${sy}${holdMs ? ` held ${holdMs} ms` : ''}`);
    if (holdMs) adb('shell', 'input', 'swipe', sx, sy, sx, sy, String(holdMs));
    else adb('shell', 'input', 'tap', sx, sy);
  }
}
async function control(label) {
  const s = await state();
  const c = s.controls[label];
  if (!c) throw new Error(`"${label}" isn't on screen (have: ${Object.keys(s.controls).join(', ')})`);
  return [c[0] * s.zoom, c[1] * s.zoom];
}
function keyboardShown() {
  if (CHROMIUM) return null;
  // The system's view (not the keyboard app's own `mIsInputViewShown`, which can stay true while it's hidden).
  // The full dump is over a megabyte: filter on the phone.
  const dump = adb('shell', "dumpsys input_method | grep -E 'mInputShown=|mImeWindowVis='");
  const vis = Number(dump.match(/mImeWindowVis=(\d+)/)?.[1] ?? 0);
  return /mInputShown=true/.test(dump) || (vis & 2) !== 0; // IME_VISIBLE
}

// --- The walk ---------------------------------------------------------------------------------------------------
const failures = [];
async function step(name, action, expect = {}) {
  try {
    await action();
  } catch (e) {
    console.log(`FAIL ${name}\n       ${e.message}`);
    failures.push(name);
    return;
  }
  await sleep(PAUSE);
  const s = await state();
  const opened = await evaluate('window.__open.splice(0)');
  // Keyboard flashes: the page got shorter (keyboard up) and taller again (down), or the other way, within the step.
  const heights = (await evaluate('window.__heights.splice(0)')).map(h => h[1]);
  let turns = 0;
  for (let i = 1; i < heights.length; i++) if (heights[i] !== heights[i - 1]) turns++;
  const shown = keyboardShown();
  const keyboard = expect.keyboard ?? false;
  const problems = [];
  if (!keyboard && opened.length) problems.push(`field focused so the keyboard may open: ${opened.join('; ')}`);
  if (shown !== null && shown !== keyboard) problems.push(`Android's keyboard is ${shown ? 'up' : 'down'}`);
  if (turns > 1) problems.push(`the keyboard flashed: page heights ${heights.join(' → ')}`);
  for (const k of ['editing', 'keypad']) if (k in expect && s[k] !== expect[k]) problems.push(`${k}=${s[k]}, expected ${expect[k]}`);
  if ('rows' in expect && JSON.stringify(s.rows) !== JSON.stringify(expect.rows)) problems.push(`rows ${JSON.stringify(s.rows)}, expected ${JSON.stringify(expect.rows)}`);
  const odd = expect.check?.(s.rows);
  if (odd) problems.push(`${odd}: rows ${JSON.stringify(s.rows)}`);
  const kb = shown === null ? '' : shown ? ' [keyboard up]' : ' [keyboard down]';
  console.log(`${problems.length ? 'FAIL' : 'ok  '} ${name}${kb}${problems.length ? '\n       ' + problems.join('\n       ') : ''}`);
  if (process.env.STOP_AFTER === name) { // debugging: a screenshot of where the walk got to, then stop
    if (!CHROMIUM) { adb('shell', 'screencap', '-p', '/sdcard/nablab-check.png'); adb('pull', '/sdcard/nablab-check.png', '/tmp/nablab-check.png'); }
    console.log(`Stopped after "${name}"; state: ${JSON.stringify({ ...s, controls: Object.keys(s.controls) })}`);
    await finish(problems.length ? 1 : 0);
  }
  if (problems.length) {
    failures.push(name);
    // What the app saw in its last frames: the pointer events, and whether a row was being edited.
    const trace = (await evaluate('window.nablabTrace') ?? []).map(f => JSON.parse(f)).filter(f => f.events.length).slice(-4);
    for (const f of trace) console.log(`         frame ${f.frame}: ${f.events.join(', ')} → editing ${f.editing}, keypad ${f.keypad}`);
  }
}
const tap = label => async () => touch(...await control(label));
const hold = (label, ms = 700) => async () => touch(...await control(label), ms);

await step('start', async () => {}, { rows: [''] });
await step('tap row 1', tap('row 1'), { editing: true, keypad: true });
let typed = '';
for (const k of ['7', 'x', '(', '1']) { typed += k; await step(`key ${k}`, tap(k), { keypad: true, rows: [typed] }); }
await step('hold < for ≤', hold('<'), { keypad: true, rows: ['7x(1<='] });
await step('abc page', tap('abc'), { keypad: true, rows: ['7x(1<='] });
await step('key q', tap('q'), { keypad: true, rows: ['7x(1<=q'] });
await step('123 page', tap('123'), { keypad: true });
await step('Backspace', tap('Backspace'), { keypad: true, rows: ['7x(1<='] });
await step('hold Backspace (repeats)', hold('Backspace', 900), { keypad: true, check: r => r[0].length >= '7x(1<'.length && 'held Backspace deleted only one' });
await step('f(x) page', tap('f(x)'), { keypad: true });
await step('key sin', tap('sin'), { keypad: true, check: r => !r[0].endsWith('sin()') && 'no sin()' });
await step('123 page', tap('123'), { keypad: true });
await step('Enter', tap('Enter'), { editing: true, keypad: true, check: r => r.length !== 2 && 'Enter did not add a row' });
await step('abc page', tap('abc'), { keypad: true });
await step('Phone keyboard key', tap('Phone keyboard'), { keyboard: true, editing: true, keypad: false });
await step('Math keypad button', tap('Math keypad'), { editing: true, keypad: true });
await step('Hide key', tap('Hide keypad'), { editing: false, keypad: false });
await step('tap row 1 again', tap('row 1'), { editing: true, keypad: true });
await step('key y', tap('y'), { keypad: true, check: r => !r[0].includes('y') && 'no y' });
await step('tap the graph', async () => touch(...await evaluate('[innerWidth / 2, innerHeight * 0.15]')), { editing: false });
await step('tap row 1, Phone keyboard', async () => {
  await touch(...await control('row 1'));
  await sleep(PAUSE);
  if ((await state()).controls.abc) { await touch(...await control('abc')); await sleep(400); } // the keypad keeps its page
  await touch(...await control('Phone keyboard'));
}, { keyboard: true, editing: true });
await step('hide from the bar', tap('Hide keyboard'), { editing: false, keypad: false });

console.log(failures.length ? `\n${failures.length} step(s) failed.` : '\nAll steps passed.');
finish(failures.length ? 1 : 0);

async function finish(code) {
  await closeTab?.().catch(() => {});
  server.close();
  chrome?.kill();
  if (!CHROMIUM) {
    try { adb('reverse', '--remove', `tcp:${PORT}`); } catch {}
    if (!FIREFOX) try { adb('forward', '--remove', `tcp:${DEVTOOLS}`); } catch {}
  }
  process.exit(code);
}
