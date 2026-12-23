// The city engine: eleven real skylines (chicago, newyork, atlanta, seattle, shanghai, hongkong, shenzhen, guangzhou, tokyo,
// london, paris), each a four-line file built from makeCity().
//
// The skyline is real data (skylines/<city>.json, OpenStreetMap, ODbL), drawn in three depth bands (far hazier, near
// brighter) with deterministic lit windows. A strip shows all of it in true proportion. A full screen shows the part with the
// tallest landmarks, and draws heights up to about twice as tall so that the towers read from across a room. It
// stands on a waterfront promenade over water that reflects it, or on a street. Day, dusk and night follow env.sun.
// Every computer has a landmark: a lift car climbs it for each agent working there and its crown breathes in the computer's
// colour; an agent that needs you makes its tower throb amber (and nothing else is ever amber); done holds green; failed
// holds rose and perfectly still. The agents stand on the street below their tower.
// Music drives an equaliser in the windows, the crown lights and the water. Taps throw fireworks. Visitors: a plane, boats,
// Chicago's L, Tokyo's bullet train, the Eiffel Tower's sparkle on the hour.
import { needsPulse, hash, rng, clamp, mix, rgba, drawBadge, machinesOf, BOT_COLOR } from '../engine.js';

const hx = n => [(n >> 16) & 255, (n >> 8) & 255, n & 255];
const mixC = (a, b, k) => [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
const WHITE = [255, 255, 255];
const GREEN = [52, 211, 153], ROSE = [251, 113, 133], AMB = [255, 176, 32];
export const CREDIT = '© OpenStreetMap contributors';

// the palettes, phase by phase
const PAL = {
  night: {
    sky: [[0, hx(0x04030D)], [0.55, hx(0x120A2C)], [0.85, hx(0x2C1340)], [1, hx(0x5A2340)]],
    far: hx(0x1C2340), mid: hx(0x304466), near: hx(0x4C7091), landmark: hx(0x506F93), edge: hx(0xE1EEFF),
    window: hx(0xFFCF85), cool: hx(0xCFE6FF), water: [hx(0x0B0B22), hx(0x010106)], ground: hx(0x05060D),
    glint: hx(0xFFCF85), glintA: 0.4, bandA: [0.72, 0.9, 1], stars: 1, density: 0.55,
    quay: [hx(0x232842), hx(0x12152A)], lip: hx(0x0A0C1A), road: hx(0x0A0B16), walk: hx(0x1B1E34),
  },
  dusk: {
    sky: [[0, hx(0x1B2A5A)], [0.5, hx(0x5B3F7C)], [0.85, hx(0xD9777A)], [1, hx(0xFFB46B)]],
    far: hx(0x3A3160), mid: hx(0x2B2A58), near: hx(0x1E2148), landmark: hx(0x33426C), edge: hx(0xC0B4D8),
    window: hx(0xFFD592), cool: hx(0xD8ECFF), water: [hx(0x3A3566), hx(0x0F1128)], ground: hx(0x10101F),
    glint: hx(0xFFB46B), glintA: 0.3, bandA: [0.6, 0.85, 1], stars: 0.3, density: 0.68,
    quay: [hx(0x3A3560), hx(0x1A1A36)], lip: hx(0x10101F), road: hx(0x16162A), walk: hx(0x2C2A4C),
  },
  day: {
    sky: [[0, hx(0x2B72B0)], [0.6, hx(0x7DBBE6)], [1, hx(0xE9DCC4)]],
    far: hx(0xA3B8D2), mid: hx(0x7F95B6), near: hx(0x586F96), landmark: hx(0x4A6188), edge: hx(0xF2F6FF),
    window: hx(0xE4F3FF), cool: hx(0xFFFFFF), water: [hx(0x3B80AE), hx(0x1D4468)], ground: hx(0x3A465C),
    glint: hx(0xFFFFFF), glintA: 0.2, bandA: [0.7, 0.85, 1], stars: 0, density: 0.045,
    quay: [hx(0x9AA5B8), hx(0x6E7A90)], lip: hx(0x4A5468), road: hx(0x3E4A60), walk: hx(0x8E9AB0),
  },
};
const SKIN = [hx(0xF0C494), hx(0xF7DCC0), hx(0xD9A066), hx(0xA9713F), hx(0x7A4A2A), hx(0xC8A06A)];
const HAIR = [hx(0x2B1B12), hx(0x4A2F1B), hx(0x8A5A2B), hx(0xC9B16B), hx(0x15151C), hx(0x8B8F99)];
const SCARF = [[125, 211, 252], [167, 139, 250], [94, 234, 212], [244, 114, 182], [96, 165, 250], [192, 132, 252]];
const INK = hx(0x0B0D14);

// ---------- skyline data ----------
const bodyTop = s => (s.k === 'pyr' || s.k === 'dome' || s.k === 'gable') ? Math.max(s.h0, s.h1 - (s.rh || 0)) : s.h1;
function inPoly(px, py, pts) {
  let inside = false;
  for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
    const a = pts[i], b = pts[j];
    if ((a[1] > py) !== (b[1] > py) && px < (b[0] - a[0]) * (py - a[1]) / (b[1] - a[1]) + a[0]) inside = !inside;
  }
  return inside;
}
function polySpan(pts, h) {
  const xs = [];
  for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
    const a = pts[i], b = pts[j];
    if ((a[1] > h) !== (b[1] > h)) xs.push((b[0] - a[0]) * (h - a[1]) / (b[1] - a[1]) + a[0]);
  }
  return xs.length ? [Math.min(...xs), Math.max(...xs)] : null;
}
// the window grid of one shape: 1.5 x 1.8 pt pitch, 0.9 x 1.0 pt panes
function windowsOf(s, rand) {
  const out = [];
  if (s.k === 'mast' || s.k === 'spire' || s.x1 - s.x0 < 1.9 || bodyTop(s) - s.h0 < 2.6) return out;
  const cols = Math.max(1, Math.floor((s.x1 - s.x0 - 1.0 + 0.6) / 1.5)), top = bodyTop(s) - 0.8;
  for (let y = s.h0 + 1.0; y + 1.0 <= top; y += 1.8) {
    for (let c = 0; c < cols; c++) {
      const x = s.x0 + 0.5 + c * 1.5, rank = rand(), tw = rand();
      if (x + 0.9 > s.x1 - 0.4) continue;
      if (s.k === 'poly' && !inPoly(x + 0.45, y + 0.5, s.pts)) continue;
      out.push({ x, y, rank, tw: tw < 0.08 ? Math.min(2, Math.floor(tw / 0.08 * 3)) : -1 });
    }
  }
  return out;
}
// one shape's outline into a Path2D or a 2D context
function shapePath(p, s, X, Y) {
  const x0 = X(s.x0), x1 = Math.max(X(s.x1), x0 + 1), bot = Y(s.h0), top = Y(s.h1), mid = (x0 + x1) / 2;
  if (s.k === 'box') { p.moveTo(x0, bot); p.lineTo(x0, top); p.lineTo(x1, top); p.lineTo(x1, bot); }
  else if (s.k === 'mast') { const m = Math.max(0.7, (x1 - x0) * 0.5); p.moveTo(mid - m / 2, bot); p.lineTo(mid - m / 2, top); p.lineTo(mid + m / 2, top); p.lineTo(mid + m / 2, bot); }
  else if (s.k === 'spire') { p.moveTo(x0, bot); p.lineTo(mid, top); p.lineTo(x1, bot); }
  else if (s.k === 'poly') { s.pts.forEach((q, i) => (i ? p.lineTo(X(q[0]), Y(q[1])) : p.moveTo(X(q[0]), Y(q[1])))); }
  else {
    const sh = Y(bodyTop(s));
    p.moveTo(x0, bot); p.lineTo(x0, sh);
    if (s.k === 'dome') {
      const k = 0.5523;
      p.bezierCurveTo(x0, sh - (sh - top) * k, mid - (mid - x0) * k, top, mid, top);
      p.bezierCurveTo(mid + (x1 - mid) * k, top, x1, sh - (sh - top) * k, x1, sh);
    } else { p.lineTo(mid, top); p.lineTo(x1, sh); }
    p.lineTo(x1, bot);
  }
  p.closePath();
}

// ---------- the engine ----------
export function makeCity(def) {
  const world = {
    id: def.id, name: def.name, accent: def.accent,
    data: null,
    async load() {
      const r = await fetch(new URL(`./skylines/${def.id}.json`, import.meta.url));
      if (!r.ok) throw new Error(`skyline ${def.id}: ${r.status}`);
      this.data = await r.json();
    },
    init(env) { return init(world.data, def, env); },
    frame(ctx, s, env) { frame(ctx, s, env); },
  };
  return world;
}

function init(data, def, env) {
  const { w, h, layout } = env;
  const strip = layout === 'strip', tall = layout === 'tall';
  const water = data.foreground === 'water';
  // the window of the data
  const lms = data.landmarks.slice().sort((a, b) => b.top - a.top);
  let W = 1013, x0 = 0;
  if (!strip) {
    const minW = tall ? 140 : 240, pad = tall ? 36 : 70, mul = tall ? 1.15 : 1.28;
    const limit = tall ? 330 : 520;
    let use = Math.min(lms.length, tall ? 2 : 3);
    const span = n => { const xs = lms.slice(0, n).map(l => l.x); return [Math.min(...xs), Math.max(...xs)]; };
    while (use > (tall ? 1 : 2) && (span(use)[1] - span(use)[0]) * mul + pad > (tall ? 230 : limit)) use--;
    const [lo, hi] = span(use);
    W = clamp((hi - lo) * mul + pad, minW, 1013);
    x0 = clamp((lo + hi) / 2 - W / 2, 0, 1013 - W);
  }
  // vertical layout: where the skyline's feet are, the promenade / pavement, the person's size
  const gy = Math.round(h * (strip ? 0.80 : tall ? 0.66 : 0.74));
  const qh = Math.round(h * (strip ? 0.14 : tall ? 0.05 : 0.07));        // promenade depth (water) or sidewalk (land)
  const zx = w / W, zy = strip ? Math.min(zx, gy * 0.97 / 28.4) : clamp((gy - env.y0) * 0.86 / data.landmarks.reduce((m, l) => Math.max(m, l.top), 1), zx, zx * 2.1);
  const ph = strip ? Math.max(20, Math.round(h * 0.46)) : Math.round(clamp(Math.min(h * 0.075, w * 0.06), 34, 96));
  const u = ph / 12;
  const g = { w, h, gy, qh, pb: gy + qh, zx, zy, x0, W, ph, u, feet: strip ? h - 2 : gy + qh * (water ? 0.74 : 0.62) };
  const X = x => (x - x0) * zx, Y = v => gy - v * zy;
  const s = { g, data, def, water, strip, tall, X, Y, spots: [], scenes: {}, sprites: new Map(), people: new Map(), parts: [],
    fade: 1, phase: null, prev: null, lastFw: 0, tapSeen: 0 };

  // shapes: painter's order far first, bands by depth tertiles, the window grids of the visible ones
  const shapes = data.shapes.map((sh, i) => ({ ...sh, i }));
  const depths = shapes.map(q => q.d).sort((a, b) => a - b);
  const tFar = depths[Math.floor(depths.length * 2 / 3)], tNear = depths[Math.floor(depths.length / 3)];
  s.order = shapes.filter(q => q.x1 >= x0 - 2 && q.x0 <= x0 + W + 2)
    .sort((a, b) => (b.d - a.d) || (a.i - b.i));
  for (const q of s.order) {
    q.band = q.d > tFar ? 0 : q.d > tNear ? 1 : 2;
    q.cells = windowsOf(q, rng(hash(def.id + ':' + q.i)));
    q.tier = q.cells.map(c => Math.floor(c.rank * 7919) % 3);
  }
  s.lineW = clamp(zx * 0.09, 0.6, 1.4);

  // landmarks: x, top and the outline as a Path2D in screen coordinates
  s.towers = [];
  for (const lm of lms) {
    const cx = X(lm.x);
    if (cx < -20 || cx > w + 20) continue;
    const parts = shapes.filter(q => q.lm === lm.id);
    let path = null;
    if (typeof Path2D !== 'undefined') { path = new Path2D(); for (const q of parts) shapePath(path, q, X, Y); }
    const bx0 = Math.min(...parts.map(q => X(q.x0)), cx - 2), bx1 = Math.max(...parts.map(q => X(q.x1)), cx + 2);
    const bodies = parts.filter(q => q.k !== 'mast' && q.k !== 'spire');
    const wx0 = Math.min(...(bodies.length ? bodies : parts).map(q => X(q.x0)), cx), wx1 = Math.max(...(bodies.length ? bodies : parts).map(q => X(q.x1)), cx);
    s.towers.push({ lm, cx, top: Y(lm.top), roof: Y(lm.roof), path, bx0, bx1, wx0, wx1, idx: s.towers.length });
  }
  // aircraft lights: the tallest narrow non-landmark shapes
  s.aviation = s.order.filter(q => !q.lm && q.h1 >= 9 && q.x1 - q.x0 <= 6).sort((a, b) => b.h1 - a.h1).slice(0, 5)
    .map(q => ({ x: X((q.x0 + q.x1) / 2), y: Y(q.h1) }));
  // the sky: stars in five groups, the moon's quietest stretch, clouds
  const r = rng(hash(def.id + ':sky'));
  const n = Math.round(clamp(w * gy / 6500, 50, 520));
  s.stars = [[], [], [], [], []];
  for (let i = 0; i < n; i++) s.stars[i % 5].push([r() * w, r() * gy * 0.93, 0.6 + r() * 0.9]);
  s.starPhase = [0, 1.3, 2.9, 4.1, 5.5];
  const cols = new Float32Array(48);
  for (const q of s.order) {
    const a = Math.max(0, Math.floor(X(q.x0) / w * 48)), b = Math.min(47, Math.floor(X(q.x1) / w * 48));
    for (let c = a; c <= b; c++) cols[c] = Math.max(cols[c], q.h1);
  }
  let best = 1e9, mc = 28;
  for (let c = Math.floor(48 * 0.3); c < Math.floor(48 * 0.8); c++) {
    let sc = 0; for (let k = 0; k < 4; k++) sc += cols[Math.min(47, c + k)];
    if (sc < best) { best = sc; mc = c + 2; }
  }
  s.moon = { x: (mc / 48) * w, y: gy * 0.2 };
  s.clouds = [];
  for (let i = 0; i < 6; i++) {
    const cw = Math.round(clamp(w * (0.12 + r() * 0.1), 60, 460)), chh = Math.round(cw * 0.3);
    const c = env.makeCanvas(cw, chh), cg = c.getContext('2d');
    cg.fillStyle = 'rgba(255, 255, 255, 0.5)';
    for (let k = 0; k < 7; k++) { cg.beginPath(); cg.ellipse(cw * (0.25 + r() * 0.5), chh * (0.55 + r() * 0.15), cw * (0.1 + r() * 0.1), chh * (0.16 + r() * 0.14), 0, 0, Math.PI * 2); cg.fill(); }
    s.clouds.push({ c, cw, chh, y: gy * (0.08 + r() * 0.5), speed: 4 + r() * 8, off: r() * 3000 });
  }
  // glints on the water, under the tall stretches
  s.glints = [[], [], []];
  if (water) {
    const rh = h - g.pb, gr = rng(hash(def.id + ':glint'));
    for (let c = 0; c < 48; c++) {
      const prob = Math.min(0.85, 0.15 + cols[c] / 40);
      for (let k = 0; k < 3; k++) for (let m = 0; m < 3; m++) {
        if (gr() < prob) s.glints[k].push([(c + gr()) / 48 * w, g.pb + 6 + gr() * rh * 0.8, 10 + gr() * 26 * (w / 1920 + 0.3)]);
      }
    }
  }
  // lamps along the promenade or the pavement
  s.lamps = [];
  const pitch = Math.max(ph * 3.4, w / 14);
  for (let x = pitch * 0.5; x < w; x += pitch) s.lamps.push(x);
  // Paris: sparkle dots on the Eiffel Tower's lattice
  s.sparkle = [];
  if (def.id === 'paris') {
    const polys = shapes.filter(q => q.lm === 'eiffel' && q.k === 'poly');
    const sr = rng(0xE1F);
    for (let i = 0; polys.length && i < 44; i++) {
      const q = polys[i % polys.length], hh = q.h0 + 0.8 + sr() * Math.max(0.5, q.h1 - q.h0 - 1.2), sp = polySpan(q.pts, hh);
      if (sp) s.sparkle.push([X(sp[0] + sr() * (sp[1] - sp[0])), Y(hh), i % 4]);
    }
  }
  // the equaliser source is built on first use (it is a full-screen canvas)
  s.env = env;
  return s;
}

// ---------- scenes (one per phase, built when first needed) ----------
function scene(env, s, phase) {
  if (s.scenes[phase]) return s.scenes[phase];
  const { w, h, gy, qh, pb, zx, zy } = s.g, pal = PAL[phase], { X, Y } = s;
  const sc = { phase, pal };
  // the city: three bands of bodies with their windows, the landmark rims
  const city = env.makeCanvas(w, h), c = city.getContext('2d');
  const horizon = pal.sky[pal.sky.length - 1][1];
  const bodyCol = [pal.far, pal.mid, pal.near];
  c.lineJoin = 'round';
  for (const q of s.order) {
    const base = bodyCol[q.band], isLM = !!q.lm;
    const body = mixC(base, horizon, q.band === 0 ? 0.18 : q.band === 1 ? 0.06 : 0);
    const fill = isLM ? mixC(pal.landmark, base, q.band === 2 ? 0.1 : 0.35) : body;
    const edge = isLM ? pal.edge : mixC(body, WHITE, q.band === 0 ? 0.16 : q.band === 1 ? 0.25 : 0.38);
    c.beginPath(); shapePath(c, q, X, Y);
    c.fillStyle = rgba(q.k === 'mast' || q.k === 'spire' ? edge : fill); c.fill();
    c.strokeStyle = rgba(edge, isLM ? 0.95 : 0.7); c.lineWidth = isLM ? s.lineW * 1.3 : s.lineW; c.stroke();
    // windows
    const A = pal.bandA[q.band], cw = 0.9 * zx, ch = 1.0 * zy;
    if (!q.cells.length) continue;
    const lit = [[], [], []], dark = [];
    q.cells.forEach((cell, k) => {
      if (cell.tw >= 0) return;
      if (phase === 'day') { dark.push(cell); if (cell.rank < pal.density) lit[2].push(cell); }
      else if (cell.rank < pal.density) lit[q.tier[k]].push(cell);
    });
    if (phase === 'day') {
      c.fillStyle = rgba(mixC(pal.near, [0, 0, 13], 0.45), 0.34 * A);
      c.beginPath(); for (const k of dark) c.rect(X(k.x), Y(k.y + 1.0), cw, ch); c.fill();
    }
    for (let t = 0; t < 3; t++) {
      if (!lit[t].length) continue;
      c.fillStyle = rgba(t === 2 ? pal.cool : pal.window, (phase === 'day' ? 0.9 : t === 0 ? 0.78 : 1) * A);
      c.beginPath(); for (const k of lit[t]) c.rect(X(k.x), Y(k.y + 1.0), cw, ch); c.fill();
    }
  }
  sc.city = city;
  // twinkle: the windows that are lit only in one of three frames (night and dusk)
  sc.tw = [[], [], []];
  if (phase !== 'day') {
    for (const q of s.order) {
      if (q.band === 0) continue;
      for (const k of q.cells) if (k.tw >= 0 && k.rank < pal.density) sc.tw[k.tw].push([X(k.x), Y(k.y + 1.0), 0.9 * zx, 1.0 * zy, pal.bandA[q.band]]);
    }
  }
  // the foreground
  if (s.water) {
    // reflection: the sky and skyline mirrored about the skyline's feet, dimmed into the water
    const rh = h - pb, refl = env.makeCanvas(w, Math.max(1, rh)), rg = refl.getContext('2d');
    rg.save(); rg.translate(0, gy); rg.scale(1, -1);
    const sg = rg.createLinearGradient(0, 0, 0, gy);
    for (const [p, col] of pal.sky) sg.addColorStop(p, rgba(col));
    rg.fillStyle = sg; rg.fillRect(0, gy - rh - 4, w, rh + 8);
    rg.drawImage(city, 0, 0, w, h);
    rg.restore();
    const wg = rg.createLinearGradient(0, 0, 0, rh);
    wg.addColorStop(0, rgba(pal.water[0], 0.5)); wg.addColorStop(1, rgba(pal.water[1], 0.92));
    rg.fillStyle = wg; rg.fillRect(0, 0, w, rh);
    sc.refl = refl;
    // the promenade
    const lipH = Math.max(3, Math.round(qh * 0.32)), top = Math.max(0, gy - Math.round(s.strip ? 1 : s.g.ph * 3.4));
    const q = env.makeCanvas(w, pb + lipH - top), qg = q.getContext('2d');
    const sf = qg.createLinearGradient(0, gy - top, 0, pb - top);
    sf.addColorStop(0, rgba(pal.quay[1])); sf.addColorStop(0.6, rgba(pal.quay[0])); sf.addColorStop(1, rgba(pal.quay[0]));
    qg.fillStyle = sf; qg.fillRect(0, gy - top, w, qh - lipH * 0.4);
    qg.fillStyle = rgba(pal.lip); qg.fillRect(0, pb - lipH * 0.4 - top, w, lipH * 1.4);
    qg.fillStyle = rgba(mixC(pal.quay[0], WHITE, 0.25), 0.6); qg.fillRect(0, pb - lipH * 0.4 - top, w, Math.max(1, lipH * 0.18));
    // stone joints on the wall
    qg.fillStyle = rgba(pal.quay[1], 0.8);
    for (let x = 0; x < w; x += Math.max(18, qh * 1.4)) qg.fillRect(x, pb - lipH * 0.2 - top, Math.max(1, lipH * 0.14), lipH * 1.1);
    sc.fore = q; sc.foreY = top;
    lamps(qg, s, pal, phase, gy - top, pb - top);
  } else {
    // the street: sidewalk, kerb, road with lane marks
    const fore = env.makeCanvas(w, h - gy), fg = fore.getContext('2d');
    const walkH = qh;
    const gg = fg.createLinearGradient(0, 0, 0, walkH);
    gg.addColorStop(0, rgba(mixC(pal.walk, pal.ground, 0.5))); gg.addColorStop(1, rgba(pal.walk));
    fg.fillStyle = gg; fg.fillRect(0, 0, w, walkH);
    fg.fillStyle = rgba(mixC(pal.walk, WHITE, 0.3), 0.7); fg.fillRect(0, walkH - Math.max(1, h * 0.002), w, Math.max(1, h * 0.002));
    const rg2 = fg.createLinearGradient(0, walkH, 0, h - gy);
    rg2.addColorStop(0, rgba(pal.road)); rg2.addColorStop(1, rgba(mixC(pal.road, [0, 0, 0], 0.5)));
    fg.fillStyle = rg2; fg.fillRect(0, walkH, w, h - gy - walkH);
    if (!s.strip) {
      fg.fillStyle = rgba(WHITE, phase === 'day' ? 0.5 : 0.3);
      const ly = walkH + (h - gy - walkH) * 0.5, dl = Math.max(30, w / 28);
      for (let x = 0; x < w; x += dl * 2) fg.fillRect(x, ly, dl, Math.max(2, h * 0.004));
      // paving joints on the sidewalk
      fg.fillStyle = rgba(INK, 0.18);
      for (let x = 0; x < w; x += s.g.ph * 1.4) fg.fillRect(x, 0, 1, walkH);
    }
    sc.fore = fore; sc.foreY = gy;
    lamps(fg, s, pal, phase, 0, walkH * 0.5);
  }
  return (s.scenes[phase] = sc);
}

// street / promenade lamps (baked into the foreground canvas): `yTop` the far edge, `yBase` where the posts stand
function lamps(g, s, pal, phase, yTop, yBase) {
  const { ph } = s.g, post = ph * 1.5, night = phase !== 'day';
  for (const x of s.lamps) {
    g.fillStyle = rgba(night ? mixC(pal.quay[0], WHITE, 0.15) : [70, 80, 100]);
    g.fillRect(x - ph * 0.025, yBase - post, ph * 0.05, post);
    g.fillRect(x - ph * 0.08, yBase - post - ph * 0.04, ph * 0.16, ph * 0.06);
    if (night) {
      const R = ph * 0.9, rg = g.createRadialGradient(x, yBase - post, 0, x, yBase - post, R);
      rg.addColorStop(0, 'rgba(255, 215, 154, ' + (phase === 'night' ? 0.4 : 0.3) + ')'); rg.addColorStop(1, 'rgba(255, 215, 154, 0)');
      g.fillStyle = rg; g.fillRect(x - R, yBase - post - R, R * 2, R * 2);
      g.fillStyle = 'rgb(255, 232, 190)'; g.beginPath(); g.arc(x, yBase - post, ph * 0.05, 0, Math.PI * 2); g.fill();
    }
  }
}

const EQC = [[96, 220, 255], [96, 190, 255], [125, 211, 252], [140, 180, 255], [167, 139, 250], [192, 132, 252], [232, 121, 249], [244, 114, 182]];
function scratch(env, s, w, h) {
  if (!s.scr || s.scr.width < w || s.scr.height < h) s.scr = env.makeCanvas(w, h);
  return s.scr;
}
// the bright windows of every building, for the equaliser (occluded by nearer bodies)
function eqLayer(env, s) {
  if (s.eq) return s.eq;
  const { w, h, zx, zy } = s.g, { X, Y } = s;
  const c = env.makeCanvas(w, h), g = c.getContext('2d');
  for (const q of s.order) {
    g.globalCompositeOperation = 'destination-out';
    g.beginPath(); shapePath(g, q, X, Y); g.fillStyle = '#000'; g.fill();
    g.globalCompositeOperation = 'source-over';
    if (!q.cells.length) continue;
    g.fillStyle = 'rgba(207, 230, 255, 0.95)';
    g.beginPath(); for (const k of q.cells) g.rect(X(k.x), Y(k.y + 1.0), 0.9 * zx, 1.0 * zy); g.fill();
  }
  return (s.eq = c);
}

// ---------- people ----------
function sprite(env, s, a, pose, frame, scarf, rose) {
  const u = s.g.u, key = `${a.id}|${pose}|${frame}|${rose ? 1 : 0}`;
  let hit = s.sprites.get(key);
  if (hit) return hit;
  const skin = SKIN[Math.floor(hash(a.id + 's') * 6)], hair = HAIR[Math.floor(hash(a.id + 'h') * 6)];
  const hat = Math.floor(hash(a.id + 't') * 7) % 6;
  const shirt = BOT_COLOR[a.provider] || BOT_COLOR.other, slump = pose === 'slump', up = frame % 2 === 1;
  const Wc = Math.ceil(10 * u), Hc = Math.ceil(14 * u), k = Wc / 10;
  const mk = () => { const cv = env.makeCanvas(Wc, Hc), g = cv.getContext('2d'); g.scale(k, k); g.translate(1, 1); return [cv, g]; };
  const figure = (g, only) => {
    const col = c => rgba(only || c);
    const fill = (c, x, y, w, h, round = 0, oval = false) => {
      g.fillStyle = col(c); g.beginPath();
      if (oval) g.ellipse(x + w / 2, y + h / 2, w / 2, h / 2, 0, 0, Math.PI * 2);
      else if (round && g.roundRect) g.roundRect(x, y, w, h, round); else g.rect(x, y, w, h);
      g.fill();
    };
    const limb = (c, ax, ay, bx, by, lw = 0.95) => { g.strokeStyle = col(c); g.lineWidth = lw; g.lineCap = 'round'; g.beginPath(); g.moveTo(ax, ay); g.lineTo(bx, by); g.stroke(); };
    const hand = (x, y) => fill(skin, x - 0.45, y - 0.45, 0.9, 0.9, 0, true);
    const head = (ox, oy) => {
      if (hat === 1) fill(mixC(shirt, [0, 0, 0], 0.3), 2.0 + ox, 0.75 + oy, 4.0, 3.0, 0, true);
      else fill(hair, 2.2 + ox, 0.8 + oy, 3.6, 2.4, 0, true);
      fill(skin, 2.5 + ox, 1.45 + oy, 3.0, 2.85, 0, true);
      if (!only && !slump) { fill(INK, 3.2 + ox, 2.65 + oy, 0.55, 0.55, 0, true); fill(INK, 4.3 + ox, 2.65 + oy, 0.55, 0.55, 0, true); }
      if (hat === 2) { fill([237, 240, 247], 2.25 + ox, 0.65 + oy, 3.5, 1.9, 0, true); fill([237, 240, 247], 1.95 + ox, 1.75 + oy, 4.1, 0.45); }
      else if (hat === 3) { const cc = mixC(shirt, [0, 0, 0], 0.2); fill(cc, 2.3 + ox, 0.7 + oy, 3.4, 1.7, 0, true); fill(cc, 4.6 + ox, 1.75 + oy, 1.6, 0.4); }
      else if (hat === 4) { for (const x of [2.55, 3.7, 4.85]) fill(hx(0xB7C8DE), x + ox, 0.65 + oy, 0.6, 0.9); fill(hx(0xB7C8DE), 2.5 + ox, 1.3 + oy, 3.0, 0.5); }
      else if (hat === 5) fill(scarf, 2.45 + ox, 1.9 + oy, 3.1, 0.45);
    };
    const pants = hx(0x4B5568), shoes = hx(0x1C1F2A);
    if (slump) {
      limb(pants, 3.4, 10.7, 6.4, 10.8, 1.4);
      fill(shoes, 6.3, 9.9, 1.0, 1.6, 0.3);
      fill(shirt, 1.8, 7.2, 3.2, 3.6, 0.8);
      fill(scarf, 2.0, 6.8, 2.8, 0.8, 0.3);
      head(1.1, 3.6);
      limb(shirt, 4.0, 7.9, 5.2, 9.5, 0.9); hand(5.4, 9.8);
      return;
    }
    if (pose === 'stroll') {
      const d = up ? 0.85 : 0.15;
      limb(pants, 3.4, 8.2, 3.6 - d, 10.6, 1.1); limb(pants, 4.6, 8.2, 4.5 + d, 10.6, 1.1);
      fill(shoes, 3.0 - d, 10.7, 1.5, 0.75, 0.3); fill(shoes, 4.0 + d, 10.7, 1.5, 0.75, 0.3);
    } else {
      fill(pants, 2.65, 7.8, 1.15, 3.05); fill(pants, 4.2, 7.8, 1.15, 3.05);
      fill(shoes, 2.4, 10.75, 1.55, 0.75, 0.3); fill(shoes, 4.05, 10.75, 1.55, 0.75, 0.3);
    }
    fill(shirt, 2.4, 4.3, 3.2, 3.7, 0.7);
    const L = [2.55, 4.9], R = [5.45, 4.9];
    if (pose === 'stroll') {
      const d = up ? 0.7 : 0.1; limb(shirt, L[0], L[1], 2.1 + d, 7.1); hand(2.1 + d, 7.4); limb(shirt, R[0], R[1], 5.9 - d, 7.1); hand(5.9 - d, 7.4);
    } else if (pose === 'type') {
      limb(shirt, L[0], L[1], 2.2, 7.2); hand(2.2, 7.5);
      const at = [6.9, up ? 7.5 : 8.0]; limb(shirt, R[0], R[1], at[0], at[1]); hand(at[0], at[1]);
    } else if (pose === 'wave') {
      limb(shirt, L[0], L[1], 2.2, 7.2); hand(2.2, 7.5);
      const at = up ? [7.0, 2.3] : [6.5, 1.5]; limb(shirt, R[0], R[1], at[0], at[1]); hand(at[0], at[1]);
    } else {
      limb(shirt, L[0], L[1], 1.4, 1.5); hand(1.4, 1.4); limb(shirt, R[0], R[1], 6.6, 1.5); hand(6.6, 1.4);
    }
    fill(scarf, 2.4, 4.25, 3.2, 1.05, 0.3); fill(scarf, 4.6, 4.9, 0.95, 1.7, 0.2);
    if (!only) { g.strokeStyle = rgba(INK, 0.9); g.lineWidth = 0.22; g.strokeRect(2.4, 4.25, 3.2, 1.05); g.strokeRect(4.6, 4.9, 0.95, 1.7); }
    head(0, 0);
  };
  const [cv, g] = mk();
  for (const [dx, dy] of [[-0.5, 0], [0.5, 0], [0, -0.5], [0, 0.5], [-0.36, -0.36], [0.36, -0.36], [-0.36, 0.36], [0.36, 0.36]]) {
    g.save(); g.translate(dx, dy); figure(g, INK); g.restore();
  }
  if (rose) {
    const [tv, tg] = mk();
    figure(tg, null);
    tg.save(); tg.setTransform(1, 0, 0, 1, 0, 0); tg.globalCompositeOperation = 'source-atop'; tg.fillStyle = rgba(ROSE, 0.6); tg.fillRect(0, 0, Wc, Hc); tg.restore();
    g.save(); g.setTransform(1, 0, 0, 1, 0, 0); g.drawImage(tv, 0, 0, Wc, Hc); g.restore();
  } else figure(g, null);
  if (s.sprites.size > 300) s.sprites.clear();
  s.sprites.set(key, cv);
  return cv;
}
function propSprite(env, s) {
  if (s.prop) return s.prop;
  const u = s.g.u, Wc = Math.ceil(8 * u), k = Wc / 8, cv = env.makeCanvas(Wc, Wc), g = cv.getContext('2d');
  g.scale(k, k); g.translate(1, 1);
  const shapes = (ink) => {
    g.fillStyle = ink || '#8A6A45'; g.fillRect(0.7, 2.9, 4.6, 2.6);
    g.fillStyle = ink || '#9AA3B2'; g.fillRect(0.9, 2.3, 4.2, 0.6);
    g.fillStyle = ink || '#2A2F3A'; g.fillRect(1.5, 0.6, 3.0, 1.8);
  };
  for (const [dx, dy] of [[-0.5, 0], [0.5, 0], [0, -0.5], [0, 0.5]]) { g.save(); g.translate(dx, dy); shapes('#0B0D14'); g.restore(); }
  shapes(null);
  g.fillStyle = '#5E4630'; g.fillRect(0.7, 4.1, 4.6, 0.35);
  g.fillStyle = 'rgba(125, 211, 252, 0.95)'; g.fillRect(1.8, 0.9, 2.4, 1.2);
  return (s.prop = cv);
}

// where each agent stands: its tower's foot, then outward every `pitch`
function places(env, s, agents) {
  const g = s.g, n = agents.length, nT = Math.max(1, s.towers.length);
  const lo = env.x0, hi = env.x1;
  const pitchBase = g.ph * 0.95, pitch = n > 1 ? Math.min(pitchBase, (hi - lo) / (n - 1) * 0.985) : pitchBase;
  const placed = new Map(), turn = new Map();
  const tx = i => (s.towers.length ? s.towers[i % nT].cx : env.w / 2);
  const people = agents.map((a, i) => ({ a, i, t: s.own.get(a.id) || 0, k: 0 }));
  for (const p of people) { p.k = turn.get(p.t) || 0; turn.set(p.t, p.k + 1); }
  const atEnd = t => { const x = tx(t); return x < lo || x > hi ? 0 : 1; };
  people.sort((p, q) => (p.k - q.k) || (atEnd(p.t) - atEnd(q.t)) || (p.t - q.t) || (p.i - q.i));
  for (const p of people) {
    const off = p.k === 0 ? 0 : Math.ceil(p.k / 2) * pitch * (p.k % 2 ? -1 : 1);
    const tower = clamp(tx(p.t), lo, hi), want = clamp(tower + off, lo, hi), taken = [...placed.values()];
    const free = x => x >= lo - 1e-6 && x <= hi + 1e-6 && taken.every(v => Math.abs(v - x) >= pitch - 1e-6);
    const cand = [want, tower, lo, hi, ...taken.flatMap(v => [v - pitch, v + pitch])].filter(free);
    cand.sort((a, b) => (Math.abs(a - tower) - Math.abs(b - tower)) || (Math.abs(a - want) - Math.abs(b - want)) || a - b);
    placed.set(p.a.id, cand.length ? cand[0] : want);
  }
  return { placed, stagger: pitch < g.ph * 0.62 };
}

// ---------- the frame ----------
function phaseOf(env) {
  const d = env.sun ? env.sun.day : 0, gl = env.sun ? env.sun.glow : 0;
  return d > 0.75 ? 'day' : d < 0.2 && gl < 0.25 ? 'night' : 'dusk';
}
function burst(s, x, y, cols, n, speed) {
  for (let i = 0; i < n && s.parts.length < 400; i++) {
    const a = Math.random() * Math.PI * 2, v = speed * (0.35 + Math.random() * 0.65);
    s.parts.push({ x, y, vx: Math.cos(a) * v, vy: Math.sin(a) * v - speed * 0.15, life: 0.9 + Math.random() * 0.8, age: 0, c: cols[i % cols.length] });
  }
}
const FW = [[125, 211, 252], [244, 114, 182], [167, 139, 250], [94, 234, 212], [255, 255, 255]];
const FW_DONE = [GREEN, [167, 243, 208], [255, 255, 255], [125, 211, 252]];

function frame(ctx, s, env) {
  const { w, h, t } = env, { gy, qh, pb, zx, zy, ph, u } = s.g, au = env.audio || { level: 0, bass: 0, beat: 0, bands: new Float32Array(16) };
  const dt = Math.min(0.1, env.dt || 0.05), rest = env.rest || 0, night = (p => p !== 'day')(s.phase || 'night');
  // phase and its crossfade
  const want = phaseOf(env);
  if (!s.phase) { s.phase = want; s.fade = 1; }
  else if (want !== s.phase) { s.prev = s.phase; s.phase = want; s.fade = 0; }
  s.fade = Math.min(1, s.fade + dt / 1.6);
  const cur = scene(env, s, s.phase), prev = s.fade < 1 && s.prev ? scene(env, s, s.prev) : null, pal = cur.pal;
  const isDay = s.phase === 'day', hasStars = pal.stars > 0;
  const hh = env.clock ? env.clock.h + env.clock.m / 60 : 21, frac = clamp((hh - 6) / 12);
  s.spots = [];

  // sky
  const sky = (p, a) => {
    ctx.globalAlpha = a;
    const g = ctx.createLinearGradient(0, 0, 0, gy);
    for (const [k, c] of p.sky) g.addColorStop(k, rgba(c));
    ctx.fillStyle = g; ctx.fillRect(0, 0, w, gy + 2);
    if (p === PAL.night) {
      const hg = ctx.createLinearGradient(0, gy * 0.75, 0, gy);
      hg.addColorStop(0, 'rgba(173, 115, 144, 0)'); hg.addColorStop(0.7, 'rgba(173, 115, 144, 0.22)'); hg.addColorStop(1, 'rgba(232, 166, 124, 0.45)');
      ctx.fillStyle = hg; ctx.fillRect(0, gy * 0.75, w, gy * 0.25 + 2);
    }
    ctx.globalAlpha = 1;
  };
  sky(prev ? prev.pal : pal, 1);
  if (prev) sky(pal, s.fade);
  const fadeIn = prev ? s.fade : 1;
  // stars
  const sa = (prev ? mix(prev.pal.stars, pal.stars, s.fade) : pal.stars) * (1 - 0.35 * rest);
  if (sa > 0.01) {
    s.stars.forEach((grp, i) => {
      const a = sa * (0.55 + 0.45 * Math.sin(t * 1.3 / (0.7 + i * 0.35) + s.starPhase[i]));
      ctx.fillStyle = `rgba(255, 255, 255, ${a.toFixed(3)})`;
      ctx.beginPath(); for (const p of grp) { const z = p[2] * Math.max(1, h / 1000); ctx.rect(p[0], p[1], z, z); } ctx.fill();
    });
  }
  // the moon (night), the sun and clouds (day / dusk)
  if (s.phase === 'night' || (prev && prev.phase === 'night')) {
    const a = s.phase === 'night' ? fadeIn : 1 - fadeIn, m = s.moon, R = clamp(h * 0.032, 9, 46);
    if (a > 0.01) {
      ctx.globalAlpha = a;
      const mg = ctx.createRadialGradient(m.x, m.y, 0, m.x, m.y, R * 3.2);
      mg.addColorStop(0, 'rgba(248, 250, 252, 0.4)'); mg.addColorStop(1, 'rgba(248, 250, 252, 0)');
      ctx.fillStyle = mg; ctx.fillRect(m.x - R * 3.2, m.y - R * 3.2, R * 6.4, R * 6.4);
      ctx.save(); ctx.beginPath(); ctx.arc(m.x, m.y, R, 0, Math.PI * 2); ctx.clip();
      ctx.beginPath(); ctx.rect(m.x - R * 2, m.y - R * 2, R * 4, R * 4); ctx.arc(m.x + R * 0.44, m.y - R * 0.22, R * 0.94, 0, Math.PI * 2, true);
      ctx.fillStyle = '#F1F5F9'; ctx.fill(); ctx.restore();
      ctx.globalAlpha = 1;
    }
  }
  if (s.phase !== 'night') {
    const sx = w * (0.12 + 0.76 * frac), dusk = s.phase === 'dusk';
    const sy = dusk ? gy * 0.97 : gy * (0.86 - 0.72 * Math.sin(Math.PI * frac));
    const R = clamp(h * 0.03, 8, 40), a = fadeIn;
    const g = ctx.createRadialGradient(sx, sy, 0, sx, sy, R * (dusk ? 9 : 6));
    g.addColorStop(0, dusk ? 'rgba(255, 201, 138, 0.6)' : 'rgba(255, 243, 214, 0.55)'); g.addColorStop(1, 'rgba(255, 243, 214, 0)');
    ctx.globalAlpha = a; ctx.fillStyle = g; ctx.fillRect(sx - R * 9, sy - R * 9, R * 18, R * 18);
    if (!dusk) { ctx.fillStyle = 'rgb(255, 247, 226)'; ctx.beginPath(); ctx.arc(sx, sy, R, 0, Math.PI * 2); ctx.fill(); }
    ctx.globalAlpha = 1;
    if (!s.strip) for (const c of s.clouds) {
      const x = ((c.off + t * c.speed) % (w + c.cw * 2)) - c.cw;
      ctx.globalAlpha = (dusk ? 0.35 : 0.8) * a; ctx.drawImage(c.c, x, c.y, c.cw, c.chh);
    }
    ctx.globalAlpha = 1;
  }
  // a plane: 40 s of every 100
  if (!s.strip) {
    const cyc = (t + 90) % 100;
    if (cyc < 40) {
      const px = w + 30 - (w + 60) * (cyc / 40), py = gy * 0.16, L = clamp(w * 0.03, 22, 60);
      ctx.fillStyle = isDay ? 'rgba(66, 82, 110, 0.85)' : 'rgba(26, 31, 51, 0.9)';
      ctx.beginPath(); ctx.ellipse(px, py, L / 2, L * 0.07, 0, 0, Math.PI * 2); ctx.fill();
      if (!isDay && Math.floor(t * 1.4) % 3 === 0) { ctx.fillStyle = 'rgba(255, 59, 59, 0.95)'; ctx.beginPath(); ctx.arc(px - L * 0.4, py, Math.max(1.5, L * 0.05), 0, Math.PI * 2); ctx.fill(); }
    }
  }

  // the city (and the previous phase's under it while fading)
  if (prev) ctx.drawImage(prev.city, 0, 0, w, h);
  ctx.globalAlpha = fadeIn; ctx.drawImage(cur.city, 0, 0, w, h); ctx.globalAlpha = 1;

  // twinkle windows: each frame lights a third of them
  if (!isDay) {
    const f = Math.floor(t / 4) % 3;
    for (let k = 0; k < 3; k++) if (k === f) {
      ctx.fillStyle = rgba(pal.window, 0.85);
      ctx.beginPath(); for (const r of cur.tw[k]) ctx.rect(r[0], r[1], r[2], r[3]); ctx.fill();
    }
  }
  // the equaliser: band i lights the windows of its slice of the skyline up to its level
  const lvl = au.level || 0;
  if (lvl > 0.03 && au.bands) {
    const eq = eqLayer(env, s), maxH = 29 * zy, sw = Math.ceil(w / 16), sc = scratch(env, s, sw, Math.ceil(maxH) + 2);
    const sg = sc.getContext('2d');
    for (let i = 0; i < 16; i++) {
      const v = clamp((au.bands[i] || 0) * 1.3 + au.bass * 0.15 * (i < 4 ? 1 : 0));
      if (v < 0.04) continue;
      const hgt = Math.min(gy, v * maxH), x = Math.floor(i * w / 16);
      const col = EQC[Math.min(EQC.length - 1, Math.floor(i / 16 * EQC.length))];
      sg.globalCompositeOperation = 'source-over'; sg.clearRect(0, 0, sc.width, sc.height);
      sg.drawImage(eq, x, gy - hgt, sw, hgt, 0, 0, sw, hgt);
      sg.globalCompositeOperation = 'source-in'; sg.fillStyle = rgba(col); sg.fillRect(0, 0, sw, hgt);
      ctx.globalAlpha = (isDay ? 0.5 : 1) * clamp(lvl * 3 + 0.2);
      ctx.drawImage(sc, 0, 0, sw, hgt, x, gy - hgt, sw, hgt);
    }
    ctx.globalAlpha = 1;
  }
  // aircraft lights, two groups blinking out of step
  if (s.aviation.length && !isDay) {
    s.aviation.forEach((a, i) => {
      if (((t + (i % 2) * 0.9) % 1.8) > 0.26) return;
      const r = Math.max(2, zx * 0.4);
      const g = ctx.createRadialGradient(a.x, a.y, 0, a.x, a.y, r * 3);
      g.addColorStop(0, 'rgba(255, 59, 59, 0.9)'); g.addColorStop(1, 'rgba(255, 59, 59, 0)');
      ctx.fillStyle = g; ctx.fillRect(a.x - r * 3, a.y - r * 3, r * 6, r * 6);
    });
  }
  // Chicago's L: 11 s of every 83
  if (s.def.id === 'chicago') {
    const cyc = (t + 58) % 83;
    if (cyc < 11) {
      const x = -140 + (w + 290) * (cyc / 11), ty = gy - Math.max(4, zy * 0.5), cars = 6, cw = ph * 1.25;
      ctx.fillStyle = isDay ? 'rgba(86, 98, 124, 0.95)' : 'rgba(37, 44, 78, 0.95)'; ctx.fillRect(0, ty + ph * 0.12, w, 2);
      for (let k = 0; k < cars; k++) {
        const cx = x - k * (cw + 3);
        ctx.fillStyle = isDay ? '#526982' : '#41536c'; ctx.beginPath(); ctx.roundRect ? ctx.roundRect(cx, ty - ph * 0.3, cw, ph * 0.42, 3) : ctx.rect(cx, ty - ph * 0.3, cw, ph * 0.42); ctx.fill();
        ctx.fillStyle = isDay ? '#E4F3FF' : '#FFE39A';
        for (let q = 0; q < 4; q++) ctx.fillRect(cx + cw * (0.08 + q * 0.23), ty - ph * 0.22, cw * 0.14, ph * 0.12);
      }
    }
  }
  // Tokyo's Shinkansen: 3.4 s of every 53
  if (s.def.id === 'tokyo') {
    const cyc = (t + 44) % 53;
    if (cyc < 3.4) {
      const L = w * 0.17, x = w + L - (w + L * 2) * (cyc / 3.4), ty = gy - ph * 0.12;
      ctx.fillStyle = 'rgba(191, 216, 255, 0.35)'; ctx.fillRect(x, ty - ph * 0.05, L * 0.5, ph * 0.03);
      ctx.fillStyle = '#F2F6FF'; ctx.beginPath(); ctx.roundRect ? ctx.roundRect(x - L, ty - ph * 0.2, L, ph * 0.22, ph * 0.1) : ctx.rect(x - L, ty - ph * 0.2, L, ph * 0.22); ctx.fill();
      ctx.fillStyle = '#2B6BE0'; ctx.fillRect(x - L, ty - ph * 0.05, L, ph * 0.04);
    }
  }
  // Paris: the Eiffel Tower sparkles for five minutes on the hour, in the dark
  if (s.sparkle.length && s.phase === 'night' && env.clock && env.clock.m < 5) {
    for (const [x, y, gI] of s.sparkle) {
      const a = [0, 1, 0.15, 1, 0][Math.floor(((t * (2 + gI * 0.5) + gI * 0.21) % 1) * 4)] || 0.3;
      ctx.fillStyle = `rgba(255, 233, 168, ${(0.9 * a).toFixed(2)})`;
      ctx.beginPath(); ctx.arc(x, y, Math.max(1.2, zx * 0.18), 0, Math.PI * 2); ctx.fill();
    }
  }

  // whose landmark is whose: tower k belongs to computer k (with few computers each has several; with many they share)
  const agents = (env.agents || []).slice(0, 12), nT = Math.max(1, s.towers.length), ms = machinesOf(env), M = ms.length;
  const turn = new Map(); s.own = new Map();
  for (const a of agents) {
    const mine = [];
    for (let k = 0; k < nT; k++) if (k % M === a.mi) mine.push(k);
    const n = turn.get(a.mi) || 0; turn.set(a.mi, n + 1);
    s.own.set(a.id, mine.length ? mine[n % mine.length] : a.mi % nT);
  }
  // the landmarks: tint, lift cars, crown light per agent state
  const allDone = agents.length > 0 && agents.every(a => a.state === 'done');
  const levels = s.towers.map(() => ({ needs: 0, failed: 0, working: 0, done: 0, n: 0 }));
  if (s.towers.length) for (const a of agents) { const L = levels[s.own.get(a.id)]; L[a.state]++; L.n++; }
  s.signs = [];
  s.towers.forEach((tw, ti) => {
    const L = levels[ti];
    const lvlName = L.needs ? 'needs' : L.failed ? 'failed' : L.working ? 'working' : L.done ? 'done' : 'idle';
    const R = Math.max(5, zx * 0.7) * (1 + 0.45 * au.beat);
    let col = ms[ti % M].color, a = 1;
    const seed = ti * 0.27;
    if (ti < M && !s.strip) s.signs.push({ id: ms[ti].id, x: tw.cx, y: tw.top - R - 6 });
    if (lvlName === 'needs') { col = AMB; a = 0.35 + 0.65 * needsPulse(t, seed); }
    else if (lvlName === 'failed') { col = ROSE; a = 0.9; }
    else if (lvlName === 'done') { col = GREEN; a = 0.8; }
    else if (lvlName === 'working') { a = 0.55 + 0.4 * (0.5 + 0.5 * Math.sin(t * Math.PI / 0.7 + seed * 9)); }
    if (lvlName !== 'idle' && tw.path) {
      ctx.save(); ctx.clip(tw.path);
      const bx = tw.bx0 - 2, bw = tw.bx1 - tw.bx0 + 4, base = gy, top = tw.top - 4;
      if (lvlName === 'working') {
        const per = 5.5, ph0 = ((t / per) + seed) % 1, fillTop = base - (base - top) * ph0;
        ctx.fillStyle = rgba(col, 0.16 * a); ctx.fillRect(bx, fillTop, bw, base - fillTop);
        const g = ctx.createLinearGradient(0, fillTop - zy * 3, 0, fillTop + zy * 0.5);
        g.addColorStop(0, rgba(col, 0)); g.addColorStop(1, rgba(col, 0.55 * a));
        ctx.fillStyle = g; ctx.fillRect(bx, fillTop - zy * 3, bw, zy * 3.5);
        // a lift car per working agent
        const carW = Math.max(2, Math.min((tw.wx1 - tw.wx0) * 0.55, zx * 1.2));
        for (let k = 0; k < L.working; k++) {
          const sp = 0.5 + 0.5 * Math.sin((t / (7 + k * 1.3) + seed + k * 0.37) * Math.PI * 2);
          const cy = mix(base - zy * 2.2, tw.roof + zy * 0.5, sp * sp * (3 - 2 * sp));
          const cx = tw.cx - carW / 2 + (k - (L.working - 1) / 2) * carW * 1.3;
          ctx.fillStyle = 'rgba(224, 242, 254, 0.95)'; ctx.fillRect(cx, cy, carW, zy * 1.6);
          ctx.fillStyle = rgba(col, 0.35); ctx.fillRect(cx - carW * 0.4, cy - zy * 1.4, carW * 1.8, zy * 4.4);
        }
      } else {
        ctx.fillStyle = rgba(col, (lvlName === 'done' ? 0.2 : 0.22) * a); ctx.fillRect(bx, top, bw, base - top);
      }
      ctx.restore();
      ctx.strokeStyle = rgba(col, lvlName === 'working' ? 0.7 * a : a); ctx.lineWidth = Math.max(1.4, zx * 0.16); ctx.lineJoin = 'round';
      ctx.stroke(tw.path);
    }
    // the crown light
    const cy = tw.top, cx = tw.cx;
    let ca = 1;
    if (lvlName === 'idle') ca = ((t + ti * 0.43) % 1.6) < 0.26 ? 1 : 0.2;
    else if (lvlName === 'working') ca = 0.3 + 0.7 * (0.5 + 0.5 * Math.sin(t * Math.PI / 0.7 + seed * 9));
    else if (lvlName === 'needs') ca = 0.3 + 0.7 * needsPulse(t, seed);
    else if (lvlName === 'failed') ca = 1;
    const cc = lvlName === 'idle' ? [255, 59, 59] : col, rr = lvlName === 'idle' ? R * 0.7 : R * (lvlName === 'done' ? 1.0 : 1.2);
    const g = ctx.createRadialGradient(cx, cy, 0, cx, cy, rr * 3);
    g.addColorStop(0, rgba(cc, 0.9 * ca)); g.addColorStop(0.35, rgba(cc, 0.35 * ca)); g.addColorStop(1, rgba(cc, 0));
    ctx.fillStyle = g; ctx.fillRect(cx - rr * 3, cy - rr * 3, rr * 6, rr * 6);
    ctx.fillStyle = rgba(mixC(cc, WHITE, 0.5), ca); ctx.beginPath(); ctx.arc(cx, cy, rr * 0.35, 0, Math.PI * 2); ctx.fill();
  });

  // water: the skyline's reflection in strips that ripple, glints; then the promenade
  if (s.water) {
    const rh = h - pb, wg = ctx.createLinearGradient(0, pb, 0, h);
    wg.addColorStop(0, rgba(pal.water[0])); wg.addColorStop(1, rgba(pal.water[1]));
    const drawRefl = (sc, a) => {
      ctx.globalAlpha = a;
      const sh = Math.max(2, Math.round(rh / 64)), n = Math.ceil(rh / sh), amp0 = Math.max(1, w / 900);
      for (let j = 0; j < n; j++) {
        const y = j * sh, f = j / n, off = Math.sin(y * 0.05 + t * 1.1 + j * 0.3) * amp0 * (0.6 + 3.2 * f) * (1 + au.bass * 1.5);
        ctx.drawImage(sc.refl, 0, y, w, sh, off - 4, pb + y, w + 8, sh + 0.5);
      }
      ctx.globalAlpha = 1;
    };
    ctx.fillStyle = wg; ctx.fillRect(0, pb - 2, w, rh + 2);
    if (prev) drawRefl(prev, 1);
    drawRefl(cur, fadeIn);
    // glints
    ctx.fillStyle = rgba(pal.glint, pal.glintA);
    s.glints.forEach((grp, k) => {
      const a = (0.45 + 0.55 * Math.sin(t * 1.9 / (1 + k * 0.35) + k)) * (isDay ? 0.8 : 1) * (1 + au.level * 0.6);
      ctx.globalAlpha = clamp(a); const dx = Math.sin(t * 0.8 + k * 2) * 1.4;
      ctx.beginPath(); for (const q of grp) ctx.rect(q[0] + dx, q[1], q[2], Math.max(1, h / 700)); ctx.fill();
    });
    ctx.globalAlpha = 1;
    // a boat: 70 s of every 130
    if (!s.strip) {
      const cyc = (t + 118) % 130;
      if (cyc < 70) {
        const dir = hash(s.def.id) < 0.5 ? 1 : -1, bw = ph * 1.2, bx = dir > 0 ? -bw + (w + bw * 2) * (cyc / 70) : w + bw - (w + bw * 2) * (cyc / 70);
        const by = pb + rh * 0.3, bob = Math.sin(t * 1.6) * 1.2;
        ctx.fillStyle = isDay ? '#2B3858' : '#0B1020';
        ctx.beginPath(); ctx.moveTo(bx - bw / 2, by + bob); ctx.lineTo(bx + bw / 2, by + bob); ctx.lineTo(bx + bw * 0.4, by + bw * 0.16 + bob); ctx.lineTo(bx - bw * 0.36, by + bw * 0.16 + bob); ctx.closePath(); ctx.fill();
        ctx.fillStyle = isDay ? '#7F95B6' : '#2B3558'; ctx.fillRect(bx - bw * 0.18, by - bw * 0.14 + bob, bw * 0.36, bw * 0.15);
        if (!isDay) { ctx.fillStyle = 'rgb(255, 227, 154)'; ctx.fillRect(bx - bw * 0.12, by - bw * 0.1 + bob, bw * 0.08, bw * 0.07); ctx.fillRect(bx + bw * 0.04, by - bw * 0.1 + bob, bw * 0.08, bw * 0.07); }
        ctx.fillStyle = 'rgba(255, 255, 255, 0.25)'; ctx.fillRect(bx - dir * bw * 0.6 - (dir > 0 ? bw * 0.9 : 0), by + bw * 0.15 + bob, bw * 0.9, 1.5);
      }
    }
    if (prev) ctx.drawImage(prev.fore, 0, prev.foreY, w, prev.fore.height);
    ctx.globalAlpha = fadeIn; ctx.drawImage(cur.fore, 0, cur.foreY, w, cur.fore.height); ctx.globalAlpha = 1;
  } else {
    if (prev) ctx.drawImage(prev.fore, 0, gy, w, h - gy);
    ctx.globalAlpha = fadeIn; ctx.drawImage(cur.fore, 0, gy, w, h - gy); ctx.globalAlpha = 1;
    // cars on the road: lit lamps, one lane each way
    if (!s.strip) {
      const road0 = gy + qh, rd = h - road0, lanes = [road0 + rd * 0.3, road0 + rd * 0.72];
      for (let k = 0; k < 6; k++) {
        const dir = k % 2 ? -1 : 1, sp = (60 + hash(s.def.id + k) * 50) * (w / 1920 + 0.4), len = ph * (1.4 + (k % 3) * 0.3);
        const span = w + len * 4, p = ((t * sp * dir + k * span / 6) % span + span) % span, x = dir > 0 ? p - len * 2 : w + len * 2 - p;
        const y = lanes[k % 2], ch = ph * 0.34;
        ctx.fillStyle = isDay ? ['#7F95B6', '#586F96', '#A3B8D2'][k % 3] : 'rgba(20, 24, 44, 0.95)';
        ctx.beginPath(); ctx.roundRect ? ctx.roundRect(x - len / 2, y - ch, len, ch, ch * 0.3) : ctx.rect(x - len / 2, y - ch, len, ch); ctx.fill();
        ctx.beginPath(); ctx.roundRect ? ctx.roundRect(x - len * 0.28, y - ch * 1.55, len * 0.56, ch * 0.7, ch * 0.25) : ctx.rect(x - len * 0.28, y - ch * 1.55, len * 0.56, ch * 0.7); ctx.fill();
        ctx.fillStyle = 'rgba(0, 0, 0, 0.6)'; for (const o of [-0.3, 0.3]) { ctx.beginPath(); ctx.arc(x + len * o, y, ch * 0.28, 0, Math.PI * 2); ctx.fill(); }
        ctx.fillStyle = isDay ? ['#7F95B6', '#586F96', '#A3B8D2'][k % 3] : 'rgba(20, 24, 44, 0.95)';
        if (!isDay) {
          const hx0 = x + dir * len / 2, tx0 = x - dir * len / 2;
          const g = ctx.createRadialGradient(hx0, y - ch * 0.4, 0, hx0, y - ch * 0.4, ph * 0.45);
          g.addColorStop(0, 'rgba(255, 247, 226, 0.55)'); g.addColorStop(1, 'rgba(255, 247, 226, 0)');
          ctx.fillStyle = g; ctx.fillRect(hx0 - ph, y - ch * 0.4 - ph, ph * 2, ph * 2);
          ctx.fillStyle = 'rgb(255, 247, 226)'; ctx.fillRect(hx0 - dir * ph * 0.05, y - ch * 0.55, ph * 0.1, ch * 0.3);
          ctx.fillStyle = 'rgb(255, 80, 80)'; ctx.fillRect(tx0 - ph * 0.04, y - ch * 0.6, ph * 0.08, ch * 0.3);
        }
      }
    }
  }

  // taps: fireworks
  for (const tp of env.taps || []) burst(s, tp.x, tp.y, FW, 46, h * 0.18);
  // everything done: fireworks over the towers
  if (allDone && s.towers.length && t - s.lastFw > 1.5 / (1 - 0.5 * rest)) {
    s.lastFw = t; const tw = s.towers[Math.floor(Math.random() * s.towers.length)];
    burst(s, clamp(tw.cx + (Math.random() - 0.5) * 140, 20, w - 20), Math.max(20, tw.top - h * 0.05 - Math.random() * h * 0.08), FW_DONE, 44, h * 0.16);
  }

  // the people
  const lite = places(env, s, agents);
  const feet = s.g.feet, live = new Set();
  const order = agents.map((a, i) => ({ a, i }));
  for (const { a, i } of order) {
    live.add(a.id);
    let p = s.people.get(a.id);
    const tx = lite.placed.get(a.id), ty = feet + (lite.stagger && i % 2 ? Math.round(qh * 0.18) : 0);
    if (!p) { p = { x: tx, y: ty }; s.people.set(a.id, p); }
    else if (a.state !== 'failed') {
      const dx = tx - p.x, step = 150 * (w / 1920 + 0.3) * dt;
      p.x += Math.abs(dx) <= step ? dx : Math.sign(dx) * step; p.y += (ty - p.y) * Math.min(1, dt * 6);
    }
  }
  for (const id of [...s.people.keys()]) if (!live.has(id)) s.people.delete(id);
  // at rest: the idle ones stroll along the front, behind the others
  if (!s.strip) for (const [i, a] of (env.idle || []).entries()) {
    const seed = hash(a.id), span = env.x1 - env.x0, k = (((t * w * 0.011) / span + (i + 0.3 * seed) * 2 / env.idle.length) % 2 + 2) % 2, dir = k < 1 ? 1 : -1, q = 0.86;
    const x = env.x0 + (k < 1 ? k : 2 - k) * span, y = feet - qh * 0.3, frame = Math.floor(t / 0.42 + seed * 7) % 2;
    const spr = sprite(env, s, a, 'stroll', frame, SCARF[Math.floor(hash(a.id + 'c') * SCARF.length)], false);
    ctx.save(); ctx.globalAlpha = 0.72; ctx.translate(x, y); ctx.scale(dir * q, q); ctx.drawImage(spr, -5 * u, -13 * u, Math.ceil(10 * u), Math.ceil(14 * u)); ctx.restore();
    s.spots.push({ id: a.id, x, y: y - 6 * u, r: Math.max(16, u * 5) });
  }
  const draw = order.map(o => ({ ...o, p: s.people.get(o.a.id) })).sort((q, r) => q.p.y - r.p.y || q.i - r.i);
  for (const { a, i, p } of draw) {
    const seed = hash(a.id), st = a.state;
    const pose = st === 'needs' ? 'wave' : st === 'done' ? 'cheer' : st === 'failed' ? 'slump' : 'type';
    const frame = st === 'failed' ? 0 : st === 'done' ? 1 : Math.floor(t / (st === 'needs' ? 0.25 : 0.35) + seed * 7) % 2;
    const scarf = SCARF[Math.floor(hash(a.id + 'c') * SCARF.length)];
    const spr = sprite(env, s, a, pose, frame, scarf, st === 'failed');
    const Wc = Math.ceil(10 * u), Hc = Math.ceil(14 * u), k = Wc / 10;
    if (st === 'needs') {
      const pu = needsPulse(t, seed), g = ctx.createRadialGradient(p.x, p.y - 6 * u, 0, p.x, p.y - 6 * u, 9 * u);
      g.addColorStop(0, `rgba(255, 176, 32, ${(0.12 + 0.3 * pu).toFixed(3)})`); g.addColorStop(1, 'rgba(255, 176, 32, 0)');
      ctx.fillStyle = g; ctx.fillRect(p.x - 9 * u, p.y - 15 * u, 18 * u, 18 * u);
    }
    // a soft shadow on the ground
    ctx.fillStyle = 'rgba(0, 0, 0, 0.28)'; ctx.beginPath(); ctx.ellipse(p.x, p.y, 3.6 * u, 0.7 * u, 0, 0, Math.PI * 2); ctx.fill();
    if (st === 'working') ctx.drawImage(propSprite(env, s), p.x + 6.4 * u - Wc * 0.4, p.y - 7 * u, Math.ceil(8 * u), Math.ceil(8 * u));
    ctx.drawImage(spr, p.x - 5 * u, p.y - 13 * u, Wc, Hc);
    if (st !== 'working') {
      const br = u * 2.4 * (st === 'needs' ? 1 + 0.25 * needsPulse(t, seed) : 1);
      drawBadge(ctx, st, p.x, p.y - 12 * u - br * 0.7, br, a.color);
    }
    s.spots.push({ id: a.id, x: p.x, y: p.y - 6 * u, r: Math.max(18, u * 6.5) });
  }

  // particles
  s.parts = s.parts.filter(q => (q.age += dt) < q.life);
  for (const q of s.parts) {
    q.vy += h * 0.14 * dt; q.vx *= 0.985; q.x += q.vx * dt; q.y += q.vy * dt;
    const k = 1 - q.age / q.life, z = Math.max(1.5, h / 450);
    ctx.fillStyle = rgba(q.c, k); ctx.fillRect(q.x - z / 2, q.y - z / 2, z, z);
  }
  // music: the crowns and sky pulse faintly on the beat
  if (au.beat > 0.05 && !isDay) { ctx.fillStyle = `rgba(160, 190, 255, ${(0.035 * au.beat).toFixed(3)})`; ctx.fillRect(0, 0, w, gy); }
  // the OpenStreetMap credit (ODbL)
  ctx.font = `${Math.round(clamp(h * 0.011, 9, 13))}px system-ui, sans-serif`; ctx.textAlign = 'right'; ctx.textBaseline = 'alphabetic';
  ctx.fillStyle = 'rgba(255, 255, 255, 0.42)';
  ctx.fillText(CREDIT, w - 8, h - 5); ctx.textAlign = 'left';
  // a little dimmer at rest
  if (rest > 0.01) { ctx.fillStyle = `rgba(0, 0, 0, ${(0.25 * rest).toFixed(3)})`; ctx.fillRect(0, 0, w, h); }
}
