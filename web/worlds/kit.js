// What the worlds share: colours, places, gliding, glows, marks and stars. Not a world.
import { AMBER, DONE, ROSE, BOT_COLOR, needsPulse, hash, rng, clamp, rgba, drawBadge } from '../engine.js';

export const SANS = 'system-ui, -apple-system, "Segoe UI", sans-serif';
export const MONO = 'ui-monospace, "SF Mono", Menlo, Consolas, "DejaVu Sans Mono", monospace';
export const ROSE_RGB = [251, 113, 133];

// ---- colours: always [r, g, b] ----

// the colour of an agent's maker
export const makerColor = a => BOT_COLOR[a.provider] || BOT_COLOR.other;
export const mixc = (a, b, k) => [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
export const scalec = (a, k) => [a[0] * k, a[1] * k, a[2] * k];
export const grey = (c, k = 0.8) => { const l = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]; return mixc(c, [l, l, l], k); };

// ---- who stands where ----

// those that need you first, then the others in their order
export function ordered(agents, most = Infinity) {
  const a = agents.slice(0, most);
  return [...a.filter(x => x.state === 'needs'), ...a.filter(x => x.state !== 'needs')];
}
export const spot = (a, x, y, r) => ({ id: a.id, x, y, r: Math.max(18, r) });
// one of three looks for an agent, always the same one
export const variantOf = (id, shift = 0) => Math.floor(hash(id + '/v' + shift) * 3);

// Places agents on `rows` rows between lo and hi: those that need you gather in the left third, the others spread over the
// rest (a done one at the far end when doneAtEnd). Returns a Map id -> { x, row }.
export function placeAgents(agents, { lo, hi, rows, doneAtEnd = false }) {
  const out = new Map(), span = hi - lo;
  const need = agents.filter(a => a.state === 'needs');
  let rest = agents.filter(a => a.state !== 'needs');
  if (doneAtEnd) rest = [...rest.filter(a => a.state !== 'done'), ...rest.filter(a => a.state === 'done')];
  const put = (list, x0, w) => {
    const cols = Math.max(1, Math.ceil(list.length / rows));
    list.forEach((a, i) => {
      const row = i % rows, stagger = rows > 1 ? (row - (rows - 1) / 2) * 0.22 : 0;
      out.set(a.id, { x: x0 + (Math.floor(i / rows) + 0.5 + stagger) / cols * w, row });
    });
  };
  const needW = need.length ? span * 0.3 : 0, gap = need.length ? span * 0.04 : 0;
  put(need, lo, needW);
  put(rest, lo + needW + gap, span - needW - gap);
  return out;
}

// ---- movement ----

export const toward = (v, target, dt, rate) => v + (target - v) * Math.min(1, dt * rate);
export const wrapPos = (v, m) => ((v % m) + m) % m;

// eases an agent toward (x, y) and remembers where it is in `places`; with `snap`, or the first time, it is there at once
export function glide(places, id, x, y, dt, snap, rate = 3.2) {
  let p = places.get(id);
  if (!p) { p = { x, y }; places.set(id, p); return p; }
  if (snap) { p.x = x; p.y = y; return p; }
  p.x = toward(p.x, x, dt, rate); p.y = toward(p.y, y, dt, rate);
  return p;
}
// drops what is remembered about agents that left
export function forget(places, agents) {
  const ids = new Set(agents.map(a => a.id));
  for (const id of [...places.keys()]) if (!ids.has(id)) places.delete(id);
}

// when each agent last changed state (s.tr: id -> { state, t0, born, age, life, first })
export function track(s, env) {
  if (!s.tr) s.tr = new Map();
  for (const a of env.agents) {
    let r = s.tr.get(a.id);
    if (!r) { r = { state: a.state, t0: env.t, born: env.t, first: env.t < 1.2 }; s.tr.set(a.id, r); }
    else if (r.state !== a.state) { r.state = a.state; r.t0 = env.t; r.first = false; }
    r.age = env.t - r.t0; r.life = env.t - r.born;
  }
  forget(s.tr, env.agents);
  return s.tr;
}

// ---- shapes and text ----

export function roundRect(ctx, x, y, w, h, r) {
  r = Math.max(0, Math.min(r, w / 2, h / 2));
  ctx.beginPath();
  ctx.moveTo(x + r, y); ctx.lineTo(x + w - r, y); ctx.arcTo(x + w, y, x + w, y + r, r);
  ctx.lineTo(x + w, y + h - r); ctx.arcTo(x + w, y + h, x + w - r, y + h, r);
  ctx.lineTo(x + r, y + h); ctx.arcTo(x, y + h, x, y + h - r, r);
  ctx.lineTo(x, y + r); ctx.arcTo(x, y, x + r, y, r);
  ctx.closePath();
}

const fits = new Map();
// text cut to maxW with an ellipsis (set ctx.font first); remembered, because measuring is not free
export function fit(ctx, text, maxW) {
  text = String(text == null ? '' : text);
  const key = ctx.font + '|' + maxW.toFixed(0) + '|' + text;
  const hit = fits.get(key);
  if (hit !== undefined) return hit;
  let out = text;
  if (ctx.measureText(text).width > maxW) {
    let lo = 0, hi = text.length;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (ctx.measureText(text.slice(0, mid) + '…').width <= maxW) lo = mid; else hi = mid - 1;
    }
    out = text.slice(0, lo) + '…';
  }
  if (fits.size > 600) fits.clear();
  fits.set(key, out);
  return out;
}

// ---- light ----

// a soft round glow, drawn once per colour: drawGlow(ctx, glowSprite(env, cache, color), x, y, radius, alpha)
export function glowSprite(env, cache, color, stop = 0.35) {
  const key = color.join(',') + '/' + stop;
  let c = cache.get(key);
  if (!c) {
    const S = 96;
    c = env.makeCanvas(S, S);
    const g = c.getContext('2d'), gr = g.createRadialGradient(S / 2, S / 2, 0, S / 2, S / 2, S / 2);
    gr.addColorStop(0, rgba(color, 1)); gr.addColorStop(stop, rgba(color, 0.4)); gr.addColorStop(1, rgba(color, 0));
    g.fillStyle = gr; g.fillRect(0, 0, S, S);
    cache.set(key, c);
  }
  return c;
}
export function drawGlow(ctx, sprite, x, y, r, alpha = 1) {
  if (alpha <= 0.004) return;
  ctx.globalAlpha = clamp(alpha);
  ctx.drawImage(sprite, x - r, y - r, r * 2, r * 2);
  ctx.globalAlpha = 1;
}
// the same without a sprite, for a glow that changes its colour or is drawn once
export function glow(ctx, x, y, r, c, a) {
  if (a <= 0.003 || r < 1) return;
  const g = ctx.createRadialGradient(x, y, 0, x, y, r);
  g.addColorStop(0, rgba(c, a)); g.addColorStop(1, rgba(c, 0));
  ctx.fillStyle = g; ctx.fillRect(x - r, y - r, r * 2, r * 2);
}
// darker while nobody works
export function dim(ctx, env) {
  if (env.rest > 0.01) { ctx.fillStyle = rgba([0, 0, 0], 0.28 * env.rest); ctx.fillRect(0, 0, env.w, env.h); }
}

export function stars(g, rand, w, h, n, alpha = 0.6) {
  for (let i = 0; i < n; i++) {
    const a = (0.25 + rand() * 0.75) * alpha, r = Math.max(0.7, h / 1000) * (0.6 + rand() * 1.1);
    g.fillStyle = rgba([226, 232, 240], a);
    g.fillRect(rand() * w, rand() * h, r, r);
  }
}
// stars in groups that twinkle at their own pace; draw them with drawStars
export function starGroups(env, w, ymax, count, seed, color = [199, 210, 254], groups = 6) {
  const rand = rng(seed), out = [], size = Math.max(1, env.h / 700);
  for (let k = 0; k < groups; k++) {
    const c = env.makeCanvas(w, Math.max(1, Math.round(ymax))), g = c.getContext('2d');
    for (let i = k; i < count; i += groups) {
      const a = 0.2 + rand() * 0.75, r = size * (0.7 + rand() * 1.1);
      g.fillStyle = rgba(color, a);
      g.fillRect(Math.floor(rand() * w), Math.floor(rand() * ymax), r, r);
    }
    out.push({ c, half: 0.9 + rand() * 2.4, phase: rand() * 6 });
  }
  return out;
}
export function drawStars(ctx, groups, t, rest = 0) {
  for (const st of groups) {
    ctx.globalAlpha = 0.2 + 0.8 * (0.5 + 0.5 * Math.sin((t + st.phase) * Math.PI / st.half / (1 + rest)));
    ctx.drawImage(st.c, 0, 0);
  }
  ctx.globalAlpha = 1;
}

// ---- marks: amber only ever means "an agent needs you" ----

// the amber glow and "!" of one that waits, the green check, the rose x; nothing while it works
export function stateMark(ctx, a, x, y, r, t) {
  if (a.state === 'working') return;
  let size = r;
  if (a.state === 'needs') {
    const p = needsPulse(t, hash(a.id));
    glow(ctx, x, y, r * 3.2, [255, 176, 32], 0.2 + 0.38 * p);
    size = r * (1 + 0.25 * p);
  }
  drawBadge(ctx, a.state, x, y, size);
}
// a pulsing amber "!" on a disc
export function needsMark(ctx, x, y, r, t, seed) {
  const p = needsPulse(t, seed), size = r * (1 + 0.2 * p);
  ctx.fillStyle = `rgba(255, 176, 32, ${0.15 + 0.3 * p})`;
  ctx.beginPath(); ctx.arc(x, y, r * (1.5 + 0.6 * p), 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = AMBER; ctx.beginPath(); ctx.arc(x, y, size, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = '#05060A';
  ctx.fillRect(x - size * 0.14, y - size * 0.6, size * 0.28, size * 0.7);
  ctx.beginPath(); ctx.arc(x, y + size * 0.52, size * 0.17, 0, Math.PI * 2); ctx.fill();
}
// the amber border of a waiting thing: steady, with the three-beat pulse on top
export function amberRing(ctx, x, y, w, h, r, p, lw) {
  ctx.strokeStyle = `rgba(255, 176, 32, ${0.55 + 0.45 * p})`; ctx.lineWidth = lw * (1 + 0.5 * p);
  roundRect(ctx, x, y, w, h, r); ctx.stroke();
}
// a round stamp: green check or rose x
export function stamp(ctx, check, x, y, r) {
  ctx.fillStyle = check ? DONE : ROSE;
  ctx.beginPath(); ctx.arc(x, y, r, 0, Math.PI * 2); ctx.fill();
  ctx.strokeStyle = '#0B1410'; ctx.lineWidth = Math.max(1.2, r * 0.3); ctx.lineCap = 'round'; ctx.lineJoin = 'round';
  ctx.beginPath();
  if (check) { ctx.moveTo(x - r * 0.45, y + r * 0.05); ctx.lineTo(x - r * 0.1, y + r * 0.4); ctx.lineTo(x + r * 0.5, y - r * 0.4); }
  else { ctx.moveTo(x - r * 0.4, y - r * 0.4); ctx.lineTo(x + r * 0.4, y + r * 0.4); ctx.moveTo(x + r * 0.4, y - r * 0.4); ctx.lineTo(x - r * 0.4, y + r * 0.4); }
  ctx.stroke();
}
// a rose x without a disc
export function drawCross(ctx, x, y, s, color) {
  ctx.save();
  ctx.strokeStyle = color; ctx.lineWidth = Math.max(1.5, s * 0.28); ctx.lineCap = 'round';
  ctx.beginPath(); ctx.moveTo(x - s * 0.45, y - s * 0.45); ctx.lineTo(x + s * 0.45, y + s * 0.45);
  ctx.moveTo(x + s * 0.45, y - s * 0.45); ctx.lineTo(x - s * 0.45, y + s * 0.45); ctx.stroke();
  ctx.restore();
}

// ---- pixel art and music ----

// small pictures drawn once: get(key, w, h, draw)
export function sprites(env) {
  const m = new Map();
  return (key, w, h, draw) => {
    let c = m.get(key);
    if (!c) { c = env.makeCanvas(w, h); draw(c.getContext('2d')); m.set(key, c); }
    return c;
  };
}
export function drawSprite(ctx, img, x, y, w, h) {
  const smooth = ctx.imageSmoothingEnabled;
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(img, x, y, w, h);
  ctx.imageSmoothingEnabled = smooth;
}
// the 16 bands as n bars, 0..1; a quiet floor of `idle` keeps the scene alive without music
export function bars(env, n, idle = 0.06) {
  const b = env.audio.bands, out = new Array(n);
  for (let i = 0; i < n; i++) {
    const a = Math.floor(i * 16 / n), z = Math.max(a + 1, Math.floor((i + 1) * 16 / n));
    let s = 0;
    for (let k = a; k < z; k++) s += b[k] || 0;
    out[i] = clamp(Math.max(idle, s / (z - a)));
  }
  return out;
}
