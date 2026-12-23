// Otherworld: the page. It asks the hub what the agents are doing, hands that to the world you chose, and hangs the
// names, the call card, the bar and the panels around it. No framework and no requests to anywhere but the hub. (MIT License)
import { Stage, makeCanvas, clamp, rgba, sunAt, sunFrom } from './engine.js';
import { WORLDS, FIRST } from './worlds/index.js';
import { picture, news, forget, RANK } from './state.js';
import { Sound, chime } from './sound.js';

const $ = s => document.querySelector(s);
const url = new URLSearchParams(location.search);
const body = document.body, view = $('#view'), canvas = $('#stage'), tagBox = $('#tags'), signBox = $('#signs'), callBox = $('#call');
const listBox = $('#list'), bubble = $('#bubble'), sheet = $('#sheet'), note = $('#note'), toasts = $('#toasts');
const esc = s => String(s == null ? '' : s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const icon = id => `<svg aria-hidden="true"><use href="#i-${id}"/></svg>`;
const rgb = c => `rgb(${c[0]}, ${c[1]}, ${c[2]})`;

// ---------------------------------------------------------------- what this screen remembers
const store = {
  get(k, d) { try { const v = localStorage.getItem('otherworld.' + k); return v == null ? d : JSON.parse(v); } catch { return d; } },
  set(k, v) { try { localStorage.setItem('otherworld.' + k, JSON.stringify(v)); } catch { /* a private window forgets, that is fine */ } },
};
const h12 = new Intl.DateTimeFormat(undefined, { hour: 'numeric' }).resolvedOptions().hour12;
const prefs = { world: '', names: true, size: 1, clock: h12 ? 12 : 24, chime: null, sky: 'auto', calm: matchMedia('(prefers-reduced-motion: reduce)').matches,
  awake: true, rotate: 0, list: false, sound: false, input: '', ...store.get('prefs', {}) };
const save = () => store.set('prefs', prefs);
if (url.has('names')) prefs.names = url.get('names') !== '0';
if (url.has('size')) prefs.size = clamp(+url.get('size') || 1, 0.7, 2);
if (url.has('sky')) prefs.sky = url.get('sky');

// a paired screen carries its token after #t= (a browser never sends that part); keep it here and clean the address
let token = store.get('token', '');
{
  const m = /[#&]t=([^&]+)/.exec(location.hash);
  if (m) { token = decodeURIComponent(m[1]); store.set('token', token); history.replaceState(null, '', location.pathname + location.search); }
}
const headers = own => ({ ...(token ? { Authorization: 'Bearer ' + token } : {}), ...(own ? { 'X-Otherworld': '1' } : {}) });

// ---------------------------------------------------------------- what is going on
const M = { at: 0, hub: null, demo: false, canOpen: false, first: true, ...picture(null) };
const seen = new Map(Object.entries(store.get('hidden', {})));        // agent -> [state, since] when you said "got it"
const later = new Map(), heard = new Map();                           // agent -> until when its card stays away; agent -> what it last said
let misses = 0, locked = false, demo = null, lastBusy = performance.now(), answer = null;

// The hub has gone silent: nothing it said before counts as now. A hidden tab may only ask once a minute, so it gets longer.
const lost = () => locked || misses > 2 || (!!M.at && Date.now() / 1000 - M.at > (document.hidden ? 150 : 25));
function believe() { Object.assign(M, picture(answer, { at: M.at, lost: lost(), seen })); }

function apply(st) {
  answer = st; M.at = Date.now() / 1000; locked = false; misses = 0;
  believe();
  if (forget(seen, M.all)) store.set('hidden', Object.fromEntries(seen));
  let ring = false;
  for (const { kind, agent: a } of news(heard, M.all, M.first)) {
    if (kind === 'needs') { later.delete(a.id); ring = true; } else toast(kind === 'done' ? 'check' : 'x', kind === 'done' ? `${a.name} is done` : `${a.name} stopped with an error`, kind === 'done' ? '' : 'failed');
  }
  M.first = false; M.hub = st.hub || null; M.demo = !!st.demo; M.canOpen = !!st.can_open; M.showText = !!st.show_text; M.ui = st.ui || {};
  if (ring && chimeOn()) chime();
  if (M.agents.some(a => a.state === 'working' || a.state === 'needs')) lastBusy = performance.now();
  if (!worldId) choose(startWorld(), false);
  draw();
}
const chimeOn = () => (prefs.chime == null ? !!(M.ui && M.ui.chime) : prefs.chime);

let asked = 0, told = 0, demoAt = +(url.get('at') || 0), look = Infinity, wait = 10;
async function poll() {
  if (demo && performance.now() / 1000 < look) { apply(demo((performance.now() / 1000) + demoAt)); return; }
  const turn = ++asked;                                               // an answer that a newer one has overtaken is old news
  try {
    const r = await fetch('api/state', { headers: headers(), cache: 'no-store', signal: AbortSignal.timeout(6000) });
    const st = r.ok && /json/.test(r.headers.get('content-type') || '') ? await r.json() : null;
    if (turn < told) return;
    told = turn;
    if (st) { if (demo) { demo = null; heard.clear(); M.first = true; } apply(st); return; }
    if (r.status === 401 || r.status === 403) { demo = null; locked = true; misses = 0; answer = null; believe(); draw(); return; }
    // A plain web host has no hub, so the page shows the demo there. Anything else (a proxy that says 502) is a hub that is not up yet.
    if (!M.at && (r.ok || r.status === 404 || r.status === 405)) await startDemo();
    throw new Error('state ' + r.status);
  } catch {
    if (turn < told) return;
    told = turn;
    if (demo) { look = performance.now() / 1000 + wait; wait = Math.min(wait * 2, 600); return; }      // and it keeps looking for a hub, now and then
    misses++; draw();
  }
}
async function startDemo() {
  const made = (await import('./demo.js')).demoState;
  if (M.at || locked) return;                                         // a hub answered in the meantime
  demo = made; apply(demo((performance.now() / 1000) + demoAt));
}
async function pollForever() {
  await poll().catch(() => {});
  setTimeout(pollForever, demo ? 400 : misses ? Math.min(2000 * 2 ** Math.min(misses - 1, 3), 10000) : document.hidden ? 6000 : 2000);
}
document.addEventListener('visibilitychange', () => { if (!document.hidden) { poll(); stayAwake(); } });

// ---------------------------------------------------------------- words
function span(sec) {
  sec = Math.max(0, Math.round(sec));
  if (sec < 60) return 'under a minute';
  const m = Math.floor(sec / 60), h = Math.floor(m / 60), d = Math.floor(h / 24);
  return d ? `${d} day${d > 1 ? 's' : ''}` : h ? `${h} h${m % 60 && h < 6 ? ` ${m % 60} min` : ''}` : `${m} min`;
}
const brief = sec => (sec < 60 ? 'now' : span(sec));
const ago = sec => (sec < 60 ? 'just now' : `${span(sec)} ago`);
const ASK = { question: 'asked you a question', approval: 'wants your OK', plan: 'has a plan for you', other: 'is waiting for you' };
const asks = a => ASK[a.why] || ASK.other;
const said = a => (M.showText ? `“${a.line}”` : a.line);
const generic = a => /^(asked you a question|wants your ok|has a plan for you|is waiting for you|waiting for you)\.?$/i.test(a.line);
const up = s => s[0].toUpperCase() + s.slice(1);
const LAST = { needs: 'was waiting for you', failed: 'had stopped with an error', done: 'had finished', working: 'was working', idle: 'had nothing to do' };
function status(a) {
  const sec = Date.now() / 1000 - a.since;
  if (a.gone) return `No news from ${a.host ? a.host.label : 'its computer'}. When last heard it ${LAST[a.said] || LAST.idle}.`;
  if (a.state === 'needs') return `${up(asks(a))}, ${ago(sec)}`;
  if (a.state === 'failed') return `Stopped with an error, ${ago(sec)}`;
  if (a.state === 'done') return `Finished ${ago(sec)}. Your turn.`;
  if (a.state === 'idle') return 'Nothing to do';
  return `${a.line || 'Working'}. ${sec < 60 ? 'Just started' : span(sec) + ' so far'}`;
}
const place = a => [a.host && a.host.label, a.project !== a.name && a.project].filter(Boolean).join(' · ');
const where = a => { const sec = Date.now() / 1000 - a.since; return [a.host && a.host.label, sec < 60 ? 'just now' : span(sec)].filter(Boolean).join(' · '); };

// ---------------------------------------------------------------- the things around the world
const last = new WeakMap();
// writes only what changed; colours and numbers come in as data- attributes, so no inline styles are needed
function put(el, html) {
  if (last.get(el) === html) return false;
  last.set(el, html); el.innerHTML = html;
  el.querySelectorAll('[data-c]').forEach(e => e.style.setProperty('--c', `rgb(${e.dataset.c})`));
  el.querySelectorAll('[data-v]').forEach(e => e.style.setProperty('--v', e.dataset.v));
  return true;
}
function toast(ic, text, kind = '') {
  const el = document.createElement('div');
  el.className = 'toast ' + kind; el.innerHTML = icon(ic) + esc(text);
  toasts.append(el);
  while (toasts.children.length > 3) toasts.firstChild.remove();
  setTimeout(() => el.remove(), 7000);
}

function draw() {
  if (lost() !== M.lost) believe();
  const now = Date.now() / 1000, off = M.lost;
  // the call card: the one that has waited longest first, the others under it. Who, what, on which computer, since when
  const calls = M.waiting.filter(a => !(later.get(a.id) > now)), a = calls[0], named = ui.layout === 'strip' || ui.h < 520 ? 1 : clamp(Math.floor((ui.w / ui.s + 100) / 200), 1, 4);
  callBox.hidden = !a;
  if (a) {
    const sec = now - a.since;
    callBox.classList.toggle('late', sec > 600);
    put(callBox, `<div class="ring"><span class="mark" aria-hidden="true">!</span><button type="button" class="who" data-agent="${esc(a.id)}"><b>${esc(a.name)}</b><small><span>${esc(a.line && !generic(a) ? said(a) : up(asks(a)))}</span><span class="at">${esc(where(a))}</span></small></button>`
      + `<span class="go">${a.open && a.open.link && M.canOpen ? `<button type="button" data-open="${esc(a.id)}">Open</button>` : ''}<button type="button" class="soft" data-later="${esc(a.id)}">Later</button></span></div>`
      + (calls.length > 1 ? `<div class="more">${calls.slice(1, named).map(b => `<button type="button" data-agent="${esc(b.id)}"${b.name.length > 18 ? ' data-long' : ''}><span>${esc(b.name)}</span> · ${brief(now - b.since)}</button>`).join('')}${calls.length > named ? `<button type="button" data-do="list">${calls.length - named} more</button>` : ''}</div>` : ''));
  }
  // an open panel covers the card, so it carries the call itself
  const line = $('#sheet .calling');
  if (line) { line.hidden = !a; if (a) put(line, `<b>${esc(a.name)}</b><span>${esc(up(asks(a)))}</span><span class="at">${esc(where(a))}</span>`); line.dataset.call = a ? a.id : ''; }
  clear();
  // the bar
  if (put($('#hosts'), M.hosts.map(m => {
    const gone = m.gone, x = m.metrics || {}, ram = x.ram_total_gb ? x.ram_used_gb / x.ram_total_gb * 100 : null;
    const what = gone ? 'offline' + (m.waited ? `, ${m.waited} ${m.waited > 1 ? 'were' : 'was'} waiting` : '') : [m.working && `${m.working} working`, m.done && `${m.done} done`].filter(Boolean).join(', ') || (m.waiting || m.failed ? '' : 'quiet');
    return `<button type="button" class="host${gone ? ' off' : ''}" data-host="${esc(m.id)}" data-c="${m.color}"><i></i><b>${esc(m.label)}</b>`
      + (m.waiting && !gone ? `<span class="you">${m.waiting}<span> need${m.waiting > 1 ? '' : 's'} you</span></span>` : '') + (m.failed && !gone ? `<span class="bad">${m.failed} failed</span>` : '')
      + (what ? `<span class="what">${what}</span>` : '')
      + (gone || x.cpu_pct == null ? '' : `<span class="meters" title="Processor and memory"><u data-v="${Math.round(x.cpu_pct)}"></u>${ram == null ? '' : `<u data-v="${Math.round(ram)}"></u>`}</span>`) + '</button>';
  }).join('') + (M.demo ? '<span class="host"><span>Demo, not your agents</span></span>' : ''))) squeeze();
  // the tab, for people who keep this in one
  const n = M.waiting.length, title = n ? `(${n}) ${M.waiting[0].name} needs you` : 'Otherworld';
  if (document.title !== title) { document.title = title; $('link[rel=icon]').href = n ? 'icon-call.svg' : 'icon.svg'; }
  // what is wrong, if anything
  const asking = off ? M.all.filter(x => x.said === 'needs') : [];
  const say = off && !locked && M.at ? `Lost the hub ${ago(now - M.at)}. ${asking.length ? `${asking[0].name}${asking.length > 1 ? ` and ${asking.length - 1} more` : ''} ${asking.length > 1 ? 'were' : 'was'} waiting for you then. ` : ''}Trying again.` : '';
  note.hidden = !say; if (say) put(note, esc(say));
  const card = locked ? '<h1>This screen is not paired yet</h1><p>On the hub’s own screen, open “Another screen” and scan the code there.</p>'
    : misses > 2 && !M.at ? '<h1>Looking for the hub</h1><p>Is Otherworld running on that computer?</p>'
      : M.at && !off && !M.all.some(x => !x.quiet) ? '<h1>No agents yet</h1><p>Start Claude Code or Codex on this computer. It walks in here by itself.</p><p>Another computer: <button type="button" class="link" data-do="screens">how to add it</button></p>' : '';
  $('#welcome').hidden = !card; if (card) put($('#welcome'), card);
  if (!worldId && (locked || misses > 1)) choose(startWorld(), false);
  if (!listBox.hidden) drawList();
  if (!bubble.hidden) drawBubble();
  drawTags();
}

// many computers on a small screen: first the words go, then the meters, then all but the number of those that need you
function squeeze() {
  const el = $('#hosts'), steps = ['tight', 'tighter', 'tightest'];
  el.classList.remove(...steps);
  for (const c of steps) if (el.scrollWidth > el.clientWidth + 1) el.classList.add(c);
}

function drawList() {
  const now = Date.now() / 1000, groups = [['needs', 'Needs you'], ['failed', 'Stopped with an error'], ['done', 'Done, your turn'], ['working', 'Working'], ['idle', 'Nothing to do'], ['gone', 'No news from their computer']];
  put(listBox, groups.map(([s, title]) => {
    const of = M.all.filter(a => (a.gone ? 'gone' : a.state) === s).sort((a, b) => (s === 'needs' ? a.since - b.since : b.since - a.since));
    const what = a => (s === 'working' ? a.line : s === 'needs' ? (generic(a) ? '' : a.line) || asks(a) : s === 'gone' ? LAST[a.said] : '');
    return of.length ? `<h2 class="${s}">${title}</h2>` + of.map(a => `<button type="button" class="row ${s}" data-agent="${esc(a.id)}" data-c="${a.color}"><i></i><b>${esc(a.name)}</b><span>${s === 'gone' ? '' : brief(now - a.since)}</span><em>${esc([what(a), place(a)].filter(Boolean).join(' · '))}</em></button>`).join('') : '';
  }).join('') || '<h2>No agents yet</h2>');
}

// the names under the agents, and the computers' names over their halls
const tags = new Map(), signs = new Map();
function drawTags() {
  const seen = new Set();
  for (const a of [...M.agents, ...M.idle]) {
    seen.add(a.id);
    let g = tags.get(a.id);
    if (!g) {
      const el = document.createElement('button');
      el.type = 'button'; el.dataset.agent = a.id; el.hidden = true; tagBox.append(el);
      tags.set(a.id, g = { el, x: 0, y: 0, at: 0, slot: -1, better: 1, sig: '', w: 0, h: 0, px: NaN, py: NaN });
    }
    const sig = `${a.name}|${a.state}|${ui.s}`;
    if (g.sig !== sig) {
      g.sig = sig; g.w = 0; g.el.className = `tag ${a.state}`; g.el.textContent = a.name;
      g.el.setAttribute('aria-label', `${a.name}: ${a.state === 'needs' ? 'needs you' : a.state === 'done' ? 'done' : a.state === 'failed' ? 'stopped with an error' : a.state}`);
    }
  }
  for (const [id, g] of tags) if (!seen.has(id)) { g.el.remove(); tags.delete(id); }
  const here = new Set(M.machines.map(m => m.id));
  for (const m of M.machines) {
    let g = signs.get(m.id);
    if (!g) { const el = document.createElement('span'); el.className = 'sign'; el.hidden = true; signBox.append(el); signs.set(m.id, g = { el, sig: '', w: 0, h: 0, px: NaN, py: NaN }); }
    const sig = `${m.label}|${m.color}|${ui.s}`;
    if (g.sig !== sig) { g.sig = sig; g.w = 0; g.el.textContent = m.label; g.el.style.color = rgb(m.color); }
  }
  for (const [id, g] of signs) if (!here.has(id)) { g.el.remove(); signs.delete(id); }
}
function size(g) { if (!g.w) { g.el.hidden = false; g.w = g.el.offsetWidth; g.h = g.el.offsetHeight; } }
function move(g, x, y) {
  if (g.el.hidden) g.el.hidden = false;
  if (Math.abs(x - g.px) < 0.4 && Math.abs(y - g.py) < 0.4) return;
  g.px = x; g.py = y; g.el.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px)`;
}
// every frame: under its agent if that is free, else a little to the side, lower, or above; a thin line shows whose it is when
// it is far. No name covers another one or somebody who waits for you. Without room it stays away: the list has them all.
const SLOTS = [0, 1, 2, 3, 4, 5], SIGN = 2.7;               // 0 to 3 below, 4 and 5 above; the sign over a head ends this many radii up
function hang(k, dt) {
  const boxes = [], lines = [], spots = stage.spots(), W = ui.w, H = ui.h, own = stage.world && stage.world.names;
  const hit = (x, y, w, h, id, m) => {                                   // m: more or less room than usual, but never one over the other
    const mx = Math.max(0, 3 + m), my = Math.max(0, 2 + Math.min(m, 0.5));
    return boxes.find(b => b[4] !== id && x < b[0] + b[2] + mx && x + w + mx > b[0] && y < b[1] + b[3] + my && y + h + my > b[1]);
  };
  const places = ui.layout === 'tall' ? [0, 1, 2, 4] : SLOTS;          // a phone keeps the street below free
  if (ui.card) boxes.push(ui.card);
  const free = stage.free().map(part => part.map(v => v * k));         // what the world keeps free
  boxes.push(...free);
  const seen = new Set();
  if (!own) for (const g of stage.signs()) {
    const s = signs.get(g.id); if (!s) continue;
    size(s);
    const x = clamp(g.x * k - s.w / 2, 4, W - s.w - 4), y = clamp(g.y * k - s.h, 4, H - s.h - 4);
    if (free.some(b => x < b[0] + b[2] && x + s.w > b[0] && y < b[1] + b[3] && y + s.h > b[1])) continue;
    seen.add(g.id); move(s, x, y); boxes.push([x, y, s.w, s.h]);
  }
  for (const [id, s] of signs) if (!seen.has(id) && !s.el.hidden) s.el.hidden = true;
  const got = new Set(), state = p => (M.byId.get(p.id) || {}).state, turn = new Map([...M.agents, ...M.waiting].map((a, i) => [a.id, i]));      // those who wait: longest first
  if (!own) for (const p of spots) if (state(p) === 'needs') { const r = p.r * k; boxes.push([p.x * k - r * 0.7, p.y * k - r * SIGN, r * 1.4, r * (SIGN + 0.8), p.id]); }
  if (!own) for (const p of spots.slice().sort((a, b) => (RANK[state(b)] || 0) - (RANK[state(a)] || 0) || turn.get(a.id) - turn.get(b.id))) {
    const g = tags.get(p.id), a = M.byId.get(p.id);
    if (!g || !a || a.state === 'idle') continue;
    size(g);
    // on a short leash: an agent that only bobs or shakes does not move its name, one that goes somewhere takes it along
    const cx = p.x * k, body = p.y * k, r = p.r * k * 0.92, mid = clamp(cx - g.w / 2, 4, W - g.w - 4), step = g.h + 3, leash = Math.min(9 * ui.s, r * 0.5);
    const cy = g.at = Number.isNaN(g.py) ? body : clamp(g.at + (body - g.at) * Math.min(1, dt * 0.5), body - leash, body + leash);
    const over = state(p) === 'needs' ? cy - r * SIGN - g.h - 3 : cy - r - g.h * 1.9;     // above the head, and above its sign
    const at = i => (i < 4 ? cy + r + 3 + i * step : over - (i - 4) * step);
    const fits = (i, m) => {                                            // where it fits at this height with that much room around it, or null
      const y = at(i), b = y >= 2 && y + g.h <= H - 2 ? hit(mid, y, g.w, g.h, p.id, m) : null;
      if (y < 2 || y + g.h > H - 2) return null;
      if (!b) return mid;
      const gap = 4 + Math.max(0, m), near = [b[0] + b[2] + gap, b[0] - g.w - gap].filter(x => Math.abs(x - mid) < g.w * 0.42 && x >= 4 && x + g.w <= W - 4 && !hit(x, y, g.w, g.h, p.id, m));
      return near.length ? near.sort((x, z) => Math.abs(x - mid) - Math.abs(z - mid))[0] : null;
    };
    // its place may get a little tight before it leaves it, and a better one needs a little more room: a neighbour that bobs moves nobody
    const held = places.includes(g.slot) && fits(g.slot, -4) != null, spot = i => fits(i, i === g.slot ? -4 : held ? 3 : 0);
    let slot = places.find(i => spot(i) != null) ?? -1;
    // where nothing fits the name goes at once; a new or a better place must stay free for a moment first: no flicker
    if (slot === g.slot) g.better = 0;
    else if (slot >= 0 && (g.slot < 0 || held) && (g.better += dt) < 0.7) slot = g.slot;
    else g.better = 0;
    const x = slot < 0 ? 0 : spot(slot);
    g.slot = slot;
    if (slot < 0) continue;
    got.add(p.id);
    const y = clamp(at(slot), 2, H - g.h - 2), fresh = Number.isNaN(g.py);
    // it glides to a new place, but follows a moving agent at once, so it stays clear of its neighbours
    const glide = (from, to) => { const d = to - from, step = Math.max(Math.abs(d) * Math.min(1, dt * 9), 90 * dt); return Math.abs(d) <= step ? to : from + Math.sign(d) * step; };
    boxes.push([x, y, g.w, g.h]);
    if (slot) lines.push([cx, slot < 4 ? cy + r : cy - r * 0.6, x + g.w / 2, slot < 4 ? y : y + g.h]);
    g.y = fresh || Math.abs(y - g.y) > 160 ? y : glide(g.y, y);
    g.aside = fresh ? x - mid : glide(g.aside || 0, x - mid);
    move(g, clamp(mid + g.aside, 4, Math.max(4, W - g.w - 4)), g.y);
  }
  for (const [id, g] of tags) if (!got.has(id) && !g.el.hidden) { g.el.hidden = true; g.py = NaN; g.slot = -1; g.better = 0; }
  if (lines.length && prefs.names) {
    const c = stage.ctx;
    c.lineCap = 'round';
    for (const [col, lw] of [['rgba(6, 8, 14, 0.55)', 3.4], ['rgba(232, 238, 250, 0.75)', 1.3]]) {
      c.strokeStyle = col; c.lineWidth = lw / k * ui.s; c.beginPath();
      for (const [x0, y0, x1, y1] of lines) { c.moveTo(x0 / k, y0 / k); c.lineTo(x1 / k, y1 / k); }
      c.stroke();
    }
  }
}

// ---------------------------------------------------------------- the bubble: one agent or one computer
let picked = null, near = null;
function openBubble(kind, id, x, y, under) { picked = { kind, id }; near = { x, y, under }; bubble.hidden = false; last.delete(bubble); drawBubble(true); }
function closeBubble() { bubble.hidden = true; picked = null; }
function drawBubble(fresh) {
  let html = '';
  if (picked.kind === 'agent') {
    const a = M.byId.get(picked.id);
    if (!a) return closeBubble();
    const o = a.open || {}, link = o.link && M.canOpen;
    html = `<button type="button" class="x" data-do="close" aria-label="Close">${icon('x')}</button><h2>${esc(a.name)}</h2><p class="st ${a.state}">${esc(status(a))}</p>`
      + (a.state === 'needs' && a.line && !generic(a) ? `<p>${esc(said(a))}</p>` : '')
      + `<p>${esc([place(a), a.model].filter(Boolean).join(' · '))}</p>${o.cmd ? `<code>${esc(o.cmd)}</code>` : ''}<div class="acts">`
      + (link && !a.gone ? `<button type="button" class="btn main" data-open="${esc(a.id)}">Open</button>` : '') + (o.cmd ? `<button type="button" class="btn${link ? '' : ' main'}" data-copy="${esc(a.id)}">Copy command</button>` : '')
      + (a.state === 'needs' ? `<button type="button" class="btn" data-later="${esc(a.id)}">Later</button>` : '')
      + (a.state === 'done' || a.state === 'failed' ? `<button type="button" class="btn" data-seen="${esc(a.id)}">Got it</button>` : '') + '</div>';
  } else {
    const m = M.hosts.find(h => h.id === picked.id);
    if (!m) return closeBubble();
    const x = m.metrics || {}, os = { macos: 'macOS', windows: 'Windows', linux: 'Linux' }[x.os] || x.os || '';
    const rows = [os, x.cpu_pct != null && `Processor ${Math.round(x.cpu_pct)} %`, x.ram_total_gb && `Memory ${x.ram_used_gb.toFixed(1)} of ${Math.round(x.ram_total_gb)} GB`,
      x.gpu_util_pct != null && `Graphics ${Math.round(x.gpu_util_pct)} %`, x.temp_c != null && `${Math.round(x.temp_c)} °C`, x.battery_pct != null && `Battery ${Math.round(x.battery_pct)} %`].filter(Boolean);
    html = `<button type="button" class="x" data-do="close" aria-label="Close">${icon('x')}</button><h2>${esc(m.label)}</h2><p class="st">${m.gone ? `Offline, last heard ${ago((m.age_s || 0) + Date.now() / 1000 - M.at)}` : `${m.working || 'No'} agent${m.working === 1 ? '' : 's'} working`}</p>`
      + rows.map(r => `<p>${esc(r)}</p>`).join('') + (m.err ? `<p>${esc(m.err)}</p>` : '');
  }
  if (put(bubble, html) || fresh) {
    const r = bubble.getBoundingClientRect(), W = innerWidth, H = innerHeight;
    const card = callBox.hidden ? 8 : callBox.getBoundingClientRect().bottom + 8, x = clamp(near.under ? near.x : near.x + 18, 8, W - r.width - 8);
    const y = clamp(near.under ? near.y + 14 : near.y - r.height / 2, Math.min(card, Math.max(8, H - r.height - 8)), Math.max(8, H - r.height - 8));
    bubble.style.transform = `translate(${Math.round(x)}px, ${Math.round(y)}px)`;
  }
}

async function openAgent(id) {
  const a = M.byId.get(id);
  if (!a) return;
  try {
    const r = await fetch('api/open', { method: 'POST', headers: { ...headers(true), 'Content-Type': 'application/json' }, body: JSON.stringify({ host_id: a.host_id, id: a.own }) });
    if (!r.ok) throw new Error(String(r.status));
    closeBubble(); toast('check', `Opened ${a.name}`);
  } catch { toast('x', `Could not open ${a.name}`, 'failed'); }
}
async function copy(text) {
  try { await navigator.clipboard.writeText(text); return true; } catch { /* a plain http page may not: fall back */ }
  const code = bubble.querySelector('code') || sheet.querySelector('code');
  if (!code) return false;
  const r = document.createRange(); r.selectNodeContents(code); getSelection().removeAllRanges(); getSelection().addRange(r);
  return document.execCommand('copy');
}

// ---------------------------------------------------------------- the panels
function show(title, html, small) {
  sheet.className = small ? 'small' : ''; last.delete(sheet);
  put(sheet, `<header><h1>${title}</h1><button type="button" data-do="shut" aria-label="Close">${icon('x')}</button></header><button type="button" class="calling" hidden></button><div class="in">${html}</div>`);
  if (!sheet.open) sheet.showModal();
  draw();
}
// the card of an agent that needs you is never covered: the list starts under it, the bubble opens under it, no name is on it
function clear() {
  const c = callBox.hidden ? null : callBox.getBoundingClientRect(), under = c && !listBox.hidden && c.left < listBox.offsetWidth ? `${Math.ceil(c.bottom + 8)}px` : '';
  ui.card = c && [c.left, c.top, c.width, c.height];
  if (listBox.style.top !== under) listBox.style.top = under;
}
let custom = [];
const worlds = () => [...custom, ...WORLDS];
async function showWorlds() {
  try {
    const r = demo ? null : await fetch('api/worlds', { headers: headers(), signal: AbortSignal.timeout(3000) });
    if (r && r.ok) custom = ((await r.json()).custom || []).filter(f => /^[a-z\d][\w-]*\.js$/i.test(f)).map(f => ({ id: 'my-' + f.slice(0, -3), name: f.slice(0, -3).replace(/[-_]/g, ' '), note: 'Your own world.', group: 'Yours', own: true, url: new URL('custom/' + f, location.href).href }));
  } catch { /* the worlds that ship are enough */ }
  const all = worlds(), groups = [...new Set(all.map(w => w.group))];
  show('Choose a world', groups.map(g => `<h2>${esc(g)}</h2><div class="grid">${all.filter(w => w.group === g).map(w => `<button type="button" class="card" data-world="${esc(w.id)}"${w.id === worldId ? ' aria-current="true"' : ''}><canvas width="480" height="270"></canvas><b>${esc(w.name)}</b><span>${esc(w.note)}</span></button>`).join('')}</div>`).join('')
    + `<h2>A new one by itself</h2><div class="pick" data-pref="rotate">${[[0, 'Never'], [15, 'Every 15 min'], [60, 'Every hour'], [1440, 'Every day']].map(([v, t]) => opt('rotate', v, t)).join('')}</div>`);
  // The pictures: each world, drawn once with your own agents, one after the other so nothing stutters. They stay as they
  // are while the panel is open, so nobody in them needs you or has failed. A world of your own is a program: it runs when
  // you choose it, not before, so its card has a letter instead.
  const spare = new Stage(makeCanvas(960, 540)), run = ++thumbRun, calm = M.agents.map(a => (a.state === 'done' ? a : { ...a, state: 'working' }));
  for (const w of all) {
    const c = sheet.querySelector(`[data-world="${CSS.escape(w.id)}"] canvas`);
    if (!sheet.open || run !== thumbRun || !c) return;
    if (w.own) { letter(c, w.name); continue; }
    try {
      await spare.use(w.id, w.url);
      const env = envFor(960, 540, 0.75); env.preview = true; env.agents = calm; env.count = null;
      for (let i = 0; i < 3; i++) { env.t = 40 + i * 0.1; env.dt = 0.1; spare.frame(env); }
      c.getContext('2d').drawImage(spare.canvas, 0, 0, 480, 270);
    } catch (e) { console.error(w.id, e); }
    spare.state = null;
    await new Promise(r => setTimeout(r, 30));
  }
}
let thumbRun = 0;
function letter(c, name) {
  const g = c.getContext('2d'), sky = g.createLinearGradient(0, 0, 480, 270);
  sky.addColorStop(0, '#1b2440'); sky.addColorStop(1, '#0b1020'); g.fillStyle = sky; g.fillRect(0, 0, 480, 270);
  g.fillStyle = rgba([125, 211, 252], 0.9); g.textAlign = 'center'; g.textBaseline = 'middle'; g.font = '750 128px ui-rounded, system-ui, sans-serif'; g.fillText([...name][0].toUpperCase(), 240, 142);
}
const opt = (k, v, t) => `<button type="button" data-set="${k}" data-to='${JSON.stringify(v)}' aria-pressed="${(k === 'chime' ? chimeOn() : prefs[k]) === v}">${t}</button>`;
const set = (title, hint, k, opts) => `<div class="set"><div><b>${title}</b>${hint ? `<span>${hint}</span>` : ''}</div><div class="pick">${opts.map(([v, t]) => opt(k, v, t)).join('')}</div></div>`;
function showSettings() {
  show('Settings', set('Chime', 'Two soft notes when an agent needs you', 'chime', [[false, 'Off'], [true, 'On']])
    + set('Names', 'Under every agent, where there is room. Off: only under those that need you', 'names', [[true, 'On'], [false, 'Off']])
    + set('Text', '', 'size', [[0.85, 'S'], [1, 'M'], [1.25, 'L'], [1.5, 'XL']])
    + set('Sky', '', 'sky', [['auto', 'Follows the sun'], ['day', 'Day'], ['dusk', 'Dusk'], ['night', 'Night']])
    + set('Clock', '', 'clock', [[24, '24 h'], [12, '12 h'], [0, 'Off']])
    + set('Motion', 'Calm draws fewer frames and uses less power', 'calm', [[false, 'Full'], [true, 'Calm']])
    + set('Keep the display awake', '', 'awake', [[true, 'Yes'], [false, 'No']])
    + (sound.on ? '<div class="set"><div><b>Sound input</b><span>Heard here, never recorded or sent</span></div><select id="inputs"></select></div>' : ''), true);
  if (sound.on) sound.inputs().then(l => {
    const s = $('#inputs'); if (!s) return;
    s.innerHTML = l.map(d => `<option value="${esc(d.deviceId)}"${d.deviceId === sound.device ? ' selected' : ''}>${esc(d.label || 'Input')}</option>`).join('');
    s.onchange = async () => { prefs.input = s.value; save(); await toggleSound(true); };
  });
}
async function showScreens() {
  let link = null;
  try { const r = await fetch('api/link', { headers: headers(true), signal: AbortSignal.timeout(4000) }); if (r.ok) link = await r.json(); } catch { /* shown as text below */ }
  const add = '<h2>Another computer</h2><p>Its agents join this screen. Run this here. It gives you one line to run on the other computer:</p><code>otherworld link</code>';
  const there = link && link.lan && link.urls && link.urls.length ? link.urls[0] + '/#t=' + encodeURIComponent(link.view_token || '') : '';
  show('Another screen or computer', '<h2>Another screen</h2>' + (there ? `<div class="pair"><canvas id="qr" width="10" height="10" role="img" aria-label="QR code with the address of this screen"></canvas><div><p>Scan this with a tablet or a phone, or type it into a TV’s browser. That screen can look, not touch.</p><code>${esc(there)}</code><button type="button" class="btn" data-copytext="${esc(there)}">Copy</button></div></div>`
    : link ? '<p>Right now only this computer can see it. To let a tablet, a phone or a TV on your network look too:</p><code>otherworld setup --yes --network on</code>' : '<p>Open this panel on the hub’s own screen to pair a tablet or a phone.</p>') + add, true);
  if (there) {
    const { qr } = await import('./qr.js'), code = qr(there), c = $('#qr'), n = code.size + 8;
    c.width = c.height = n;
    const g = c.getContext('2d'); g.fillStyle = '#fff'; g.fillRect(0, 0, n, n); g.fillStyle = '#000';
    for (let y = 0; y < code.size; y++) for (let x = 0; x < code.size; x++) if (code.at(x, y)) g.fillRect(x + 4, y + 4, 1, 1);
  }
}

// ---------------------------------------------------------------- the world
const stage = new Stage(canvas), sound = new Sound(), ui = { w: 1, h: 1, k: 1, s: 1, layout: 'wide' };
let worldId = '', taps = [], t = 0, then = 0, rest = 0, slow = 0, turned = Date.now(), hover = false;

const startWorld = () => {
  const ask = url.get('world') || prefs.world || (M.ui && M.ui.world) || FIRST;
  return worlds().some(w => w.id === ask) || ask.startsWith('my-') ? ask : FIRST;
};
async function choose(id, keep = true) {
  const w = worlds().find(x => x.id === id) || (id.startsWith('my-') ? { id, url: new URL(`custom/${id.slice(3)}.js`, location.href).href } : WORLDS[0]);
  worldId = w.id; turned = Date.now();
  if (keep) { prefs.world = w.id; save(); }
  try {
    await stage.use(w.id, w.url); broken.delete(w.id);
    for (const g of tags.values()) { g.slot = -1; g.better = 1; g.py = NaN; }          // another world, other places: no gliding over from the old ones
  } catch (e) { console.error('world', w.id, e); if (worldId === w.id) giveUp(w); }
}
// a world that does not start, or fails three times in a row, makes room for one that works
const broken = new Set();
function giveUp(w) {
  broken.add(w.id);
  toast('x', `${w.name || w.id.replace(/^my-/, '')} does not work, here is another one`, 'failed');
  const next = [FIRST, ...WORLDS.map(x => x.id)].find(id => !broken.has(id));
  if (next) choose(next, false);
}
function turn(by) { const l = worlds(), i = l.findIndex(w => w.id === worldId); choose(l[(i + by + l.length) % l.length].id); }

function fit() {
  ui.w = view.clientWidth; ui.h = view.clientHeight;
  const W = innerWidth, H = innerHeight, short = Math.min(W, H), long = Math.max(W, H), aspect = ui.w / Math.max(1, ui.h);
  ui.s = clamp(Math.min(short / 1000, long / 1800), 0.9, 4) * prefs.size;
  document.documentElement.style.setProperty('--s', ui.s.toFixed(3));
  ui.k = Math.max(1, Math.min(short / 1080, long / 1920));                       // a big screen gets the same picture, larger
  ui.layout = aspect > 3.1 || ui.h < 190 ? 'strip' : aspect < 0.85 ? 'tall' : 'wide';
  body.classList.toggle('strip', ui.layout === 'strip'); body.classList.toggle('still', prefs.calm); body.classList.toggle('names-off', !prefs.names);
  drawTags();
}
new ResizeObserver(() => { fit(); fit(); tick(); squeeze(); clear(); stage.quality = 1; slow = 0; }).observe(document.documentElement);

const SILENT = { level: 0, bass: 0, mid: 0, high: 0, kick: 0, beat: 0, kicks: 0, since: 99, bands: new Float32Array(16) };
const tz = Intl.DateTimeFormat().resolvedOptions().timeZone || '';
function envFor(w, h, scale) {
  const d = new Date();
  return { w, h, scale, layout: 'wide', x0: w * 0.04, x1: w * 0.96, y0: 0, y1: h - 6, t: 0, dt: 0.033, agents: M.agents, idle: M.idle, count: M.count,
    machines: M.machines, audio: SILENT, taps: [], rest: 0, makeCanvas,
    sun: prefs.sky === 'day' ? sunFrom(38) : prefs.sky === 'dusk' ? sunFrom(1) : prefs.sky === 'night' ? sunFrom(-24) : sunAt(d, tz),
    clock: { h: d.getHours(), m: d.getMinutes(), s: d.getSeconds(), ms: d.getMilliseconds(), weekday: d.getDay(), day: d.getDate(), month: d.getMonth() + 1, year: d.getFullYear() } };
}
function frame(ms) {
  requestAnimationFrame(frame);
  const now = ms / 1000, fps = sound.on ? 60 : prefs.calm || rest > 0.9 ? 15 : 30, gap = now - then;
  if (gap < 1 / fps - 0.005) return;
  then = now;
  if (!worldId || ui.h < 20) return;
  const dt = Math.min(0.1, gap); t += dt;
  // nothing going on for three minutes: everything slows down and dims a little
  rest += clamp((performance.now() - lastBusy > 180000 ? 1 : 0) - rest, -dt * 1.5, dt / 8);
  const env = envFor(ui.w / ui.k, ui.h / ui.k, ui.k * (devicePixelRatio || 1));
  // a long low display: the worlds with a layout of their own for it use that, the others have room enough for the wide one
  const strip = ui.layout === 'strip';
  env.layout = strip && env.h >= 240 && !(stage.world && stage.world.strip) ? 'wide' : ui.layout; env.y0 = (strip ? 62 : 148) * ui.s / ui.k; env.t = t; env.dt = dt; env.rest = rest; env.taps = taps; env.audio = sound.update(dt, now);
  if (!listBox.hidden && listBox.offsetWidth < ui.w * 0.5) env.x0 = Math.max(env.x0, (listBox.offsetWidth + 24) / ui.k);
  const c0 = performance.now();
  stage.frame(env); taps = [];
  if (stage.failures >= 3) { stage.failures = 0; giveUp(worlds().find(w => w.id === worldId) || { id: worldId }); }
  hang(ui.k, dt);
  // a slow computer gets a softer picture rather than a stuttering one
  slow = clamp(slow + (performance.now() - c0 > 900 / fps || gap > 2.2 / fps ? 1 : -0.5), 0, 60);
  if (slow >= 45 && stage.quality > 0.5) { stage.quality = Math.max(0.5, stage.quality - 0.2); slow = 0; }
}

// ---------------------------------------------------------------- hands
let quiet = 0;
function awake() { body.classList.remove('quiet'); clearTimeout(quiet); quiet = setTimeout(() => { if (!sheet.open && !$('#tools').contains(document.activeElement)) body.classList.add('quiet'); }, 4000); }
for (const e of ['pointermove', 'pointerdown', 'keydown', 'wheel']) addEventListener(e, awake, { passive: true });
function spotAt(e) {
  const r = canvas.getBoundingClientRect(), x = (e.clientX - r.left) / ui.k, y = (e.clientY - r.top) / ui.k;
  let best = null, bd = 1e9;
  for (const p of stage.spots()) { const d = Math.hypot(p.x - x, p.y - y); if (d < Math.max(p.r, 24) * 1.1 && d < bd) { bd = d; best = p; } }
  return { x, y, best };
}
canvas.addEventListener('pointerdown', e => {
  const { x, y, best } = spotAt(e);
  if (best) openBubble('agent', best.id, e.clientX, e.clientY);
  else { if (!bubble.hidden) closeBubble(); else taps.push({ x, y }); }
});
canvas.addEventListener('pointermove', e => { const on = !!spotAt(e).best; if (on !== hover) { hover = on; canvas.style.cursor = on ? 'pointer' : ''; } });

const DO = {
  worlds: showWorlds, settings: showSettings, screens: showScreens, close: closeBubble, shut: () => sheet.close(),
  list() { listBox.hidden = !listBox.hidden; prefs.list = !listBox.hidden; save(); draw(); press(); },
  sound: () => toggleSound(!sound.on), full() { if (document.fullscreenElement) document.exitFullscreen(); else document.documentElement.requestFullscreen().catch(() => {}); },
};
function press() { $('[data-do=sound]').setAttribute('aria-pressed', sound.on); $('[data-do=list]').setAttribute('aria-pressed', !listBox.hidden); }
async function toggleSound(on) {
  if (on) {
    let ok = await sound.start(prefs.input);
    if (ok === false && prefs.input) { prefs.input = ''; ok = await sound.start(); }
    if (ok === null) return;                                          // pressed again in the meantime: that press decides
    if (ok) toast('check', `Listening to ${sound.label}`); else toast('x', sound.error, 'failed');
  } else sound.stop();
  prefs.sound = sound.on; save(); press();
}
document.addEventListener('click', async e => {
  const b = e.target.closest('button'); if (!b) { if (e.target === sheet) sheet.close(); return; }
  const d = b.dataset;
  if (d.do) DO[d.do]();
  else if (d.agent) { if (b.classList.contains('row') || b.classList.contains('who') || b.classList.contains('tag') || b.parentNode.classList.contains('more')) { const r = b.getBoundingClientRect(), row = b.classList.contains('row'); openBubble('agent', d.agent, row ? r.right : r.left, row ? r.top + r.height / 2 : r.bottom, !row); } }
  else if (d.host) { const r = b.getBoundingClientRect(); openBubble('host', d.host, r.left, r.top - 90 * ui.s); }
  else if (d.open) openAgent(d.open);
  else if (d.later) { later.set(d.later, Date.now() / 1000 + 600); closeBubble(); draw(); toast('check', 'Back in 10 minutes'); }
  else if (d.seen) { const a = M.byId.get(d.seen); if (a) { seen.set(a.id, [a.said, a.since]); store.set('hidden', Object.fromEntries(seen)); believe(); } closeBubble(); draw(); }
  else if (d.call) { sheet.close(); const r = callBox.getBoundingClientRect(); openBubble('agent', d.call, r.left, r.bottom, true); }
  else if (d.copy) { const a = M.byId.get(d.copy); if (a && a.open) toast(...(await copy(a.open.cmd) ? ['check', 'Copied. Paste it in a terminal.'] : ['x', 'Could not copy it', 'failed'])); }
  else if (d.copytext) toast(...(await copy(d.copytext) ? ['check', 'Copied'] : ['x', 'Could not copy it', 'failed']));
  else if (d.world) { choose(d.world); sheet.close(); }
  else if (d.set) {
    prefs[d.set] = JSON.parse(d.to); save(); b.parentNode.querySelectorAll('button').forEach(x => x.setAttribute('aria-pressed', x === b));
    fit(); tick(); turned = Date.now(); stayAwake(); if (d.set === 'chime' && prefs.chime) chime();
  }
});
addEventListener('keydown', e => {
  if (e.metaKey || e.ctrlKey || e.altKey || /^(INPUT|SELECT|TEXTAREA)$/.test(e.target.tagName)) return;
  const k = e.key.toLowerCase();
  if (k === 'escape') { if (!bubble.hidden) closeBubble(); return; }
  if (sheet.open) return;
  if (k === 'arrowright' || k === 'arrowleft') turn(k === 'arrowright' ? 1 : -1);
  else if ({ w: 1, l: 1, s: 1, f: 1 }[k]) DO[{ w: 'worlds', l: 'list', s: 'sound', f: 'full' }[k]]();
});

let lock = null;
async function stayAwake() {
  try {
    if (prefs.awake && !document.hidden) { if (!lock || lock.released) lock = await navigator.wakeLock.request('screen'); } else if (lock) { await lock.release(); lock = null; }
  } catch { /* not every browser, not over plain http */ }
}
function tick() {
  const d = new Date();
  $('#time').hidden = !prefs.clock;
  $('#time').textContent = d.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit', hourCycle: prefs.clock === 24 ? 'h23' : 'h12' }).replace(/\s?[AP]M$/i, '');
  $('#date').textContent = d.toLocaleDateString(undefined, { weekday: 'long', month: 'long', day: 'numeric' });
  if (M.at) draw();
  if (prefs.rotate && !sheet.open && bubble.hidden) {
    const l = WORLDS;
    if (prefs.rotate === 1440) { const id = l[Math.floor((d - d.getTimezoneOffset() * 6e4) / 864e5) % l.length].id; if (id !== worldId && worldId) choose(id, false); }
    else if (Date.now() - turned > prefs.rotate * 60000) choose(l[(l.findIndex(w => w.id === worldId) + 1) % l.length].id, false);
  }
}

// ---------------------------------------------------------------- go
fit(); tick(); setInterval(tick, 1000); awake(); stayAwake();
listBox.hidden = !prefs.list; press();
if (url.has('demo')) await startDemo();
pollForever(); requestAnimationFrame(frame);
if (prefs.sound) toggleSound(true);
