// Otherworld: the stage every world plays on. (MIT License)
//
// A world is one file in worlds/ that exports, as default:
//   { id, name, accent: [r, g, b],
//     load?() -> Promise,          once, before the first init (fetch data with `new URL(f, import.meta.url)`)
//     init(env) -> state,          once, and again when the size, the shape, the panels or the computers change
//     frame(ctx, state, env) }     every frame; 1 unit = 1 CSS pixel, (0, 0) is the top left
// and sets `state.spots = [{ id, x, y, r }]` every frame: where each agent it drew stands. The page hangs the agent's
// name there, and a tap near it opens the agent. `state.signs = [{ id, x, y }]` does the same for a computer's name (its
// id, the point the sign sits on). A world that writes the names itself says `names: true` and gets no labels.
//
// env = {
//   w, h                     CSS pixels;  layout: 'wide' | 'tall' | 'strip'
//   x0, x1, y1               keep the agents between x0 and x1 and above y1: panels may cover the rest
//   y0                       the card of an agent that needs you may cover what is above y0: put nothing to read there
//   t, dt                    seconds since start, seconds since the last frame (at most 0.1)
//   agents: [{ id, name, state, since, line, provider, activity, tier, mi, machine, color }]   at most 12, stable order
//            state: 'working' | 'needs' | 'failed' | 'done';  since = epoch seconds it entered that state
//            activity: 'edit' | 'read' | 'run' | 'web' | 'think' | 'talk' | 'other'
//            tier 0..4: how much the agent has done so far;  mi = index into machines;  color = its computer's colour
//   idle:   the same, for agents with nothing to do, at most 6: show them small and dim, asleep or strolling, never amber
//   count: { needs, working, failed, done, idle }   everybody, also those beyond the 12: say a number with countOf(env, 'needs')
//   machines: [{ id, label, code, color, status, waiting, working, failed, done, load }]   1 to 6
//   audio: { level, bass, mid, high (0..1), kick, beat (1 on a kick, gone in 0.1 s), kicks, since, bands[16] }
//   taps:   [{ x, y }]       taps on the world, not on an agent, since the last frame
//   clock:  { h, m, s, ms, weekday, day, month, year },  sun: { height, day 1..0, glow }
//   rest                     0 awake .. 1 resting (nothing going on for a while): slow down, dim a little
//   makeCanvas(w, h)         an offscreen canvas to keep what does not move
// }
//
// The rules every world keeps:
//   needs you = amber #FFB020, and nothing else is ever amber (isAmber() is the test). Three quick beats, then a pause.
//   working   = it moves.   failed = rose #FB7185 and perfectly still.   done = a green #34D399 check.
// Only original art: no logos, brands or characters from anything else.

export const AMBER = '#FFB020', ROSE = '#FB7185', DONE = '#34D399', WHITE = '#F8FAFC';

// one colour per computer, the same in every world and in the bar below; none near the amber
export const MACHINE_COLORS = [[125, 211, 252], [167, 139, 250], [94, 234, 212], [244, 114, 182], [129, 140, 248], [226, 232, 240]];
const LONE = { id: 'here', label: 'This computer', code: 'HERE', color: MACHINE_COLORS[0], status: 'ok', waiting: 0, working: 0, failed: 0, done: 0, load: null };
export const machinesOf = env => (env.machines && env.machines.length ? env.machines : [LONE]);
// how many agents are in a state; a world that says a number says this one, not how many it had room to draw
export const countOf = (env, state) => (env.count ? env.count[state] || 0 : env.agents.filter(a => a.state === state).length);

// the needs-you pulse, 0..1: three quick beats every 2.4 s, then still
export function needsPulse(t, seed = 0) {
  const ph = ((t / 2.4 + seed) % 1 + 1) % 1;
  let p = 0;
  for (let k = 0; k < 3; k++) { const e = (ph - 0.05 - k * 0.09) * 26; p += Math.exp(-e * e); }
  return Math.min(1, p);
}
export function hash(s) {
  let h = 2166136261;
  for (const c of String(s)) { h ^= c.charCodeAt(0); h = Math.imul(h, 16777619); }
  return (h >>> 0) / 4294967296;
}
// a small seeded random source, so a world looks the same every time it starts
export function rng(seed) {
  let a = Math.floor(seed * 4294967296) >>> 0 || 1;
  return () => {
    a = (a + 0x6D2B79F5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
export const clamp = (x, a = 0, b = 1) => Math.max(a, Math.min(b, x));
export const mix = (a, b, k) => a + (b - a) * k;
export const rgba = (c, a = 1) => `rgba(${c[0] | 0}, ${c[1] | 0}, ${c[2] | 0}, ${a})`;

// the amber test: hue within 7 degrees of #FFB020, saturation >= 0.65, value >= 0.45
export function isAmber(r, g, b) {
  r /= 255; g /= 255; b /= 255;
  const mx = Math.max(r, g, b), mn = Math.min(r, g, b), d = mx - mn;
  let h = 0;
  if (d > 0.0001) {
    if (mx === r) h = 60 * (((g - b) / d) % 6);
    else if (mx === g) h = 60 * ((b - r) / d + 2);
    else h = 60 * ((r - g) / d + 4);
    if (h < 0) h += 360;
  }
  const s = mx > 0 ? d / mx : 0, dh = Math.abs(h - 38.7);
  return Math.min(dh, 360 - dh) <= 7 && s >= 0.65 && mx >= 0.45;
}

// A plain agent mark for worlds that have no character of their own: a working dot that drifts, a pulsing amber disc, a
// still rose dot, a green check. size = radius in CSS px. Returns the spot to put in state.spots.
export function drawMark(ctx, a, x, y, size, t, accent = [125, 211, 252]) {
  const seed = hash(a.id);
  ctx.save();
  if (a.state === 'needs') {
    const p = needsPulse(t, seed);
    ctx.fillStyle = 'rgba(255, 176, 32, ' + (0.18 + 0.3 * p) + ')';
    ctx.beginPath(); ctx.arc(x, y, size * (1.6 + 0.6 * p), 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = AMBER;
    ctx.beginPath(); ctx.arc(x, y, size, 0, Math.PI * 2); ctx.fill();
  } else if (a.state === 'failed') {
    ctx.fillStyle = ROSE;
    ctx.beginPath(); ctx.arc(x, y, size * 0.8, 0, Math.PI * 2); ctx.fill();
  } else if (a.state === 'done') {
    ctx.strokeStyle = DONE; ctx.lineWidth = Math.max(1.5, size * 0.35); ctx.lineCap = 'round'; ctx.lineJoin = 'round';
    ctx.beginPath(); ctx.moveTo(x - size * 0.8, y); ctx.lineTo(x - size * 0.2, y + size * 0.6); ctx.lineTo(x + size, y - size * 0.7);
    ctx.stroke();
  } else {
    const dx = Math.sin(t * 1.3 + seed * 20) * size * 0.5, dy = Math.cos(t * 1.7 + seed * 13) * size * 0.35;
    ctx.fillStyle = rgba(accent, 0.25);
    ctx.beginPath(); ctx.arc(x + dx, y + dy, size * 1.5, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = rgba(accent, 0.95);
    ctx.beginPath(); ctx.arc(x + dx, y + dy, size * 0.7, 0, Math.PI * 2); ctx.fill();
  }
  ctx.restore();
  return { id: a.id, x, y, r: Math.max(18, size * 2.2) };
}

// Somebody asleep: two small z's rise from (x, y) and fade. For the agents in env.idle. size = the letters' height in px.
export function drawZzz(ctx, x, y, size, t, seed = 0) {
  ctx.save(); ctx.textAlign = 'left'; ctx.textBaseline = 'alphabetic'; ctx.fillStyle = '#D9E0F2';
  for (let i = 0; i < 2; i++) {
    const k = (((t / 4.6 + seed * 3 + i * 0.5) % 1) + 1) % 1;
    ctx.globalAlpha = 0.62 * Math.sin(Math.PI * k); ctx.font = `800 ${(size * (0.62 + 0.5 * k)).toFixed(1)}px system-ui, -apple-system, "Segoe UI", sans-serif`;
    ctx.fillText('z', x + size * (0.25 * Math.sin(k * 5) + 0.8 * k), y - size * 1.9 * k);
  }
  ctx.restore();
}

export class Stage {
  constructor(canvas) {
    this.canvas = canvas;
    this.ctx = canvas.getContext('2d', { alpha: false });
    this.world = null; this.state = null; this.key = ''; this.id = ''; this.loaded = new Map();
    this.failedAt = 0; this.failures = 0; this.error = ''; this.quality = 1;
  }
  // loads a world; resolves to it, or to null when another world was asked for in the meantime
  async use(id, url) {
    if (this.id === id && this.world) return this.world;
    this.id = id;
    let w = this.loaded.get(url);
    if (!w) {
      w = (await import(url)).default;
      if (!w || typeof w.frame !== 'function' || typeof w.init !== 'function') throw new Error(`${id} is not a world`);
      if (w.load) await w.load();
      this.loaded.set(url, w);
    }
    if (this.id !== id) return null;
    this.world = w; this.state = null; this.key = ''; this.error = ''; this.failedAt = 0; this.failures = 0;
    return w;
  }
  frame(env) {
    const w = this.world;
    if (!w) return false;
    // the sharpness of the picture: the screen's own pixels, at most twice the world's size, less on a slow computer
    const dpr = clamp(env.scale || globalThis.devicePixelRatio || 1, 0.5, 2) * this.quality;
    const pw = Math.max(1, Math.round(env.w * dpr)), ph = Math.max(1, Math.round(env.h * dpr));
    if (this.canvas.width !== pw || this.canvas.height !== ph) { this.canvas.width = pw; this.canvas.height = ph; }
    const key = `${env.w}x${env.h}/${env.layout}/${Math.round(env.x0)}-${Math.round(env.x1)}-${Math.round(env.y0 || 0)}/`
      + machinesOf(env).map(m => m.id + m.label).join('|');
    const ctx = this.ctx;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.globalAlpha = 1; ctx.globalCompositeOperation = 'source-over'; ctx.filter = 'none';
    ctx.shadowBlur = 0; ctx.shadowColor = 'transparent'; ctx.lineCap = 'butt'; ctx.lineJoin = 'miter'; ctx.setLineDash([]);
    ctx.textAlign = 'left'; ctx.textBaseline = 'alphabetic';
    // One bad frame must never stop the screen: start the world afresh a second later, and say so in the console once. The
    // page reads `failures` and takes another world when it keeps happening.
    if (this.failedAt && env.t - this.failedAt < 1) return false;
    ctx.save();
    try {
      if (this.key !== key || !this.state) { this.key = key; this.state = w.init(env); }
      w.frame(ctx, this.state, env);
      if (this.failures && env.t - this.failedAt > 10) this.failures = 0;
    } catch (e) {
      const msg = String((e && e.stack) || e);
      if (msg !== this.error) console.error(`world ${this.id}:`, e);
      this.error = msg; this.failedAt = env.t; this.failures++; this.state = null; this.key = '';
      // half a picture could still show somebody waiting who is not: wipe it, and with it whatever the world left set
      this.canvas.width = pw;
      return false;
    }
    ctx.restore();
    return true;
  }
  spots() { return (this.state && this.state.spots) || []; }
  signs() { return (this.state && this.state.signs) || []; }
  // a world somebody wrote may hand in anything: only whole boxes count
  free() { const l = this.state && this.state.free; return Array.isArray(l) ? l.filter(b => Array.isArray(b) && b.length === 4 && b.every(Number.isFinite)) : []; }
}

export function makeCanvas(w, h) {
  const c = document.createElement('canvas');
  c.width = Math.max(1, Math.round(w)); c.height = Math.max(1, Math.round(h));
  return c;
}

// ---------- the little helpers' art, shared by every world ----------
// One 8 x 8 pixel bot per maker, two frames (0 arms down, 1 an arm up), and the 7-unit status badge.
export const BOT_COLOR = { claude: [255, 138, 76], codex: [244, 244, 245], muse: [180, 140, 255], gemini: [96, 165, 250],
  grok: [156, 163, 175], other: [94, 234, 212] };
const BOT_HEAD = { claude: ['X.XXXX.X', '.XXXXXX.'], codex: ['..XXXX..', '.XXXXXX.'], muse: ['X..XX..X', '.XXXXXX.'],
  gemini: ['a.XXXX.a', '.XXXXXX.'], grok: ['..XXXX..', '.XXXXXX.'], other: ['...aa...', '.XXXXXX.'] };
const botCache = new Map();
export function botRows(provider, frame) {
  const p = BOT_HEAD[provider] ? provider : 'other';
  const eyes = p === 'codex' ? '.XooooX.' : '.XoXXoX.';
  const torso = frame % 2 === 0 ? ['.XXXXXX.', 'XXXXXXXX', 'X.XXXX.X', '..X..X..'] : ['.XXXXXX.', 'XXXXXXX.', '..XXXX.X', '.X....X.'];
  return [BOT_HEAD[p][0], BOT_HEAD[p][1], eyes, '.XXXXXX.', ...torso];
}
// draws the bot with its top left at (x, y), each pixel `px` CSS px; tint replaces the body colour (rose when failed)
export function drawBot(ctx, provider, frame, x, y, px, tint) {
  const p = BOT_COLOR[provider] ? provider : 'other';
  const base = tint || BOT_COLOR[p];
  const key = `${p}/${frame % 2}/${base.join(',')}`;
  let img = botCache.get(key);
  if (!img) {
    img = makeCanvas(8, 8);
    const c = img.getContext('2d');
    botRows(p, frame).forEach((row, ry) => [...row].forEach((ch, rx) => {
      if (ch === '.') return;
      const col = ch === 'o' ? [13, 15, 26] : ch === 'a' ? base.map(v => (v + 255) / 2) : base;
      c.fillStyle = rgba(col); c.fillRect(rx, ry, 1, 1);
    }));
    if (botCache.size > 64) botCache.clear();
    botCache.set(key, img);
  }
  const smooth = ctx.imageSmoothingEnabled;
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(img, x, y, 8 * px, 8 * px);
  ctx.imageSmoothingEnabled = smooth;
}
// the status badge: a dark-rimmed disc with "!" (needs, amber), a check (done, green), an x (failed, rose) or two bars
// (working, `color`). (x, y) is its centre, r its radius.
export function drawBadge(ctx, state, x, y, r, color = [125, 211, 252]) {
  const fill = state === 'needs' ? AMBER : state === 'done' ? DONE : state === 'failed' ? ROSE : rgba(color);
  const ink = 'rgb(3, 5, 8)', u = r / 3.5;
  ctx.save();
  ctx.fillStyle = ink; ctx.beginPath(); ctx.arc(x, y, r, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = fill; ctx.beginPath(); ctx.arc(x, y, Math.max(0.1, r - 0.6 * u), 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = ink; ctx.strokeStyle = ink; ctx.lineWidth = 1.1 * u; ctx.lineCap = 'round';
  const X = v => x + (v - 3.5) * u, Y = v => y + (v - 3.5) * u;
  if (state === 'needs') {
    ctx.fillRect(X(3), Y(1.4), 1.1 * u, 2.6 * u);
    ctx.beginPath(); ctx.arc(X(3.55), Y(5.25), 0.55 * u, 0, Math.PI * 2); ctx.fill();
  } else if (state === 'done') {
    ctx.beginPath(); ctx.moveTo(X(1.6), Y(3.5)); ctx.lineTo(X(2.9), Y(4.8)); ctx.lineTo(X(5.4), Y(2)); ctx.stroke();
  } else if (state === 'failed') {
    ctx.beginPath(); ctx.moveTo(X(2), Y(2)); ctx.lineTo(X(5), Y(5)); ctx.moveTo(X(2), Y(5)); ctx.lineTo(X(5), Y(2)); ctx.stroke();
  } else {
    ctx.fillRect(X(2), Y(2.3), u, 2.4 * u); ctx.fillRect(X(4), Y(2.3), u, 2.4 * u);
  }
  ctx.restore();
}
// the bot standing at (x, feetY) with its badge over its head, by state: working bots bob and swap frames, a needs bot
// waves under a pulsing badge, a failed bot is rose and still, a done bot raises its arms. px = one bot pixel in CSS px.
export function drawAgent(ctx, a, x, feetY, px, t, machine = a.color || [125, 211, 252]) {
  const seed = hash(a.id);
  const failed = a.state === 'failed';
  const frame = failed ? 0 : a.state === 'done' ? 1 : Math.floor(t * (a.state === 'needs' ? 3 : 2) + seed * 7) % 2;
  const bob = a.state === 'working' ? Math.abs(Math.sin(t * 4 + seed * 9)) * px * 0.8 : 0;
  const top = feetY - 8 * px - bob;
  if (a.state === 'needs') {
    const p = needsPulse(t, seed);
    const g = ctx.createRadialGradient(x, top + 4 * px, 0, x, top + 4 * px, 9 * px);
    g.addColorStop(0, `rgba(255, 176, 32, ${0.12 + 0.3 * p})`); g.addColorStop(1, 'rgba(255, 176, 32, 0)');
    ctx.fillStyle = g; ctx.fillRect(x - 9 * px, top - 5 * px, 18 * px, 18 * px);
  }
  drawBot(ctx, a.provider, frame, x - 4 * px, top, px, failed ? [251, 113, 133] : null);
  const br = px * 2.6 * (a.state === 'needs' ? 1 + 0.25 * needsPulse(t, seed) : 1);
  drawBadge(ctx, a.state, x + 3.5 * px, top - br * 0.6, br, machine);
  return { id: a.id, x, y: feetY - 4 * px, r: Math.max(20, 7 * px) };         // steady, whatever its body does: the name hangs there
}

// The sun, from the clock alone (no location is asked for): mid-latitude north, or south when the time zone says so.
const SOUTH = /^(Australia|Antarctica)\/|Auckland|Johannesburg|Harare|Maputo|Sao_Paulo|Montevideo|Buenos_Aires|Argentina|Santiago|Asuncion|La_Paz|Lima/;
export function sunAt(date, tz = '') {
  const lat = (SOUTH.test(tz) ? -33 : 40) * Math.PI / 180;
  const y0 = new Date(date.getFullYear(), 0, 1), day = (date - y0) / 864e5;
  const std = Math.max(y0.getTimezoneOffset(), new Date(date.getFullYear(), 6, 1).getTimezoneOffset());
  const dst = (std - date.getTimezoneOffset()) / 60;
  const hour = date.getHours() + date.getMinutes() / 60 - dst;
  const dec = -23.44 * Math.PI / 180 * Math.cos(2 * Math.PI * (day + 10) / 365.24);
  const ha = (hour - 12) * Math.PI / 12;
  const height = Math.asin(Math.sin(lat) * Math.sin(dec) + Math.cos(lat) * Math.cos(dec) * Math.cos(ha)) * 180 / Math.PI;
  return sunFrom(height);
}
export function sunFrom(height) {
  return { height, day: clamp((height + 5) / 11), glow: clamp(1 - Math.abs(height - 0.5) / 8) };
}
