// LIVING POND: real artificial life under your agents (the life itself is in ../life.js; this file only draws it).
// Every computer is a lily pad, every agent a big creature that lives by its pad. A working agent swims and sheds food, so
// the wild creatures gather where work gets done. A waiting one stops, turns amber and sheds nothing: its corner goes
// hungry until you answer. A finished one throws a feast and lays an egg: a child with its looks and the brain of the
// nearest grown creature. A failed one is rose and still. Glowing food is good right now, dull food is bad, and every few minutes that
// turns around. The card in the corner shows one creature: its DNA, coloured by the parent each gene came from (white: a
// new mutation), and its brain at work. Tap a creature to see its card, the water to drop food, the double arrow to let
// time run faster. The pond is kept in this browser and goes on where it stopped.
import { clamp, mix, hash, rgba, machinesOf, needsPulse, drawBadge, drawZzz } from '../engine.js';
import { Life, GENE, GENES, BODY, IN, HID, OUT, TICK, traitsOf, randomGenome, nameOf } from '../life.js';

const KEEP = 'otherworld.pond', HOLD = 'otherworld.pond.tab', TAU = Math.PI * 2, SPEEDS = [1, 8, 60];
const me = Math.random().toString(36).slice(2);
let pond = null, saved = 0, holding = false, left = false;
const dna = new Map();
let wildId = 0, chosenAt = -1e9, speed = 0;
// what the picture on the screen needs: the painted water, and where each body bends. Set at the start of every frame
let art = null, views = null;

function kept() { try { return Life.load(JSON.parse(localStorage.getItem(KEEP) || 'null')); } catch { return null; } }
function wake(w, h) { return (pond ? Life.load(pond.save()) : kept()) || new Life({ w, h, seed: Math.floor(Math.random() * 4294967295) }); }
function open(w, h) {
  if (!pond) {
    pond = wake(w, h); holding = hold(); saved = performance.now();
    globalThis.addEventListener?.('pagehide', () => { keep(); left = true; if (holding) { holding = false; try { localStorage.removeItem(HOLD); } catch { /* nothing kept, nothing to let go */ } } });
    globalThis.addEventListener?.('pageshow', () => { left = false; });
    globalThis.document?.addEventListener('visibilitychange', () => { if (document.hidden) keep(); });   // a phone may never say pagehide
  }
  return pond;
}
// One pond per browser, and one tab at a time keeps it. Another tab shows a copy, saves nothing, and takes over once the
// first has said nothing for a minute.
function hold() {
  try {
    const [who, at] = (localStorage.getItem(HOLD) || '').split(' '), now = Date.now();
    if (who && who !== me && Math.abs(now - at) < 60000) return false;
    localStorage.setItem(HOLD, `${me} ${now}`);
    return true;
  } catch { return false; }                          // a private window keeps nothing
}
function keep() {
  if (left) return;
  const had = holding;
  holding = hold();
  if (!holding) return;
  if (!had) { const other = kept(); if (other && other.time > pond.time) { pond = other; return; } }   // the one that lived longer goes on
  try { localStorage.setItem(KEEP, JSON.stringify(pond.save())); } catch { /* the storage is full: it lives on, unsaved */ }
}

// the looks of an agent: its maker gives the build, its name the details, its computer the colour
function dnaOf(a) {
  const key = `${a.id}/${a.color}`;
  let g = dna.get(key);
  if (!g) {
    const build = randomGenome(Math.floor(hash('build ' + a.provider) * 4294967295)), own = randomGenome(Math.floor(hash(a.name + a.id) * 4294967295));
    g = build.map((v, i) => clamp(v * 0.65 + own[i] * 0.5, -1, 1));
    g[GENE.hue] = clamp((hueOf(a.color) - 78) / 125 - 1, -1, 1); g[GENE.hue2] = clamp(g[GENE.hue2] * 0.4, -1, 1);
    g[GENE.length] = clamp(0.35 + g[GENE.length] * 0.5, -1, 1); g[GENE.size] = 0; g[GENE.finPairs] = Math.max(-0.2, g[GENE.finPairs]); g[GENE.fin] = Math.max(0.1, g[GENE.fin]);
    if (dna.size > 80) dna.clear();
    dna.set(key, g);
  }
  return g;
}
function hueOf([r, g, b]) {
  const mx = Math.max(r, g, b), mn = Math.min(r, g, b), d = mx - mn;
  if (d < 20) return 205;
  const h = mx === r ? ((g - b) / d) % 6 : mx === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return (h * 60 + 360) % 360;
}

// ---------- what does not move ----------
function paint(env) {
  const { w, h } = env, k = Math.min(1, 1400 / Math.max(w, h)), bed = env.makeCanvas(w * k, h * k), g = bed.getContext('2d');
  g.scale(k, k);
  const deep = g.createRadialGradient(w * 0.5, h * 0.42, 0, w * 0.5, h * 0.5, Math.max(w, h) * 0.66);
  deep.addColorStop(0, '#0C3A46'); deep.addColorStop(0.45, '#082632'); deep.addColorStop(0.8, '#051620'); deep.addColorStop(1, '#030B12');
  g.fillStyle = deep; g.fillRect(0, 0, w, h);
  // the bed: soft stones, darker towards the edge
  let s = 7; const r = () => (s = (s * 16807) % 2147483647) / 2147483647;
  for (let i = 0; i < 190; i++) {
    const x = r() * w, y = r() * h, q = (6 + 34 * r() * r()) * Math.min(w, h) / 700, e = Math.hypot(x / w - 0.5, y / h - 0.5);
    g.fillStyle = `rgba(${18 + 20 * r() | 0}, ${58 + 30 * r() | 0}, ${66 + 26 * r() | 0}, ${0.05 + 0.13 * e})`;
    g.beginPath(); g.ellipse(x, y, q, q * (0.6 + 0.35 * r()), r() * 3, 0, TAU); g.fill();
  }
  // light on the water, as the sun draws it on the bed of a pool: bright where two cells meet. Drawn once, then moved.
  const N = 256, net = env.makeCanvas(N, N), n = net.getContext('2d'), img = n.createImageData(N, N), cell = Array.from({ length: 22 }, () => [r() * N, r() * N]);
  for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
    const wx = x + 9 * Math.sin(y / N * TAU * 2) + 5 * Math.sin(x / N * TAU * 3), wy = y + 9 * Math.sin(x / N * TAU * 2 + 1) + 5 * Math.sin(y / N * TAU * 3);
    let d1 = 1e9, d2 = 1e9;
    for (const c of cell) { let dx = Math.abs(wx - c[0]) % N, dy = Math.abs(wy - c[1]) % N; if (dx > N / 2) dx = N - dx; if (dy > N / 2) dy = N - dy; const d = dx * dx + dy * dy; if (d < d1) { d2 = d1; d1 = d; } else if (d < d2) d2 = d; }
    const edge = Math.sqrt(d2) - Math.sqrt(d1), v = Math.exp(-edge * 0.42) * 0.62 + Math.exp(-edge * 0.09) * 0.2, o = (y * N + x) * 4;
    img.data[o] = 158; img.data[o + 1] = 240; img.data[o + 2] = 236; img.data[o + 3] = 255 * v;
  }
  n.putImageData(img, 0, 0);
  // one soft glow per colour of the wheel
  const glow = [];
  for (let i = 0; i < 26; i++) {
    const c = env.makeCanvas(64, 64), q = c.getContext('2d'), f = q.createRadialGradient(32, 32, 0, 32, 32, 32), hue = 78 + i * 10;
    f.addColorStop(0, `hsla(${hue}, 95%, 66%, 0.62)`); f.addColorStop(0.35, `hsla(${hue}, 95%, 58%, 0.22)`); f.addColorStop(1, `hsla(${hue}, 95%, 50%, 0)`);
    q.fillStyle = f; q.fillRect(0, 0, 64, 64); glow.push(c);
  }
  const crumb = env.makeCanvas(48, 48), q = crumb.getContext('2d'), f = q.createRadialGradient(24, 24, 0, 24, 24, 24);
  f.addColorStop(0, 'rgba(226, 255, 240, 0.85)'); f.addColorStop(0.2, 'rgba(150, 255, 214, 0.38)'); f.addColorStop(1, 'rgba(110, 240, 200, 0)');
  q.fillStyle = f; q.fillRect(0, 0, 48, 48);
  return { bed, net: g.createPattern(net, 'repeat'), glow, crumb };
}
function drawPad(env, color, r) {   // a lily pad with one closed flower in its computer's colour
  const c = env.makeCanvas(r * 2.5, r * 2.5), g = c.getContext('2d'), k = c.width / 2;
  g.translate(k, k);
  g.fillStyle = 'rgba(0, 0, 0, 0.32)'; g.beginPath(); g.ellipse(r * 0.07, r * 0.12, r * 1.02, r * 0.98, 0, 0, TAU); g.fill();
  const leaf = g.createRadialGradient(-r * 0.2, -r * 0.25, r * 0.1, 0, 0, r);
  leaf.addColorStop(0, '#2C8A5E'); leaf.addColorStop(0.7, '#1C6547'); leaf.addColorStop(1, '#124434');
  g.fillStyle = leaf; g.beginPath(); g.moveTo(0, 0); g.arc(0, 0, r, 0.36, TAU - 0.12); g.closePath(); g.fill();
  g.strokeStyle = 'rgba(160, 235, 190, 0.28)'; g.lineWidth = Math.max(1, r * 0.022);
  for (let i = 0; i < 11; i++) { const a = 0.6 + i * 0.5; g.beginPath(); g.moveTo(0, 0); g.quadraticCurveTo(Math.cos(a + 0.09) * r * 0.5, Math.sin(a + 0.09) * r * 0.5, Math.cos(a) * r * 0.93, Math.sin(a) * r * 0.93); g.stroke(); }
  g.strokeStyle = rgba(color, 0.75); g.lineWidth = Math.max(1.5, r * 0.045); g.beginPath(); g.arc(0, 0, r * 0.975, 0.36, TAU - 0.12); g.stroke();
  for (let ring = 0; ring < 2; ring++) for (let i = 0; i < 8 - ring * 2; i++) {
    g.save(); g.rotate(i / (8 - ring * 2) * TAU + ring * 0.4); g.fillStyle = rgba(ring ? [255, 255, 255] : color, ring ? 0.85 : 0.9);
    g.beginPath(); g.ellipse(r * (0.17 - ring * 0.06), 0, r * (0.17 - ring * 0.06), r * 0.075, 0, 0, TAU); g.fill(); g.restore();
  }
  return c;
}

// ---------- one creature ----------
// the head leads, every next piece of the body follows the one before it
function follow(key, x, y, dir, n, gap) {
  let v = views.get(key);
  if (!v || v.n !== n) {
    v = { n, x: new Float32Array(n), y: new Float32Array(n), beat: Math.random() * 9, seen: 0 };
    for (let i = 0; i < n; i++) { v.x[i] = x - Math.cos(dir) * gap * i; v.y[i] = y - Math.sin(dir) * gap * i; }
    views.set(key, v);
  }
  v.x[0] = x; v.y[0] = y; v.x[1] = x - Math.cos(dir) * gap; v.y[1] = y - Math.sin(dir) * gap;
  for (let i = 2; i < n; i++) {
    let dx = v.x[i] - v.x[i - 1], dy = v.y[i] - v.y[i - 1];
    // a body does not fold: lean a little towards straight behind the piece before
    dx += (v.x[i - 1] - v.x[i - 2]) * 0.18; dy += (v.y[i - 1] - v.y[i - 2]) * 0.18;
    const d = Math.hypot(dx, dy) || 1;
    v.x[i] = v.x[i - 1] + dx / d * gap; v.y[i] = v.y[i - 1] + dy / d * gap;
  }
  return v;
}
const LX = new Float32Array(16), LY = new Float32Array(16), RX = new Float32Array(16), RY = new Float32Array(16), PX = new Float32Array(16), PY = new Float32Array(16), NX = new Float32Array(16), NY = new Float32Array(16), RR = new Float32Array(16);

// opt: dir, gaze [x, y], move 0..1 how hard it swims, tone: '' | 'needs' | 'failed' | 'sleep', alpha, bite 0..1, sick 0..1, mind 0..1
function drawCreature(ctx, g, t, v, s, time, opt) {
  const n = v.n, still = opt.tone === 'failed', rose = still, amber = opt.tone === 'needs', asleep = opt.tone === 'sleep';
  const u = i => (g[i] + 1) / 2, front = u(GENE.front), middle = u(GENE.middle), back = u(GENE.back);
  const beat = v.beat, swing = still ? 0 : (0.25 + 0.75 * opt.move) * s * t.size * 1.5;
  for (let i = 0; i < n; i++) {
    const a = Math.max(0, i - 1), b = Math.min(n - 1, i + 1), dx = v.x[a] - v.x[b], dy = v.y[a] - v.y[b], d = Math.hypot(dx, dy) || 1;
    NX[i] = -dy / d; NY[i] = dx / d;
    const p = i / (n - 1), off = Math.sin(beat - i * 0.85) * swing * p * p * 1.5;
    PX[i] = v.x[i] + NX[i] * off; PY[i] = v.y[i] + NY[i] * off;
    const shape = p < 0.5 ? mix(front, middle, p * 2) : mix(middle, back, p * 2 - 1), taper = Math.min(1, 0.62 + p * 3) * Math.pow(1 - p * 0.93, 0.62);
    RR[i] = s * t.size * (1.5 + 3.5 * shape) * taper;
    LX[i] = PX[i] + NX[i] * RR[i]; LY[i] = PY[i] + NY[i] * RR[i]; RX[i] = PX[i] - NX[i] * RR[i]; RY[i] = PY[i] - NY[i] * RR[i];
  }
  const dirX = Math.cos(opt.dir), dirY = Math.sin(opt.dir);
  const sat = rose ? 82 : amber ? 96 : asleep ? 34 : 62 + 30 * t.light, li = (asleep ? 56 : 50 + 14 * t.light);
  const h1 = rose ? 351 : amber ? 40 : t.hue, h2 = rose ? 345 : amber ? 44 : t.hue2, A = opt.alpha;
  const c1 = (l, a) => `hsla(${h1}, ${sat}%, ${li + l}%, ${a * A})`, c2 = (l, a) => `hsla(${h2}, ${sat}%, ${li + l}%, ${a * A})`;
  // its glow
  if (!asleep) {
    const q = s * t.size * (10 + n * 1.5) * (1 + 0.08 * Math.sin(time * 2 + v.beat * 0.1)), mid = n >> 1;
    ctx.globalCompositeOperation = 'lighter'; ctx.globalAlpha = A * (amber || rose ? 0 : 0.55);
    if (!amber && !rose) ctx.drawImage(art.glow[clamp(Math.round((h1 - 78) / 10), 0, 25)], PX[mid] - q, PY[mid] - q, q * 2, q * 2);
    ctx.globalCompositeOperation = 'source-over'; ctx.globalAlpha = 1;
  }
  // tail
  const e = n - 1, tx = PX[e] - PX[e - 1], ty = PY[e] - PY[e - 1], td = Math.hypot(tx, ty) || 1, ax = tx / td, ay = ty / td, T = s * t.size * (3 + 13 * t.tail), sway = still ? 0 : Math.sin(beat - n * 0.85) * 0.5;
  const kind = Math.floor(3.999 * u(GENE.tailKind));
  ctx.fillStyle = c2(4, 0.55); ctx.strokeStyle = c2(16, 0.7); ctx.lineCap = 'round'; ctx.lineJoin = 'round'; ctx.lineWidth = Math.max(0.8, s * 0.7);
  const tip = (a, len) => { const c = Math.cos(a + sway), d = Math.sin(a + sway); return [PX[e] + (ax * c - ay * d) * len, PY[e] + (ay * c + ax * d) * len]; };
  ctx.beginPath();
  if (kind === 0) { const a = tip(0.62, T), b = tip(-0.62, T), m = tip(0, T * 1.12); ctx.moveTo(PX[e], PY[e]); ctx.lineTo(a[0], a[1]); ctx.quadraticCurveTo(m[0], m[1], b[0], b[1]); ctx.closePath(); ctx.fill(); }
  else if (kind === 1) { const a = tip(0.5, T * 1.15), b = tip(-0.5, T * 1.15), m = tip(0, T * 0.42); ctx.moveTo(PX[e], PY[e]); ctx.lineTo(a[0], a[1]); ctx.lineTo(m[0], m[1]); ctx.lineTo(b[0], b[1]); ctx.closePath(); ctx.fill(); }
  else for (let i = 0; i < (kind === 2 ? 1 : 3); i++) { const o = kind === 2 ? 0 : (i - 1) * 0.42, a = tip(o + sway * 0.6, T * 0.8), b = tip(o - sway * 0.9, T * 1.5); ctx.moveTo(PX[e], PY[e]); ctx.quadraticCurveTo(a[0], a[1], b[0], b[1]); }
  ctx.stroke();
  // fins, a pair at a time
  if (t.fins) {
    ctx.fillStyle = c2(2, 0.42); ctx.strokeStyle = c2(18, 0.5); ctx.lineWidth = Math.max(0.6, s * 0.45);
    const len = s * t.size * (4 + 12 * u(GENE.fin)), sweep = 0.5 + 1.3 * u(GENE.finSweep);
    ctx.beginPath();
    for (let f = 0; f < t.fins; f++) {
      const i = clamp(Math.round(1 + (f + 0.5) * (n - 2.4) / t.fins), 1, n - 1), flap = still ? 0.15 : Math.sin(beat * 0.9 - f * 0.9) * 0.34 * (0.4 + 0.6 * opt.move), q = len * (1 - 0.13 * f);
      const next = Math.min(n - 1, i + 1), bx = PX[next] - PX[i - 1], by = PY[next] - PY[i - 1], bd = Math.hypot(bx, by) || 1, ca = Math.cos(sweep + flap), sa = Math.sin(sweep + flap);
      for (const side of [1, -1]) {
        const X = side > 0 ? LX : RX, Y = side > 0 ? LY : RY, ox = NX[i] * side, oy = NY[i] * side;       // outwards
        const kx = ox * ca + bx / bd * sa, ky = oy * ca + by / bd * sa;                                    // to the tip: out and back
        ctx.moveTo(X[i] - ox * RR[i] * 0.4, Y[i] - oy * RR[i] * 0.4);
        ctx.quadraticCurveTo(X[i] + ox * q * 0.55, Y[i] + oy * q * 0.55, X[i] + kx * q, Y[i] + ky * q);
        ctx.quadraticCurveTo(X[i] + kx * q * 0.45, Y[i] + ky * q * 0.45, X[next], Y[next]);
      }
    }
    ctx.fill(); ctx.stroke();
  }
  // feelers: its two noses
  const W = s * t.whisker * t.size * 0.8, wig = still ? 0 : Math.sin(beat * 0.6) * 0.12;
  ctx.strokeStyle = c1(22, 0.7); ctx.lineWidth = Math.max(0.7, s * 0.5); ctx.beginPath();
  const ends = [];
  for (const side of [1, -1]) {
    const a = opt.dir + side * (t.nose + wig * side), ex = PX[0] + Math.cos(a) * W, ey = PY[0] + Math.sin(a) * W;
    ctx.moveTo(PX[0] + dirX * RR[0] * 0.6, PY[0] + dirY * RR[0] * 0.6); ctx.quadraticCurveTo(PX[0] + Math.cos(opt.dir + side * 0.2) * W * 0.6, PY[0] + Math.sin(opt.dir + side * 0.2) * W * 0.6, ex, ey); ends.push(ex, ey);
  }
  ctx.stroke(); ctx.fillStyle = c1(30, 0.95);
  ctx.beginPath(); for (let i = 0; i < 4; i += 2) { ctx.moveTo(ends[i] + s, ends[i + 1]); ctx.arc(ends[i], ends[i + 1], Math.max(0.8, s * 0.75), 0, TAU); } ctx.fill();
  // body
  const skin = ctx.createLinearGradient(PX[0], PY[0], PX[e], PY[e]);
  skin.addColorStop(0, c1(12, 0.96)); skin.addColorStop(0.55, c1(-4, 0.88)); skin.addColorStop(1, c2(0, 0.8));
  ctx.fillStyle = skin; ctx.strokeStyle = c1(28, 0.85); ctx.lineWidth = Math.max(0.8, s * 0.65);
  ctx.beginPath(); ctx.moveTo(PX[0] + dirX * RR[0], PY[0] + dirY * RR[0]);
  ctx.quadraticCurveTo(LX[0] + dirX * RR[0] * 0.8, LY[0] + dirY * RR[0] * 0.8, LX[0], LY[0]);
  for (let i = 0; i < e; i++) ctx.quadraticCurveTo(LX[i], LY[i], (LX[i] + LX[i + 1]) / 2, (LY[i] + LY[i + 1]) / 2);
  ctx.quadraticCurveTo(LX[e], LY[e], PX[e] + ax * RR[e], PY[e] + ay * RR[e]); ctx.quadraticCurveTo(RX[e], RY[e], (RX[e] + RX[e - 1]) / 2, (RY[e] + RY[e - 1]) / 2);
  for (let i = e - 1; i > 0; i--) ctx.quadraticCurveTo(RX[i], RY[i], (RX[i] + RX[i - 1]) / 2, (RY[i] + RY[i - 1]) / 2);
  ctx.quadraticCurveTo(RX[0], RY[0], RX[0], RY[0]); ctx.quadraticCurveTo(RX[0] + dirX * RR[0] * 0.8, RY[0] + dirY * RR[0] * 0.8, PX[0] + dirX * RR[0], PY[0] + dirY * RR[0]);
  ctx.closePath(); ctx.fill(); ctx.stroke();
  // its coat
  const every = t.marks > 0.6 ? 1 : 2;
  if (t.pattern === 1) { ctx.strokeStyle = c2(-22, 0.6); ctx.lineWidth = Math.max(0.8, s * t.size * (0.7 + t.marks)); ctx.beginPath(); for (let i = 1; i < e; i += every) { ctx.moveTo(mix(PX[i], LX[i], 0.82), mix(PY[i], LY[i], 0.82)); ctx.lineTo(mix(PX[i], RX[i], 0.82), mix(PY[i], RY[i], 0.82)); } ctx.stroke(); }
  else if (t.pattern === 2) { ctx.fillStyle = c2(20, 0.75); ctx.beginPath(); for (let i = 1; i < e; i += every) for (const side of [LX, RX]) { const q = side === LX ? LY : RY, x = mix(PX[i], side[i], 0.5), y = mix(PY[i], q[i], 0.5), r = RR[i] * 0.24; ctx.moveTo(x + r, y); ctx.arc(x, y, r, 0, TAU); } ctx.fill(); }
  else if (t.pattern === 3) { for (let i = 1; i < e; i += every) { ctx.fillStyle = `rgba(240, 255, 250, ${A * (still ? 0.4 : 0.35 + 0.55 * Math.max(0, Math.sin(time * 3.2 - i * 0.8 + v.beat * 0.05)))})`; ctx.beginPath(); ctx.arc(PX[i], PY[i], RR[i] * 0.26, 0, TAU); ctx.fill(); } }
  // the brain, brighter while it is busy
  if (!asleep && !rose) { ctx.fillStyle = `rgba(255, 255, 255, ${A * (0.12 + 0.5 * opt.mind)})`; ctx.beginPath(); ctx.arc(mix(PX[0], PX[1], 0.75), mix(PY[0], PY[1], 0.75), RR[0] * 0.46, 0, TAU); ctx.fill(); }
  // eyes
  const er = s * t.size * (0.85 + 1.25 * t.eye), gx = opt.gaze ? opt.gaze[0] - PX[0] : dirX, gy = opt.gaze ? opt.gaze[1] - PY[0] : dirY, gd = Math.hypot(gx, gy) || 1;
  for (let i = 0; i < t.eyes; i++) {
    const p = i === 0 ? 0.25 : -0.45 * i, spread = RR[0] * (0.62 + 0.1 * i), r = er * (1 - 0.28 * i);
    for (const side of [1, -1]) {
      const x = PX[0] + dirX * RR[0] * p - dirY * spread * side, y = PY[0] + dirY * RR[0] * p + dirX * spread * side;
      if (asleep) { ctx.strokeStyle = `rgba(220, 235, 245, ${A * 0.8})`; ctx.lineWidth = Math.max(0.8, s * 0.5); ctx.beginPath(); ctx.arc(x, y, r * 0.8, 0.2, Math.PI - 0.2); ctx.stroke(); continue; }
      ctx.fillStyle = `rgba(250, 253, 255, ${A})`; ctx.beginPath(); ctx.arc(x, y, r, 0, TAU); ctx.fill();
      ctx.fillStyle = `rgba(6, 12, 20, ${A})`; ctx.beginPath(); ctx.arc(x + gx / gd * r * 0.38, y + gy / gd * r * 0.38, r * 0.55, 0, TAU); ctx.fill();
    }
  }
  if (opt.bite > 0) { ctx.strokeStyle = `rgba(190, 255, 226, ${A * opt.bite * 0.9})`; ctx.lineWidth = Math.max(1, s * 0.8); ctx.beginPath(); ctx.arc(PX[0] + dirX * RR[0], PY[0] + dirY * RR[0], s * t.size * (3 + 9 * (1 - opt.bite)), 0, TAU); ctx.stroke(); }
  return RR[0];
}

// ---------- the world ----------
export default {
  id: 'pond', name: 'Living pond', accent: [94, 234, 212], strip: true,
  init(env) {
    const aspect = env.w / env.h, W = clamp(Math.sqrt(560000 * aspect), 560, 1700), H = W / aspect, p = env.preview ? wake(W, H) : open(W, H);
    p.resize(W, H);
    const S = env.w / W, ms = machinesOf(env), n = ms.length, tall = aspect < 0.9, strip = aspect > 3;
    const top = (env.y0 || 0) / S, x0 = env.x0 / S, x1 = env.x1 / S, y1 = (env.y1 || env.h) / S, room = y1 - top, wide = x1 - x0;
    // a lily pad per computer, spread out so that nobody's agents get in the way of another's
    const cols = tall ? (n > 3 ? 2 : 1) : strip ? n : n <= 3 ? n : Math.ceil(n / 2), rows = Math.ceil(n / cols), pads = [];
    const R = clamp(Math.min(wide / cols, room / rows * 1.25) * 0.17, 24, 62);
    for (let i = 0; i < n; i++) {
      const row = Math.floor(i / cols), inRow = Math.min(cols, n - row * cols), col = i % cols, odd = (i % 2 ? 1 : -1) * (rows === 1 && inRow > 1 && !strip ? 0.13 : 0.02);
      pads.push({ id: ms[i].id, x: x0 + wide * (col + 0.5) / inRow, y: top + room * ((row + 0.5) / rows + odd) - (tall ? 0 : room * 0.02), r: R, img: drawPad(env, ms[i].color, R * S * Math.min(2, env.scale || 1)), color: ms[i].color });
    }
    return { p, S, art: paint(env), views: new Map(), pads, spots: [], signs: [], agents: new Map(), puffs: [], rings: [], owed: 0, pace: 1, big: clamp(1.75 * Math.sqrt(R / 48), 1.3, 2.1), was: null };
  },
  frame(ctx, st, env) {
    const { w, h, t, dt } = env;
    if (!env.preview && performance.now() - saved > 20000) { saved = performance.now(); keep(); if (st.p !== pond) { pond.resize(st.p.w, st.p.h); st.p = pond; st.views.clear(); } }
    const { p, S, pads } = st, ms = machinesOf(env), calm = 1 - 0.45 * env.rest;
    art = st.art; views = st.views;
    // ---- time ----
    st.owed = Math.min(st.owed + dt * calm, 0.25);
    const fast = SPEEDS[speed], limit = performance.now() + 6;
    let ticks = 0;
    while (st.owed >= TICK) {
      st.owed -= TICK;
      for (let i = 0; i < fast; i++) { p.tick(); ticks++; if (i % 4 === 3 && performance.now() > limit) break; }
    }
    const lived = ticks * TICK;                       // pond seconds since the last picture
    if (dt > 0) st.pace += (lived / dt - st.pace) * Math.min(1, dt * 1.5);

    // ---- your agents ----
    const live = new Set(), byPad = pads.map(() => []);
    for (const a of env.agents) byPad[clamp(a.mi || 0, 0, pads.length - 1)].push(a);
    const idleBy = pads.map(() => []);
    for (const a of env.idle || []) idleBy[clamp(a.mi || 0, 0, pads.length - 1)].push(a);
    const first = !st.was, was = st.was || new Map(), now = new Map();
    pads.forEach((pad, pi) => {
      const list = byPad[pi], total = Math.max(3, list.length);
      list.forEach((a, i) => {
        live.add(a.id); now.set(a.id, a.state);
        let b = st.agents.get(a.id);
        const q = hash(a.id);
        // its own place by the pad, the same for as long as it is there
        if (!b || b.pi !== pi) { const at = freePlace(st, env, pads, pi, a.id); b = { ...at, x: at.hx, y: at.hy, dir: q * TAU, v: 0, pi, shed: q, g: dnaOf(a) }; b.t = traitsOf(b.g); st.agents.set(a.id, b); }
        const { hx, hy } = b;
        // working: loops around its place. Anything else: it goes home and stays
        let gx = hx, gy = hy, vmax = 46;
        if (a.state === 'working') { const k = t * (0.34 + 0.12 * q) * calm + q * TAU; gx = hx + Math.cos(k) * 44 + Math.sin(k * 2.3) * 12; gy = hy + Math.sin(k * 1.4) * 30; vmax = 58; }
        const dx = gx - b.x, dy = gy - b.y, d = Math.hypot(dx, dy), want = a.state === 'failed' ? 0 : Math.min(vmax, d * 1.6);
        b.v += (want - b.v) * Math.min(1, dt * 3);
        if (d > 2 && a.state !== 'failed') { let e = Math.atan2(dy, dx) - b.dir; e = Math.atan2(Math.sin(e), Math.cos(e)); b.dir += e * Math.min(1, dt * 2.6); }
        b.x += Math.cos(b.dir) * b.v * dt; b.y += Math.sin(b.dir) * b.v * dt;
        // work is food
        if (a.state === 'working') { b.shed += lived * 0.45; if (b.shed > 1) { p.feed(b.x - Math.cos(b.dir) * 30, b.y - Math.sin(b.dir) * 30, Math.floor(b.shed), 22 + 20 * Math.min(2, b.shed - 1)); b.shed %= 1; if (st.puffs.length < 40) st.puffs.push({ x: b.x - Math.cos(b.dir) * 24, y: b.y - Math.sin(b.dir) * 24, at: t, s: 1 }); } }
        const before = was.get(a.id);
        if (!first && a.state === 'done' && before && before !== 'done') { p.feed(b.x, b.y, 12, 46); p.egg(b.g, b.x + 16, b.y + 12, a.name); st.puffs.push({ x: b.x, y: b.y, at: t, s: 4 }); }
      });
    });
    for (const id of st.agents.keys()) if (!live.has(id)) st.agents.delete(id);
    st.was = now;

    // ---- taps ----
    for (const tap of env.taps || []) {
      const b = st.button, x = tap.x / S, y = tap.y / S;
      if (b && tap.x > b.x && tap.x < b.x + b.w && tap.y > b.y && tap.y < b.y + b.h) { speed = (speed + 1) % SPEEDS.length; continue; }
      let best = null, d = 26;
      for (const c of p.all) { const q = Math.hypot(c.x - x, c.y - y); if (q < d) { d = q; best = c; } }
      if (best) { wildId = best.id; chosenAt = t; } else { p.feed(x, y, 7, 16); st.rings.push({ x, y, at: t }); }
    }

    // ---- the water ----
    ctx.drawImage(art.bed, 0, 0, w, h);
    ctx.globalCompositeOperation = 'lighter';
    const size = Math.max(300, Math.min(w, h) * 0.62) / 256;
    for (let l = 0; l < 2; l++) {
      const q = size * (l ? 1.6 : 1);
      ctx.save(); ctx.globalAlpha = (l ? 0.13 : 0.17) * (1 - 0.4 * env.rest) * (0.9 + 0.1 * Math.sin(t * 0.5 + l * 2));
      ctx.translate(t * (l ? -5 : 7) * calm, t * (l ? 6 : 3.4) * calm); ctx.rotate(l ? 0.5 : 0); ctx.scale(q, q); ctx.fillStyle = art.net;
      const far = (Math.hypot(w, h) + 40 * t % (256 * q)) / q, ox = -t * (l ? -5 : 7) * calm / q, oy = -t * (l ? 6 : 3.4) * calm / q;
      ctx.fillRect(ox - far, oy - far, far * 2, far * 2); ctx.restore();
    }
    // ---- food: what is good now glows ----
    const young = clamp((p.time - (p.turned || -9)) / 1.5);
    for (const f of p.food) {
      const good = f.kind === p.good, k = clamp((p.time - f.at) * 2) * (good ? young : 1), x = (f.x + Math.sin(t * 0.7 + f.s * 20) * 2.2) * S, y = (f.y + Math.cos(t * 0.6 + f.s * 31) * 2.2) * S;
      if (good) { const q = S * (6.5 + 1.6 * Math.sin(t * 2.4 + f.s * 40)); ctx.globalAlpha = 0.8 * k; ctx.drawImage(art.crumb, x - q, y - q, q * 2, q * 2); }
    }
    ctx.globalCompositeOperation = 'source-over'; ctx.globalAlpha = 1;
    for (const good of [false, true]) {
      ctx.fillStyle = good ? 'rgba(226, 255, 241, 0.95)' : 'rgba(122, 108, 158, 0.62)';
      ctx.beginPath();
      for (const f of p.food) {
        if ((f.kind === p.good) !== good) continue;
        const x = (f.x + Math.sin(t * 0.7 + f.s * 20) * 2.2) * S, y = (f.y + Math.cos(t * 0.6 + f.s * 31) * 2.2) * S, r = S * (f.kind ? 2.7 : 1.7);
        if (f.kind) { const a = f.s * 6 + t * 0.4; for (let i = 0; i < 8; i++) { const q = i % 2 ? r * 0.42 : r, xx = x + Math.cos(a + i * TAU / 8) * q, yy = y + Math.sin(a + i * TAU / 8) * q; if (i) ctx.lineTo(xx, yy); else ctx.moveTo(xx, yy); } ctx.closePath(); }
        else { ctx.moveTo(x + r, y); ctx.arc(x, y, r, 0, TAU); }
      }
      ctx.fill();
    }

    // ---- the wild ones ----
    const best = chosen(p, t);
    for (const c of p.gone) this.one(ctx, c, S, t, dt, p, 1 - (p.time - c.end) / 2);
    for (const c of p.all) if (c.age >= 0) this.one(ctx, c, S, t, dt * Math.min(3, fast), p, 1); else drawEgg(ctx, c, S, t, p);
    // ---- the pads, over the wild ones, under your agents ----
    pads.forEach((pad, i) => {
      const r = pad.r * S, m = ms[i], away = m && m.status === 'offline', sw = Math.sin(t * 0.35 + i * 2) * 0.06;
      ctx.save(); ctx.translate((pad.x + Math.sin(t * 0.23 + i) * 1.6) * S, (pad.y + Math.cos(t * 0.19 + i * 2) * 1.6) * S); ctx.rotate(sw + i * 1.3); ctx.globalAlpha = away ? 0.35 : 1;
      ctx.drawImage(pad.img, -r * 1.25, -r * 1.25, r * 2.5, r * 2.5); ctx.restore();
    });
    st.signs = pads.map(pad => ({ id: pad.id, x: pad.x * S, y: (pad.y + pad.r * 0.62) * S }));
    ctx.globalAlpha = 1;
    for (const q of st.puffs) { const k = (t - q.at) / 1.4; ctx.strokeStyle = `rgba(170, 255, 220, ${0.4 * (1 - k)})`; ctx.lineWidth = 1.4 * S; ctx.beginPath(); ctx.arc(q.x * S, q.y * S, S * (4 + 16 * k) * q.s, 0, TAU); if (k >= 0 && k < 1) ctx.stroke(); }
    st.puffs = st.puffs.filter(q => t - q.at < 1.4 && t >= q.at);
    for (const q of st.rings) for (let i = 0; i < 3; i++) { const k = (t - q.at) / 1.6 - i * 0.16; if (k <= 0 || k >= 1) continue; ctx.strokeStyle = `rgba(200, 245, 250, ${0.5 * (1 - k)})`; ctx.lineWidth = 1.5 * S; ctx.beginPath(); ctx.arc(q.x * S, q.y * S, S * 52 * k, 0, TAU); ctx.stroke(); }
    st.rings = st.rings.filter(q => t - q.at < 2.2 && t >= q.at);

    // ---- your agents, big, over everything ----
    st.spots = [];
    // the sleepers lie on their pad, small and pale
    pads.forEach((pad, pi) => idleBy[pi].slice(0, 4).forEach((a, i) => {
      const g = dnaOf(a), tr = traitsOf(g), ang = 0.5 + i * 1.45 + pi, x = (pad.x + Math.cos(ang) * pad.r * 0.7) * S, y = (pad.y + Math.sin(ang) * pad.r * 0.7) * S, dir = ang + Math.PI * 0.56, s = S * 0.95;
      const v = follow('i' + a.id, x, y, dir, tr.length, s * tr.size * 2.7); v.beat = t * 0.7 + i;
      drawCreature(ctx, g, tr, v, s, t, { dir, move: 0.12, tone: 'sleep', alpha: 0.9, bite: 0, mind: 0 });
      drawZzz(ctx, x + 5 * S, y - 7 * S, 8.5 * S, t, hash(a.id));
      st.spots.push({ id: a.id, x, y, r: 16 * S });
    }));
    for (const a of env.agents) {
      const b = st.agents.get(a.id);
      if (!b) continue;
      const s = S * st.big, x = b.x * S, y = b.y * S, tone = a.state === 'needs' || a.state === 'failed' ? a.state : '';
      const v = follow('a' + a.id, x, y, b.dir, b.t.length, s * b.t.size * 2.7); if (a.state !== 'failed') v.beat += dt * (2.2 + b.v * 0.13) * calm;
      if (a.state === 'needs') {
        const k = needsPulse(t, hash(a.id)), r = s * 24;
        const f = ctx.createRadialGradient(x, y, 0, x, y, r * 1.7); f.addColorStop(0, `rgba(255, 176, 32, ${0.3 + 0.3 * k})`); f.addColorStop(1, 'rgba(255, 176, 32, 0)');
        ctx.fillStyle = f; ctx.beginPath(); ctx.arc(x, y, r * 1.7, 0, TAU); ctx.fill();
        for (let i = 0; i < 2; i++) { const q = ((t / 2.4 + i * 0.5) % 1); ctx.strokeStyle = `rgba(255, 176, 32, ${0.75 * (1 - q)})`; ctx.lineWidth = s * 1.1; ctx.beginPath(); ctx.arc(x, y, r * (0.5 + 1.15 * q), 0, TAU); ctx.stroke(); }
      }
      const work = a.state === 'working';
      drawCreature(ctx, b.g, b.t, v, s, t, { dir: b.dir, move: work ? 0.45 + b.v / 110 : 0.2, tone, alpha: 1, bite: 0, mind: work ? 0.55 + 0.45 * Math.sin(t * 5 + b.shed) : 0.1 });
      const mid = v.n >> 1, bx = (v.x[0] + v.x[mid]) / 2, by = (v.y[0] + v.y[mid]) / 2;
      if (a.state !== 'working') drawBadge(ctx, a.state, bx, by - s * 13, s * (a.state === 'needs' ? 5.4 + 1.2 * needsPulse(t, hash(a.id)) : 4.4), a.color);
      st.spots.push({ id: a.id, x: bx, y: by, r: Math.max(20, s * 15) });
    }
    if (views.size > 220) for (const k of [...views.keys()].slice(0, 60)) views.delete(k);
    if (best && chosenAt > t - 14) { ctx.strokeStyle = 'rgba(255, 255, 255, 0.8)'; ctx.lineWidth = 1.6; ctx.setLineDash([5, 5]); ctx.lineDashOffset = -t * 12; ctx.beginPath(); ctx.arc(best.x * S, best.y * S, 26 * S * best.t.size, 0, TAU); ctx.stroke(); ctx.setLineDash([]); }
    drawCard(ctx, st, env, p, best, fast);
    if (env.rest > 0) { ctx.fillStyle = `rgba(2, 6, 12, ${0.22 * env.rest})`; ctx.fillRect(0, 0, w, h); }
  },
  one(ctx, c, S, t, dt, p, alpha) {
    const grow = Math.min(1, 0.42 + 0.58 * c.age / 16), s = S * grow, x = c.x * S, y = c.y * S;
    const v = follow(c.id, x, y, c.dir, c.t.length, s * c.t.size * 2.7), hurt = c.sick ? clamp(1 - (p.time - c.sick) / 0.9) : 0;
    v.beat += dt * (1.6 + c.v * 0.16) * c.t.beat;
    if (hurt > 0) { ctx.save(); ctx.translate(Math.sin(t * 60) * 1.6 * S * hurt, 0); }
    drawCreature(ctx, c.g, c.t, v, s, t, { dir: c.dir, gaze: [c.lookX * S, c.lookY * S], move: clamp(c.v / 80), tone: '', alpha: alpha * (1 - 0.45 * hurt) * (c.energy < c.t.store * 0.2 ? 0.7 : 1), bite: c.ate ? clamp(1 - (p.time - c.ate) / 0.35) : 0, mind: clamp(Math.abs(c.turn) * 0.8 + 0.1) });
    if (hurt > 0) ctx.restore();
  },
};

// a free place by its pad: of ten around it, the one farthest from everybody else, clear of the card and the other pads
function freePlace(st, env, pads, pi, id) {
  const S = st.S, pad = pads[pi], others = [...st.agents.entries()].filter(([k]) => k !== id).map(([, b]) => b), card = cardBox(env), start = hash(id) * TAU;
  const x0 = env.x0 / S + 48, x1 = env.x1 / S - 48, y0 = (env.y0 || 0) / S + 34, y1 = (env.y1 || env.h) / S - 40;
  let best = null, top = -1e9;
  for (let k = 0; k < 20; k++) {
    const ang = start + (k % 10) * TAU / 10, far = pad.r * (k < 10 ? 1.55 : 2.2) + 26 * st.big;
    const hx = clamp(pad.x + Math.cos(ang) * far * 1.2, x0, x1), hy = clamp(pad.y + Math.sin(ang) * far * 0.95, y0, y1);
    let room = 240 - (k < 10 ? 0 : 40);
    for (const b of others) room = Math.min(room, Math.hypot((b.hx - hx) * 0.8, b.hy - hy));
    pads.forEach((o, i) => { room = Math.min(room, Math.hypot(o.x - hx, o.y - hy) - o.r - (i === pi ? -60 : 10)); });
    if (hx < (card.x + card.w) / S + 40 && hy > card.y / S - 52) room -= 200;
    if (room > top) { top = room; best = { hx, hy }; }
  }
  return best;
}
// on a phone or a strip the card shows two lines, and opens when you tap a creature
function cardBox(env, open = false) {
  const small = env.w < 560 || env.h < 420, full = !small || open, wide = env.x1 - env.x0;
  const u = small ? (open ? clamp(Math.min((wide - 20) / 330, (env.h - 24) / 204), 0.6, 1.25) : clamp(Math.min(env.w / 420, env.h / 400), 0.72, 1.1)) : clamp(Math.min(env.w / 1500, env.h / 860), 0.62, 2.2);
  const W = (full ? 330 : 246) * u, H = (full ? 204 : 66) * u;
  return { u, small: !full, w: W, h: H, x: env.x0 + 9.6 * u, y: (env.y1 || env.h) - H - 9.6 * u };
}
// the creature on the card: the one you tapped, or the best parent alive
function chosen(p, t) {
  let c = p.all.find(k => k.id === wildId);
  if (c && (t - chosenAt < 14 || (c.age > 0 && t - chosenAt < 1e9 && c.auto > t - 24))) return c;
  c = null;
  for (const k of p.all) if (k.age > 6 && (!c || k.kids * 4 + k.eaten > c.kids * 4 + c.eaten)) c = k;
  if (c) { wildId = c.id; c.auto = t; }
  return c;
}
function drawEgg(ctx, c, S, t, p) {
  const k = 1 + c.age / 3, x = c.x * S, y = c.y * S, r = S * c.t.size * (4.2 + 0.5 * Math.sin(t * (4 + 8 * k)));
  ctx.fillStyle = `hsla(${c.t.hue}, 80%, 72%, 0.28)`; ctx.strokeStyle = `hsla(${c.t.hue}, 90%, 82%, 0.85)`; ctx.lineWidth = 1.1 * S;
  ctx.beginPath(); ctx.arc(x, y, r, 0, TAU); ctx.fill(); ctx.stroke();
  ctx.strokeStyle = `hsla(${c.t.hue2}, 90%, 70%, 0.95)`; ctx.lineWidth = 1.7 * S; ctx.beginPath(); ctx.arc(x, y, r * 0.48, t * 1.5 + c.id, t * 1.5 + c.id + 2 + 2.4 * k); ctx.stroke();
}

// ---------- the card: the pond's age, one creature's DNA and brain ----------
const A = [125, 211, 252], B = [196, 160, 255];
function drawCard(ctx, st, env, p, c, fast) {
  const { u, small, x, y, w: W, h: H } = cardBox(env, env.t - chosenAt < 14);
  st.free = [[x, y, W, H]];                                             // no name hangs on it
  const pad = 16 * u, F = 'system-ui, -apple-system, "Segoe UI", sans-serif';
  ctx.save(); ctx.globalAlpha = 1 - 0.35 * env.rest;
  ctx.fillStyle = 'rgba(3, 11, 18, 0.84)'; ctx.strokeStyle = 'rgba(148, 222, 226, 0.22)'; ctx.lineWidth = 1;
  ctx.beginPath(); ctx.roundRect(x, y, W, H, 14 * u); ctx.fill(); ctx.stroke();
  ctx.textBaseline = 'alphabetic'; ctx.textAlign = 'left';
  ctx.fillStyle = '#F2FBFA'; ctx.font = `750 ${22 * u}px ${F}`; ctx.fillText(`Generation ${Math.round(p.meanGen()) + 1}`, x + pad, y + 31 * u);
  const kinds = p.species.length, better = p.better, lead = `${p.all.length} alive, ${kinds} ${kinds === 1 ? 'kind' : 'kinds'}`;
  ctx.fillStyle = 'rgba(200, 228, 232, 0.86)'; ctx.font = `500 ${13 * u}px ${F}`;
  const gain = better >= 1.5 ? `born ${better >= 3 ? Math.round(better) : better.toFixed(1)}x better at finding food` : '', both = `${lead}, ${gain}`;
  ctx.fillText(!gain ? lead : ctx.measureText(both).width <= W - pad * 2 ? both : gain, x + pad, y + 52 * u);
  // how fast time runs
  const bw = 58 * u, bh = 26 * u, bx = x + W - bw - pad * 0.7, by = y + 13 * u;
  st.button = { x: bx - 6, y: by - 6, w: bw + 12, h: bh + 12 };
  ctx.fillStyle = speed ? 'rgba(94, 234, 212, 0.26)' : 'rgba(148, 222, 226, 0.12)'; ctx.beginPath(); ctx.roundRect(bx, by, bw, bh, bh / 2); ctx.fill();
  ctx.fillStyle = speed ? '#A7F8E8' : 'rgba(214, 238, 240, 0.9)'; ctx.font = `650 ${12.5 * u}px ${F}`; ctx.textAlign = 'center'; ctx.fillText(`\u25B8\u25B8 ${speed ? Math.max(1, Math.round(st.pace)) : 1}x`, bx + bw / 2, by + bh * 0.68); ctx.textAlign = 'left';
  if (small) { ctx.restore(); return; }
  if (!c) { ctx.fillStyle = 'rgba(200, 228, 232, 0.7)'; ctx.fillText('The first ones are still waking up.', x + pad, y + 92 * u); ctx.restore(); return; }
  ctx.strokeStyle = 'rgba(148, 222, 226, 0.16)'; ctx.beginPath(); ctx.moveTo(x + pad, y + 65 * u); ctx.lineTo(x + W - pad, y + 65 * u); ctx.stroke();
  const name = nameOf(c.g), sure = i => c.taste[i];
  ctx.fillStyle = `hsl(${c.t.hue}, 85%, 76%)`; ctx.font = `650 ${14 * u}px ${F}`; ctx.fillText(name[0].toUpperCase() + name.slice(1), x + pad, y + 84 * u);
  ctx.fillStyle = 'rgba(200, 228, 232, 0.78)'; ctx.font = `500 ${11.5 * u}px ${F}`;
  const knows = sure(p.good) > 0.35 && sure(1 - p.good) < -0.2 ? 'knows what is good to eat' : c.bites < 2 ? 'has learned nothing yet' : 'still learning what to eat';
  ctx.fillText(short(ctx, `${c.kids} ${c.kids === 1 ? 'kid' : 'kids'}, ${c.eaten} ${c.eaten === 1 ? 'meal' : 'meals'}, ${knows}`, W - pad * 2), x + pad, y + 102 * u);
  if (c.kin) { ctx.fillStyle = 'rgba(200, 228, 232, 0.62)'; ctx.fillText(short(ctx, `of the line of ${c.kin}`, W * 0.56), x + pad, y + 119 * u); }
  // DNA: a bar per gene, coloured by the parent it came from
  const dx = x + pad, dw = W * 0.55, dy = y + 131 * u, dh = 42 * u, step = dw / GENES;
  for (let i = 0; i < GENES; i++) {
    const from = c.from ? c.from[i] : 3, k = 0.22 + 0.78 * Math.abs(c.g[i]);
    ctx.fillStyle = from === 2 ? '#FFFFFF' : from === 3 ? 'rgba(150, 178, 190, 0.8)' : rgba(from ? B : A, 0.9);
    ctx.fillRect(dx + i * step, dy + dh * (1 - k) / 2, Math.max(0.8, step * 0.72), dh * k);
  }
  ctx.font = `500 ${10 * u}px ${F}`; ctx.fillStyle = 'rgba(190, 218, 224, 0.62)'; 
  if (!c.from) ctx.fillText('DNA of a first one, no parents', dx, y + H - 11 * u);
  else {
    let at = dx;
    for (const [word, color] of [['DNA: ', 'rgba(190, 218, 224, 0.62)'], [c.b ? 'one parent  ' : 'its parent  ', rgba(A)], [c.b ? 'the other  ' : '', rgba(B)], ['new', '#FFFFFF']]) { ctx.fillStyle = color; ctx.fillText(word, at, y + H - 11 * u); at += ctx.measureText(word).width; }
  }
  // the brain: ten senses, six cells, two muscles, lit by what goes through them now
  const nx = x + W * 0.66, nw = W * 0.34 - pad, ny = y + 112 * u, nh = H - 122 * u, inY = i => ny + nh * (i + 0.5) / IN, hidY = j => ny + nh * (j + 0.5) / HID, outY = j => ny + nh * (j ? 0.7 : 0.3), h1 = nx + nw * 0.5, h2 = nx + nw;
  const line = (x1, y1, x2, y2, s) => { const a = Math.min(0.9, Math.abs(s) * 0.55); if (a < 0.03) return; ctx.strokeStyle = rgba(s > 0 ? A : B, a); ctx.lineWidth = (0.5 + 1.3 * a) * u; ctx.beginPath(); ctx.moveTo(x1, y1); ctx.lineTo(x2, y2); ctx.stroke(); };
  let q = BODY;
  for (let j = 0; j < HID; j++) for (let i = 0; i < IN; i++) line(nx, inY(i), h1, hidY(j), c.g[q++] * 3 * c.senses[i]);
  for (let j = 0; j < HID; j++) for (let o = 0; o < OUT; o++) line(h1, hidY(j), h2, outY(o), c.g[q++] * 3 * c.cells[j]);
  const dot = (px, py, v, r) => { ctx.fillStyle = `rgba(236, 252, 255, ${0.25 + 0.75 * Math.min(1, Math.abs(v))})`; ctx.beginPath(); ctx.arc(px, py, r * u, 0, TAU); ctx.fill(); };
  for (let i = 0; i < IN; i++) dot(nx, inY(i), c.senses[i], 1.9);
  for (let j = 0; j < HID; j++) dot(h1, hidY(j), c.cells[j], 2.5);
  dot(h2, outY(0), c.turn, 3.4); dot(h2, outY(1), c.push, 3.4);
  ctx.restore();
}
function short(ctx, s, w) { if (ctx.measureText(s).width <= w) return s; while (s.length > 4 && ctx.measureText(s + '\u2026').width > w) s = s.slice(0, -1); return s + '\u2026'; }
