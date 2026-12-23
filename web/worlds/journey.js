// The shared engine of the village (quest.js) and the space station (space.js): one engine, two skins.
// Home is the gate (airlock) and the village (station), with one hall per computer and a building for every agent; a
// working agent goes on a quest to the place of what it is doing (the road leads out past the camp, library, forge, arena,
// watchtower, shrine and tavern); a done one comes home with a chest; a failed one is home, still, with a rose x; one that
// needs you waits at the gate with the amber scroll; one with nothing to do strolls near its house. Each skin supplies the
// art; this file lays the scene out for the screen (wide, tall, strip), moves the characters and draws the frame.
// Pixel art: everything is drawn at "art pixels" and shown with nearest-neighbour scaling.
import { needsPulse, hash, rng, clamp, machinesOf, countOf, BOT_COLOR } from '../engine.js';

// ---------- colours: ints 0xRRGGBB everywhere in the art ----------
const cssMemo = new Map();
export function css(c) {
  let s = cssMemo.get(c);
  if (!s) { s = '#' + (c & 0xFFFFFF).toString(16).padStart(6, '0'); cssMemo.set(c, s); }
  return s;
}
const by = v => Math.max(0, Math.min(255, Math.round(v)));
export const rgbi = (r, g, b) => (by(r) << 16) | (by(g) << 8) | by(b);
export const sc = (c, k) => rgbi(((c >> 16) & 255) * k, ((c >> 8) & 255) * k, (c & 255) * k);
export const mixc = (a, b, k) => rgbi(((a >> 16) & 255) * (1 - k) + ((b >> 16) & 255) * k, ((a >> 8) & 255) * (1 - k) + ((b >> 8) & 255) * k, (a & 255) * (1 - k) + (b & 255) * k);
export const arr2i = a => rgbi(a[0], a[1], a[2]);
export const fnv = s => { let h = 0x811C9DC5; for (const ch of String(s)) { h ^= ch.charCodeAt(0) & 255; h = Math.imul(h, 0x01000193); } return h >>> 0; };
export const KINDS = ['other', 'read', 'edit', 'run', 'web', 'think', 'talk'];
// a hall's colour is its computer's (never near amber)
export const hallColor = m => arr2i(m.color);

// ---------- the pixel canvas ----------
const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
export class Px {
  constructor(env, w, h) {
    this.w = Math.max(1, Math.round(w)); this.h = Math.max(1, Math.round(h));
    this.cv = env.makeCanvas(this.w, this.h); this.g = this.cv.getContext('2d');
    this.ox = 0; this.oy = 0;
  }
  rect(x, y, w, h, c, a = 1) {
    if (w <= 0 || h <= 0) return;
    const g = this.g;
    if (a !== 1) g.globalAlpha = a;
    g.fillStyle = css(c); g.fillRect(Math.round(x + this.ox), Math.round(y + this.oy), Math.round(w), Math.round(h));
    if (a !== 1) g.globalAlpha = 1;
  }
  put(x, y, c, a = 1) { this.rect(x, y, 1, 1, c, a); }
  erase(x, y) { this.g.clearRect(Math.round(x + this.ox), Math.round(y + this.oy), 1, 1); }
  hline(x, y, len, c, a = 1) { this.rect(x, y, len, 1, c, a); }
  vline(x, y, len, c, a = 1) { this.rect(x, y, 1, len, c, a); }
  // a filled pixel disc (squash < 1 makes it an ellipse)
  disc(cx, cy, r, c, a = 1, squash = 1) {
    const ry = r * squash;
    for (let y = Math.floor(cy - ry); y <= Math.ceil(cy + ry); y++) {
      const dy = (y + 0.5 - cy) / ry;
      if (dy * dy > 1) continue;
      const dx = r * Math.sqrt(1 - dy * dy);
      const x0 = Math.round(cx - dx), x1 = Math.round(cx + dx);
      if (x1 > x0) this.rect(x0, y, x1 - x0, 1, c, a);
    }
  }
  // a soft light in four steps
  glow(cx, cy, r, c, a, squash = 1) {
    for (const f of [0.646, 0.388, 0.209, 0.065]) this.disc(cx, cy, r * f, c, a / 4 * 1.15, squash);
  }
  ditherGradient(x, y, w, h, a, b, steps = 6) {
    for (let yy = 0; yy < h; yy++) {
      const f = h > 1 ? yy / (h - 1) : 0, band = f * steps, lo = Math.floor(band), frac = band - lo;
      let runC = -1, runX = 0;
      for (let xx = 0; xx <= w; xx++) {
        let col = -2;
        if (xx < w) {
          const th = (BAYER[(yy % 4) * 4 + (xx + x) % 4] + 0.5) / 16;
          col = mixc(a, b, Math.min(steps, lo + (frac > th ? 1 : 0)) / steps);
        }
        if (col !== runC) { if (runC >= 0) this.rect(x + runX, y + yy, xx - runX, 1, runC); runC = col; runX = xx; }
      }
    }
  }
  outline(c, a = 1) {
    let d;
    try { d = this.g.getImageData(0, 0, this.w, this.h).data; } catch (e) { return; }
    const al = (x, y) => (x < 0 || y < 0 || x >= this.w || y >= this.h) ? 0 : d[(y * this.w + x) * 4 + 3];
    const marks = [];
    for (let y = 0; y < this.h; y++) for (let x = 0; x < this.w; x++) {
      if (al(x, y) < 60 && (al(x - 1, y) > 100 || al(x + 1, y) > 100 || al(x, y - 1) > 100 || al(x, y + 1) > 100)) marks.push(x, y);
    }
    const o = [this.ox, this.oy]; this.ox = 0; this.oy = 0;
    for (let i = 0; i < marks.length; i += 2) this.put(marks[i], marks[i + 1], c, a);
    this.ox = o[0]; this.oy = o[1];
  }
  // rows of characters, one per pixel; `.` or space = nothing
  pattern(rows, x, y, pal, flip = false) {
    rows.forEach((row, ry) => { const n = row.length; for (let rx = 0; rx < n; rx++) { const ch = row[rx]; if (ch === '.' || ch === ' ' || pal[ch] === undefined) continue; this.put(x + (flip ? n - 1 - rx : rx), y + ry, pal[ch]); } });
  }
  blit(src, x, y, a = 1) {
    const g = this.g; if (a !== 1) g.globalAlpha = a;
    g.drawImage(src.cv || src, Math.round(x + this.ox), Math.round(y + this.oy)); if (a !== 1) g.globalAlpha = 1;
  }
}

// day, dusk, night
export function tint(phase) {
  const c = day => phase === 'day' ? day : phase === 'dusk' ? mixc(sc(day, 0.78), 0x6B3F5E, 0.22) : mixc(sc(day, 0.44), 0x16224C, 0.30);
  return { phase, c, lit: phase !== 'day' };
}
export const WINDOW = 0xF4E3B0;   // pale cream: warm light that never reads as the amber

// ---------- shared marks ----------
const GLYPH = {
  read: ['.........', '##.....##', '#.##.##.#', '#..#.#..#', '#.##.##.#', '#..#.#..#', '#..#.#..#', '####.####', '...###...'],
  edit: ['......##.', '.....#..#', '....#..#.', '...#..#..', '..#..#...', '.#..#....', '.##.#....', '####.....', '.........'],
  run: ['.........', '#........', '.#.......', '..#......', '.#.......', '#...####.', '.........', '.........', '.........'],
  web: ['..#####..', '.#..#..#.', '#..#.#..#', '#########', '#..#.#..#', '#########', '#..#.#..#', '.#..#..#.', '..#####..'],
  think: ['.........', '.........', '.........', '.........', '##.##.##.', '##.##.##.', '.........', '.........', '.........'],
  talk: ['..#####..', '.#.....#.', '#.......#', '#.......#', '#.......#', '.#.....#.', '..###.#..', '....##...', '.....#...'],
  other: ['....#....', '....#....', '...###...', '#########', '.#######.', '..#####..', '..##.##..', '.##...##.', '.#.....#.'],
};
export function flagCanvas(env, kind, pennant, edge) {
  const p = new Px(env, 14, 14);
  p.rect(1, 0, 13, 12, edge); p.rect(2, 1, 11, 10, pennant);
  p.pattern(GLYPH[kind] || GLYPH.other, 3, 1, { '#': 0xFFFFFF });
  p.vline(1, 12, 2, edge);
  return p.cv;
}
export function badgeCanvas(env, ok) {
  const p = new Px(env, 14, 14), col = ok ? 0x34D399 : 0xFB7185;
  p.disc(7, 7, 6.6, 0x0B0F14); p.disc(7, 7, 5.6, col);
  if (ok) p.pattern(['........', '.......#', '......##', '#....##.', '##..##..', '.####...', '..##....'], 3, 3, { '#': 0x0B0F14 });
  else p.pattern(['#.....#', '##...##', '.##.##.', '..###..', '.##.##.', '##...##', '#.....#'], 3, 3, { '#': 0x0B0F14 });
  return p.cv;
}
export function sparkCanvas(env, c) {
  const p = new Px(env, 6, 6);
  p.glow(3, 3, 3, c, 0.6); p.rect(2, 2, 2, 2, c);
  p.put(2, 1, c, 0.6); p.put(2, 4, c, 0.6); p.put(1, 2, c, 0.6); p.put(4, 2, c, 0.6);
  return p.cv;
}

// a soft round light for additive drawing (cached per colour and radius)
const glowCache = new Map();
export function glowSprite(env, col, r) {
  r = Math.max(4, Math.round(r / 4) * 4);
  const key = col * 1000 + r;
  let c = glowCache.get(key);
  if (!c) {
    if (glowCache.size > 120) glowCache.clear();
    c = env.makeCanvas(r * 2, r * 2);
    const g = c.getContext('2d'), gr = g.createRadialGradient(r, r, 0, r, r, r);
    const R = (col >> 16) & 255, G = (col >> 8) & 255, B = col & 255;
    gr.addColorStop(0, `rgba(${R}, ${G}, ${B}, 1)`); gr.addColorStop(0.35, `rgba(${R}, ${G}, ${B}, 0.45)`); gr.addColorStop(1, `rgba(${R}, ${G}, ${B}, 0)`);
    g.fillStyle = gr; g.fillRect(0, 0, r * 2, r * 2);
    glowCache.set(key, c);
  }
  return c;
}

// ---------- the plan: where everything stands, for each screen shape ----------
const PLACE_ORDER = KINDS;
export function makePlan(env, skin) {
  const { w, h, layout } = env;
  const strip = layout === 'strip', tall = layout === 'tall';
  // the biggest whole-number scale at which the village and the road still fit between the panels
  const fit = (n, d) => Math.max(1, Math.floor(n / d));
  const u = strip ? Math.min(fit(w, 880), fit(h, 62)) : tall ? Math.min(fit(w, 300), fit(h, 560)) : Math.min(fit(env.x1 - env.x0, 520), fit(h, 318));
  const su = strip && h / u < 90 ? u : u + 1;
  const W = Math.ceil(w / u), H = Math.ceil(h / u), X0 = env.x0 / u, X1 = env.x1 / u;
  const pw = skin.placeW;
  const P = { layout, u, su, W, H, kinds: {}, verts: [], placeVert: {} };
  let rows;
  if (strip) {
    P.yv = H < 90 ? H - 8 : Math.round(H * 0.74); P.hy = H < 90 ? H - 22 : Math.round(H * 0.5); P.gx = Math.round(W * 0.034);
    P.vx0 = P.gx + 46; P.vx1 = Math.round(W * 0.385);
    rows = [{ y: P.yv, x0: Math.round(W * 0.43), x1: W - 40, kinds: PLACE_ORDER, stag: 0 }];
  } else if (tall) {
    P.yv = Math.round(H * 0.355); P.hy = Math.round(H * 0.16); P.gx = Math.round(W * 0.10);
    P.vx0 = P.gx + 44; P.vx1 = Math.round(W * 0.96);
    rows = [{ y: Math.round(H * 0.54), x0: Math.round(W * 0.2), x1: Math.round(W * 0.88), kinds: PLACE_ORDER.slice(0, 4), stag: 0 },
      { y: Math.round(H * 0.77), x0: Math.round(W * 0.86), x1: Math.round(W * 0.2), kinds: PLACE_ORDER.slice(4), stag: 0, rev: true }];
  } else {
    P.yv = Math.round(H * 0.5); P.hy = Math.round(H * 0.3); P.gx = Math.round(X0 + 26);
    P.vx0 = P.gx + 46; P.vx1 = Math.round(X1 - 34);
    const low = Math.min(Math.round(H * 0.84), Math.round(env.y1 / u) - 16);
    rows = [{ y: low, x0: Math.round(X0 + 44), x1: Math.round(X1 - 6), kinds: PLACE_ORDER, stag: Math.round(H * 0.075) }];
  }
  P.verts.push({ x: P.gx, y: P.yv + 3 });
  rows.forEach((row, ri) => {
    const tot = row.kinds.reduce((a, k) => a + pw[k], 0);
    const span = Math.abs(row.x1 - row.x0), dir = row.x1 >= row.x0 ? 1 : -1;
    const gap = (span - tot) / Math.max(1, row.kinds.length - 1);
    let cur = 0;
    if (ri === 0 && !strip) P.verts.push({ x: P.gx, y: row.y + 3 });
    if (ri === 1) { const prev = P.verts[P.verts.length - 1]; const rx = Math.round(W * 0.93); P.verts.push({ x: rx, y: prev.y }); P.verts.push({ x: rx, y: row.y + 3 }); }
    row.kinds.forEach((k, i) => {
      const cx = row.x0 + dir * (cur + pw[k] / 2 + gap * i);
      cur += pw[k];
      const base = row.y - (row.stag && i % 2 ? row.stag : 0);
      P.kinds[k] = { x: Math.round(cx), y: base, qi: P.verts.length };
      P.verts.push({ x: Math.round(cx), y: base + 3 });
    });
  });
  P.yp = rows[0].y;
  // the road's door: a sign and the characters' spot at the gate
  // those who wait stand in line along the street, the one who has waited longest first; a second line stands in the gaps
  const apart = 15 * su / u, line = Math.max(3, Math.min(12, Math.floor((P.vx1 - P.gx - 30) * (tall ? 0.8 : 0.5) / apart)));
  P.waitSlot = k => { const row = Math.floor(k / line); return { x: P.gx + 30 + (k % line + (row % 2) / 2) * apart, y: P.yv + 3 + row * 7 }; };
  return P;
}

// ---------- the village: a hall per colour, every thread's building beside its hall (QuestModel.questVillage) ----------
export function layoutVillage(P, skin, items, hosts) {
  const byHost = Array.from({ length: hosts }, () => []);
  items.forEach(it => byHost[it.d].push(it));
  const adv = fp => fp * 0.62 + 2, edge = 8, hf = skin.hallFoot;
  const side = (list, par) => list.filter((_, i) => i % 2 === par).reduce((a, it) => a + adv(skin.fp[it.tier]), 0);
  const demand = byHost.map(l => Math.max(88, hf + 2 * (Math.max(side(l, 0), side(l, 1)) + edge + 6)));
  const avail = Math.max(120, P.vx1 - P.vx0 - 10 * (hosts - 1)), total = demand.reduce((a, b) => a + b, 0);
  const squeeze = Math.min(1, avail / total);
  const widths = squeeze < 1 ? demand.map(d => d * squeeze) : demand.map(d => d + (avail - total) * d / total);
  const districts = [], lots = new Map();
  let cursor = P.vx0;
  byHost.forEach((list, hi) => {
    const x0 = cursor, x1 = cursor + widths[hi], hallX = (x0 + x1) / 2;
    districts.push({ x0, x1, hallX });
    cursor = x1 + 10;
    let right = hf / 2 + 2, left = right;
    // plenty of room (one or two computers): let the houses breathe instead of huddling at the hall
    const need = Math.max(side(list, 0), side(list, 1)), room = (x1 - x0) / 2 - hf / 2 - edge;
    const air = need > 0 ? clamp(room / need, 1, 1.9) : 1;
    list.forEach((it, rank) => {
      const fp = skin.fp[it.tier], step = adv(fp) * squeeze * air;
      let x;
      if (rank % 2 === 0) { x = hallX + right + fp / 2 * squeeze; right += step; } else { x = hallX - left - fp / 2 * squeeze; left += step; }
      x = Math.min(x1 - fp / 2, Math.max(x0 + fp / 2, x));
      lots.set(it.id, { x, tier: it.tier, variant: it.variant, d: hi, back: Math.floor(rank / 2) % 2 === 1, fp, rank });
    });
  });
  return { districts, lots };
}

// ---------- the world ----------
const SPREAD = [0, -13, 13, -26, 26, -6.5, 6.5, -19.5, 19.5, -32, 32];
// where the work happens: the place of what the agent is really doing right now
const kindOf = a => (KINDS.includes(a.activity) ? a.activity : 'other');

export function makeWorld(skin) {
  return {
    strip: true,
    id: skin.id, name: skin.name, accent: skin.accent,
    init(env) {
      const plan = makePlan(env, skin);
      return { plan, u: plan.u, su: plan.su, scenes: new Map(), phase: null, actors: new Map(), art: new Map(), spots: [], fx: [],
        lastTap: 0, hop: 0, confetti: [], rand: rng(0.37), village: null, villageKey: '', puffs: [] };
    },
    frame(ctx, s, env) { frameImpl(ctx, s, env, skin); },
  };
}

function phaseOf(env, skin, s) {
  if (skin.fixedPhase) return skin.fixedPhase;
  const day = env.sun ? env.sun.day : 0, glow = env.sun ? env.sun.glow : 0, cur = s.phase;
  const dayAt = cur === 'day' ? 0.55 : 0.7, nightAt = cur === 'night' ? 0.18 : 0.1;
  if (day >= dayAt) return 'day';
  if (day > nightAt || glow > 0.4) return 'dusk';
  return 'night';
}

function art(s, key, make) {
  let v = s.art.get(key);
  if (!v) { if (s.art.size > 600) s.art.clear(); v = make(); s.art.set(key, v); }
  return v;
}

function frameImpl(ctx, s, env, skin) {
  const { u, su, plan } = s, { w, h, t } = env, dt = Math.min(0.1, env.dt || 0.05);
  const audio = env.audio, rest = env.rest || 0;
  ctx.imageSmoothingEnabled = false;
  s.phase = phaseOf(env, skin, s);
  const phase = s.phase;
  let scn = s.scenes.get(phase);
  if (!scn) { scn = skin.buildScene(env, plan, phase); s.scenes.set(phase, scn); }
  const W = plan.W * u, H = plan.H * u;
  ctx.fillStyle = css(scn.bg || 0x000000); ctx.fillRect(0, 0, w, h);
  ctx.drawImage(scn.sky.cv, 0, 0, W, H);
  skin.skyFx(ctx, s, env, phase, scn);
  ctx.drawImage(scn.fg.cv, 0, 0, W, H);

  // ---- the agents: roles, homes, targets ----
  const machines = machinesOf(env), agents = env.agents.concat(env.idle || []).slice(0, 18);
  const items = agents.map(a => ({ id: a.id, d: a.mi % machines.length, tier: clamp(a.tier | 0, 0, 4), variant: (fnv(a.id) >>> 14) % 4 }));
  const vkey = items.map(i => `${i.id}:${i.d}${i.tier}`).join('|') + plan.W + '/' + machines.length;
  if (s.villageKey !== vkey) { s.village = layoutVillage(plan, skin, items, machines.length); s.villageKey = vkey; }
  const vil = s.village;

  // lights, then the halls and buildings (back row first)
  const flick = (ph, sp = 7) => 0.78 + 0.22 * Math.sin(t * sp + ph) * Math.sin(t * 2.3 + ph * 1.7);
  const drive = 1 + 0.55 * audio.bass + 0.55 * audio.beat;
  const lit = phase !== 'day';
  ctx.globalCompositeOperation = 'lighter';
  for (const L of scn.lights) {
    if (L.night && !lit) continue;
    const a = clamp(L.a * (L.kind === 'fire' ? flick(L.ph) : L.kind === 'beat' ? 0.55 + 0.45 * Math.sin(t * 1.6 + L.ph) : 0.9) * (0.7 + 0.3 * drive) * (1 - 0.4 * rest), 0, 0.7);
    if (a < 0.02) continue;
    ctx.globalAlpha = a;
    const r = L.r * u * (L.kind === 'fire' ? 0.9 + 0.1 * flick(L.ph) : 1) * (1 + 0.18 * audio.beat);
    ctx.drawImage(glowSprite(env, L.c, r), L.x * u - r, L.y * u - r, r * 2, r * 2);
  }
  ctx.globalAlpha = 1; ctx.globalCompositeOperation = 'source-over';
  skin.fgFx(ctx, s, env, phase, scn);

  s.signs = [];
  vil.districts.forEach((d, i) => {
    const m = machines[i], away = m.status !== 'ok', c = away ? mixc(hallColor(m), 0x6B7280, 0.75) : hallColor(m);
    const img = art(s, `hall${c}${phase}`, () => skin.hall(env, c, phase));
    ctx.drawImage(img, Math.round((d.hallX - img.width / 2) * u), Math.round((plan.yv + skin.bld[0] - img.height + 1) * u), img.width * u, img.height * u);
    if (plan.layout !== 'strip') s.signs.push({ id: m.id, x: d.hallX * u, y: (plan.yv + skin.bld[0] - img.height + 1 + (skin.signDy || 0)) * u });
  });
  const lotList = items.map((it, i) => ({ it, a: agents[i], lot: vil.lots.get(it.id) })).filter(o => o.lot);
  for (const backRow of [true, false]) {
    for (const o of lotList) {
      if (o.lot.back !== backRow) continue;
      const c = hallColor(machines[o.lot.d]);
      const img = art(s, `b${o.lot.tier}${c}${o.lot.variant}${backRow}${phase}`, () => skin.building(env, o.lot.tier, c, o.lot.variant, backRow, phase));
      const base = plan.yv + skin.bld[backRow ? 1 : 0];
      ctx.drawImage(img, Math.round((o.lot.x - img.width / 2) * u), Math.round((base - img.height + 1) * u), img.width * u, img.height * u);
    }
  }
  // chimney smoke / station vapor: three puffs per hall
  const puff = art(s, 'puff', () => skin.smoke(env));
  const ps = skin.smokePeriod;
  vil.districts.forEach((d, i) => {
    for (let k = 0; k < 3; k++) {
      const f = (((t * (1 - 0.5 * rest)) / ps + i * 0.24 + k / 3) % 1 + 1) % 1;
      const x = d.hallX + skin.chimney.x, y = plan.yv + skin.bld[0] + skin.chimney.y - f * 14;
      ctx.globalAlpha = (f < 0.25 ? f / 0.25 : (1 - f) / 0.75) * (phase === 'night' ? 0.4 : 0.85) * 0.9;
      const sz = (0.6 + 0.9 * f) * 5;
      ctx.drawImage(puff, (x - sz / 2 + Math.sin(t * 0.7 + i + k) * 1.5) * u, (y - sz / 2) * u, sz * u, sz * u);
    }
  });
  ctx.globalAlpha = 1;

  // ---- who is where ----
  const draw = [];
  s.spots = [];
  const nowT = t;
  const live = new Set(agents.map(a => a.id));
  for (const id of [...s.actors.keys()]) if (!live.has(id)) s.actors.delete(id);
  const queue = agents.filter(a => a.state === 'needs').sort((a, b) => a.since - b.since || (a.id < b.id ? -1 : 1)), placeK = {};
  const beat = audio.beat, hopBase = beat > 0.15 ? beat : 0;
  agents.forEach((a, idx) => {
    const lot = vil.lots.get(a.id);
    if (!lot) return;
    const hs = hash(a.id);
    let ac = s.actors.get(a.id);
    const door = { x: lot.x + (hs - 0.5) * 6, y: plan.yv + 3 + (lot.back ? 0 : 1) };
    if (!ac) { ac = { id: a.id, x: door.x, y: door.y, zone: 'V', qi: 0, route: [], key: '', dist: 0, face: 1, born: nowT, state: a.state, since: nowT, doneAt: 0, w: 0 }; s.actors.set(a.id, ac); ac.fresh = true; }
    if (ac.state !== a.state) { ac.state = a.state; ac.since = nowT; ac.fresh = false; if (a.state === 'done') ac.doneAt = nowT; }
    let role = a.state === 'needs' ? 'wait' : a.state === 'working' ? 'quest' : a.state === 'done' ? 'loot' : a.state === 'idle' ? 'wander' : 'wounded';
    if (role === 'loot' && nowT - ac.since > skin.lootSeconds) role = 'wander';
    ac.role = role;
    let tgt, key;
    if (role === 'wait') {
      const n = queue.indexOf(a), sl = plan.waitSlot(n); tgt = { zone: 'V', x: sl.x, y: sl.y }; key = 'wait' + n;
    } else if (role === 'quest') {
      const kind = kindOf(a); ac.kind = kind;
      const k = placeK[kind] = (placeK[kind] || 0) + 1; const pl = plan.kinds[kind];
      const sp = SPREAD[(k - 1) % SPREAD.length] * 1.55, rowY = ((k - 1) % 3) * 2.5;
      tgt = { zone: 'Q', qi: pl.qi, x: pl.x + sp, y: pl.y + 3 + rowY + skin.laneDy('quest', idx) }; key = 'q' + kind + k;
    } else if (role === 'wander') {
      const bucket = Math.floor((nowT + hs * 30) / 12);
      const r = rng(hs + bucket * 0.0137);
      const d = vil.districts[lot.d];
      tgt = { zone: 'V', x: clamp(lot.x + (r() - 0.5) * 80, d.x0 + 8, d.x1 - 8), y: plan.yv + 3 + Math.floor(r() * 3) * 4 + skin.laneDy('wander', idx) };
      key = 'w' + bucket;
    } else {
      tgt = { zone: 'V', x: door.x, y: door.y + skin.laneDy(role, idx) }; key = role;
    }
    ac.tgt = tgt;
    if (ac.fresh || role === 'wounded') {
      // a failed one never travels: it is simply home, still. A new actor starts where it belongs.
      ac.x = tgt.x; ac.y = tgt.y; ac.zone = tgt.zone; ac.qi = tgt.qi || 0; ac.route = []; ac.key = key; ac.fresh = false;
    } else if (ac.key !== key) {
      ac.key = key; ac.route = buildRoute(plan, ac, tgt);
    }
    // walk the route
    ac.moving = false;
    if (role !== 'wounded') {
      let sp = (role === 'wander' ? 11 : 34) * (1 - 0.6 * rest);
      let budget = sp * dt;
      while (budget > 0 && (ac.route.length || Math.hypot(tgt.x - ac.x, tgt.y - ac.y) > 0.4)) {
        const nx = ac.route.length ? ac.route[0] : tgt;
        const dx = nx.x - ac.x, dy = nx.y - ac.y, dd = Math.hypot(dx, dy);
        if (dd <= budget) {
          ac.x = nx.x; ac.y = nx.y; budget -= dd; ac.dist += dd;
          if (ac.route.length) { const p = ac.route.shift(); if (p.zone) { ac.zone = p.zone; ac.qi = p.qi; } } else break;
        } else { ac.x += dx / dd * budget; ac.y += dy / dd * budget; ac.dist += budget; if (Math.abs(dx) > 0.5) ac.face = dx > 0 ? 1 : -1; ac.moving = true; budget = 0; }
        if (dd > 0.01 && Math.abs(dx) > 0.5) ac.face = dx > 0 ? 1 : -1;
      }
      if (!ac.route.length && !ac.moving) { ac.zone = tgt.zone; ac.qi = tgt.qi || ac.qi; }
    }
    if (role === 'wait') ac.face = 1;
    if (role === 'quest' && !ac.moving) ac.face = (plan.kinds[ac.kind].x - ac.x) < -1 ? -1 : 1;
    draw.push({ a, ac, lot, idx, hs });
  });

  // ---- chests at the doors of the ones who came home with a result ----
  const chest = art(s, 'chest', () => skin.chest(env));
  for (const o of draw) if (o.ac.role === 'loot' && !o.ac.moving) {
    const cx = o.ac.x + (o.ac.face > 0 ? 9 : -9), cy = o.ac.y + skin.chestDy;
    ctx.drawImage(chest, Math.round((cx - chest.width / 2) * u), Math.round((cy - chest.height + 1) * u), chest.width * u, chest.height * u);
  }
  // the failed: a still rose glow on the ground, no motion at all
  for (const o of draw) if (o.ac.role === 'wounded') {
    const r = 22 * u;
    ctx.globalCompositeOperation = 'lighter'; ctx.globalAlpha = 0.35;
    const g = glowSprite(env, 0xFB7185, r);
    ctx.drawImage(g, o.ac.x * u - r, (o.ac.y - 2) * u - r * 0.55, r * 2, r * 1.1);
    ctx.globalAlpha = 1; ctx.globalCompositeOperation = 'source-over';
  }

  // ---- characters, back to front ----
  draw.sort((p, q) => p.ac.y - q.ac.y);
  const marks = [];
  const [asw, ash] = skin.actorSize, [aax, aay] = skin.actorAnchor;
  const flagC = {};
  for (const o of draw) {
    const { a, ac, lot } = o;
    const role = ac.role, moving = ac.moving;
    let pose;
    const phz = Math.floor(ac.dist / 3.5 + o.hs * 9) % 2 === 0;
    if (role === 'wounded') pose = 'limpA';
    else if (role === 'wait') pose = 'hold';
    else if (moving) pose = role === 'loot' ? (phz ? 'carryA' : 'carryB') : (phz ? 'walkA' : 'walkB');
    else if (role === 'quest') pose = Math.floor(t * 2 + o.hs * 5) % 2 === 0 ? 'workA' : 'workB';
    else if (role === 'loot') pose = skin.lootPose;
    else pose = (Math.floor((t + o.hs * 30) / 4) % 3 === 0) ? skin.sitPose : 'stand';
    const idle = role === 'wander';
    const look = skin.look(a, hallColor(machines[lot.d]), idle, role === 'quest' ? ac.kind : null);
    const spr = art(s, `a${pose}${look.key}`, () => skin.actor(env, pose, look));
    const still = role === 'wounded' || role === 'wait';
    const hop = still ? 0 : (role === 'quest' && !moving ? 0 : Math.round(hopBase * 1.6 * (0.6 + audio.bass * 0.6)));
    const sx = Math.round(ac.x * u), fy = Math.round((ac.y - hop * 0.5) * u);
    const dw = asw * su, dh = ash * su;
    const left = sx - aax * su, top = fy - aay * su;
    if (ac.face < 0) { ctx.save(); ctx.translate(sx * 2, 0); ctx.scale(-1, 1); ctx.drawImage(spr, left, top, dw, dh); ctx.restore(); }
    else ctx.drawImage(spr, left, top, dw, dh);
    const markY = top - 2 * su;
    marks.push({ a, ac, x: sx, y: markY, role, hs: o.hs });
    // the tap spot
    s.spots.push({ id: a.id, x: sx, y: top + dh * 0.5, r: Math.max(20, Math.min(dw, dh) * 0.62) });
  }

  // ---- marks over the characters ----
  for (const m of marks) {
    const { a, ac } = m;
    if (m.role === 'quest') {
      const f = art(s, 'flag' + ac.kind, () => skin.flag(env, ac.kind));
      const bob = ac.moving ? 0 : Math.round(Math.sin(t * 2.2 + m.hs * 6) * 0.6 * su);
      ctx.drawImage(f, m.x - 3 * su, m.y - f.height * su + bob, f.width * su, f.height * su);
    } else if (m.role === 'loot' && !ac.moving) {
      const b = art(s, 'badgeok', () => badgeCanvas(env, true));
      ctx.drawImage(b, m.x - b.width * su / 2, m.y - b.height * su, b.width * su, b.height * su);
    } else if (m.role === 'wounded') {
      const b = art(s, 'badgex', () => badgeCanvas(env, false));
      ctx.drawImage(b, m.x - b.width * su / 2, m.y - b.height * su, b.width * su, b.height * su);
    } else if (m.role === 'wait') {
      const p = needsPulse(t, m.hs);
      const sg = art(s, 'signal', () => skin.signal(env));
      const k = 1 + 0.22 * p, sw = sg.width * su * k, shh = sg.height * su * k;
      const gr = (14 + 10 * p) * su;
      ctx.globalCompositeOperation = 'lighter'; ctx.globalAlpha = 0.18 + 0.4 * p;
      const gs = glowSprite(env, 0xFFB020, gr);
      ctx.drawImage(gs, m.x - gr, m.y - 6 * su - gr, gr * 2, gr * 2);
      ctx.globalAlpha = 1; ctx.globalCompositeOperation = 'source-over';
      ctx.globalAlpha = 0.78 + 0.22 * p;
      ctx.drawImage(sg, m.x - sw / 2, m.y - 8 * su - shh / 2, sw, shh);
      ctx.globalAlpha = 1;
    }
  }

  // the gate's sign: how many are out at work
  const busy = countOf(env, 'working');
  if (busy > 0 && skin.tally) {
    const tx = skin.tally(plan);
    ctx.save();
    ctx.fillStyle = '#F8FAFC'; ctx.font = `700 ${Math.max(6, 6.2 * u)}px system-ui, sans-serif`;
    ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
    ctx.fillText(`${busy} busy`, tx.x * u, tx.y * u);
    ctx.restore();
  }

  // everyone done: confetti rises over the village (green, white, pink, blue: never amber)
  const allDone = env.agents.length > 0 && env.agents.every(a => a.state === 'done');
  if (allDone && s.confetti.length < 90 && Math.random() < 0.7) {
    const cs = [0x34D399, 0xF8FAFC, 0xF472B6, 0x7DD3FC, 0xA78BFA];
    s.confetti.push({ x: plan.vx0 + Math.random() * (plan.vx1 - plan.vx0), y: plan.yv - 5, vx: (Math.random() - 0.5) * 14, vy: -(18 + Math.random() * 26), c: cs[Math.floor(Math.random() * 5)], life: 0 });
  }
  s.confetti = s.confetti.filter(c => (c.life += dt) < 2.6);
  for (const c of s.confetti) {
    c.x += c.vx * dt; c.y += c.vy * dt; c.vy += 40 * dt;
    ctx.fillStyle = css(c.c); ctx.globalAlpha = clamp(1.4 - c.life / 2.6 * 1.4, 0, 1);
    ctx.fillRect(Math.round(c.x * u), Math.round(c.y * u), 2 * u, 2 * u);
  }
  ctx.globalAlpha = 1;

  // taps: a ring of sparks, and the nearby characters hop
  for (const tp of env.taps) s.fx.push({ x: tp.x, y: tp.y, t0: t });
  s.fx = s.fx.filter(f => t - f.t0 < 0.9);
  const spk = art(s, 'spark', () => skin.spark(env));
  for (const f of s.fx) {
    const k = (t - f.t0) / 0.9, r = (10 + 40 * Math.sqrt(k)) * su * 0.6;
    ctx.globalAlpha = 1 - k;
    for (let i = 0; i < 8; i++) {
      const an = i / 8 * Math.PI * 2 + k;
      const sz = 6 * su * (1 - k * 0.5);
      ctx.drawImage(spk, f.x + Math.cos(an) * r - sz / 2, f.y + Math.sin(an) * r * 0.7 - sz / 2, sz, sz);
    }
  }
  ctx.globalAlpha = 1;

  if (rest > 0.01) { ctx.fillStyle = `rgba(2, 4, 12, ${(0.3 * rest).toFixed(3)})`; ctx.fillRect(0, 0, w, h); }
}

// the road from where an actor is to where it is going: the street, the gate, the quest road
function buildRoute(plan, ac, tgt) {
  const V = plan.verts, route = [];
  const toQ = qi => { for (let i = 0; i <= qi; i++) route.push({ x: V[i].x, y: V[i].y, zone: i === 0 ? 'Q' : undefined, qi: i }); };
  if (ac.zone === 'V') {
    if (tgt.zone === 'V') { route.push({ x: tgt.x, y: tgt.y, zone: 'V', qi: 0 }); return route; }
    toQ(tgt.qi); route.push({ x: tgt.x, y: tgt.y, zone: 'Q', qi: tgt.qi });
  } else {
    const from = ac.qi;
    if (tgt.zone === 'Q') {
      const step = tgt.qi >= from ? 1 : -1;
      for (let i = from; i !== tgt.qi + step; i += step) if (i !== from) route.push({ x: V[i].x, y: V[i].y, zone: 'Q', qi: i });
      route.push({ x: tgt.x, y: tgt.y, zone: 'Q', qi: tgt.qi });
    } else {
      for (let i = from; i >= 0; i--) route.push({ x: V[i].x, y: V[i].y, zone: 'Q', qi: i });
      route.push({ x: tgt.x, y: tgt.y, zone: 'V', qi: 0 });
    }
  }
  return route;
}

// ---------- helpers the skins share ----------
// a road along the vertices, drawn with pixel discs (crisp edges): dark rim first, then the packed surface
export function paintRoad(p, pts, half, rim, face, speck, rand) {
  const walk = (r, col) => {
    for (let i = 1; i < pts.length; i++) {
      const a = pts[i - 1], b = pts[i], n = Math.max(1, Math.ceil(Math.hypot(b.x - a.x, b.y - a.y)));
      for (let k = 0; k <= n; k += 1) {
        const x = a.x + (b.x - a.x) * k / n, y = a.y + (b.y - a.y) * k / n;
        p.rect(Math.round(x - r), Math.round(y - r * 0.5), Math.round(r * 2), Math.round(r), col);
      }
    }
  };
  walk(half + 1, rim); walk(half, face);
  if (speck) for (let i = 1; i < pts.length; i++) {
    const a = pts[i - 1], b = pts[i], n = Math.ceil(Math.hypot(b.x - a.x, b.y - a.y) / 4);
    for (let k = 0; k < n; k++) {
      const f = rand(), x = a.x + (b.x - a.x) * f + (rand() - 0.5) * half, y = a.y + (b.y - a.y) * f + (rand() - 0.5) * half * 0.6;
      p.put(x, y, rand() < 0.6 ? speck[0] : speck[1]);
    }
  }
}
// native art: draw a place/building into a stamp whose (cx, 52) is its foot, then paste it into the scene at (x, base)
export function stamp(env, target, x, base, wLocal, fn, lights, lightsEnv) {
  const OY = 24, p = new Px(env, wLocal, 52 + OY + 14);
  p.oy = OY; const cx = Math.round(wLocal / 2);
  fn(p, cx, (lx, ly, r, c, a, kind, night) => lights.push({ x: x - cx + lx, y: base - 52 + ly, r, c, a, kind: kind || 'steady', night: !!night, ph: lights.length * 1.7 }));
  target.blit(p, x - cx, base - 52 - OY);
}
export { BOT_COLOR, hash, rng, clamp, needsPulse };
