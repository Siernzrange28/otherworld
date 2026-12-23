// BIRDS ON A WIRE: a dusk sky over a dark treeline, sagging wires on poles, each wire with a flag in its computer's colour at the
// first pole. Each agent is a pale outlined songbird with a patch of that colour on the breast. Working: it perches and pecks.
// Needs you: it flies to the left third of its wire and stays, wings raised and bigger, under a pulsing amber border, an amber
// music note and a "!" badge. Done: it holds a green check, flies a round and comes back to a lower wire. Failed: hunched,
// head down, rose, and still. Idle: asleep on the lower wires. Music shakes the wires and makes the working birds hop; a tap startles the birds nearby.
import { AMBER, needsPulse, hash, rng, clamp, rgba, drawBadge, drawZzz, machinesOf } from '../engine.js';
import { ordered, glide, forget, track, roundRect, glow, dim, amberRing } from './kit.js';

const INK = '#1B1626', BODY = [239, 230, 210], WING = [124, 114, 144];
const LEVELS = [8.5, 14.5, 20.5, 26.5];                  // the wire heights on a strip, out of 30

// one songbird, facing right, in a 13 x 8 box: (x, y) is the box's top-left, s one art point in px
function bird(ctx, x, y, s, pose, chest, variant, rose) {
  const down = pose === 'tuck', crest = variant & 1, longTail = variant & 2;
  const head = down ? [10.5, 5.4] : pose === 'peck' ? [10.4, 4.9] : [10.1, 3.2];
  const wingC = rose ? rose.map(v => v * 0.6) : WING, bodyC = rose || BODY;
  ctx.save(); ctx.translate(x, y); ctx.scale(s, s);
  const rot = down ? 0.24 : 0, lift = down ? -1 : 0, end = longTail ? 0.9 : 1.4;
  const pieces = [
    () => { ctx.ellipse(6.8, 4.9, 4, 2.1, rot, 0, 6.2832); },
    () => { ctx.arc(head[0], head[1], 1.75, 0, 6.2832); },
    () => {
      ctx.moveTo(4.2, 3.8 + lift * 0.4); ctx.lineTo(end, (longTail ? 1.9 : 2.6) + lift);
      ctx.lineTo(longTail ? 2.9 : 2.5, 4.4 + lift * 0.6); ctx.lineTo(end + 0.2, (longTail ? 6.6 : 6.0) + lift);
      ctx.lineTo(4.2, 5.6 + lift * 0.4); ctx.closePath();
    },
  ];
  if (crest) pieces.push(() => { ctx.moveTo(head[0] - 0.3, head[1] - 1.2); ctx.lineTo(head[0] - 1.9, head[1] - 2.35); ctx.lineTo(head[0] + 0.7, head[1] - 1.4); ctx.closePath(); });
  let wing;
  if (pose === 'raise' || pose === 'flapUp') {
    wing = () => { ctx.moveTo(8.2, 3.8); ctx.quadraticCurveTo(7.8, 0.9, 4.2, 0.85); ctx.quadraticCurveTo(4.5, 2.6, 5.2, 3.9); ctx.closePath(); };
    pieces.push(wing);
  } else if (pose === 'flapDown') {
    wing = () => { ctx.moveTo(8.2, 5); ctx.quadraticCurveTo(7.8, 7, 4.6, 7.1); ctx.quadraticCurveTo(4.7, 6, 5.2, 4.9); ctx.closePath(); };
    pieces.push(wing);
  } else wing = () => { ctx.ellipse(5.8, 4.4, 2.2, 1.1, rot, 0, 6.2832); };
  ctx.strokeStyle = INK; ctx.lineWidth = 1.1; ctx.lineJoin = 'round';
  for (const p of pieces) { ctx.beginPath(); p(); ctx.stroke(); }
  ctx.fillStyle = rgba(bodyC);
  for (const p of pieces) { ctx.beginPath(); p(); ctx.fill(); }
  ctx.fillStyle = rgba(wingC); ctx.beginPath(); wing(); ctx.fill();
  // the patch of the wire's colour on the breast, clipped to the body
  ctx.save(); ctx.beginPath(); pieces[0](); ctx.clip();
  const px = down ? 9.2 : 8.9, py = down ? 6.1 : 5.6;
  ctx.fillStyle = rgba(chest); ctx.beginPath(); ctx.ellipse(px, py, 2, 1.5, 0, 0, 6.2832); ctx.fill();
  ctx.strokeStyle = rgba(chest.map(v => v * 0.5)); ctx.lineWidth = 0.45; ctx.beginPath(); ctx.ellipse(px, py, 1.8, 1.3, 0, 0, 6.2832); ctx.stroke();
  ctx.restore();
  // eye, beak, legs
  ctx.fillStyle = INK; ctx.beginPath(); ctx.arc(head[0] + 0.55, head[1] - 0.5, 0.45, 0, 6.2832); ctx.fill();
  ctx.beginPath();
  if (pose === 'peck') { ctx.moveTo(head[0] + 1, head[1] + 0.9); ctx.lineTo(head[0] + 2, head[1] + 2.7); ctx.lineTo(head[0] + 0.2, head[1] + 1.6); }
  else if (down) { ctx.moveTo(head[0] + 0.1, head[1] + 1.3); ctx.lineTo(head[0] + 0.7, head[1] + 2); ctx.lineTo(head[0] + 1.3, head[1] + 0.9); }
  else { ctx.moveTo(head[0] + 1.45, head[1] - 0.6); ctx.lineTo(head[0] + 2.6, head[1] + 0.05); ctx.lineTo(head[0] + 1.45, head[1] + 0.6); }
  ctx.closePath(); ctx.fill();
  if (pose !== 'flapUp' && pose !== 'flapDown') {
    ctx.strokeStyle = INK; ctx.lineWidth = 0.55; ctx.beginPath();
    ctx.moveTo(6.4, 6.6); ctx.lineTo(6.4, 7.7); ctx.moveTo(7.8, 6.6); ctx.lineTo(7.8, 7.7); ctx.stroke();
  }
  ctx.restore();
}

// an eighth note, 6 x 8 art points
function note(ctx, x, y, s, color) {
  ctx.save(); ctx.translate(x, y); ctx.scale(s, s);
  ctx.fillStyle = color; ctx.strokeStyle = color; ctx.lineWidth = 0.8;
  ctx.beginPath(); ctx.ellipse(2, 6.4, 1.6, 1.2, -0.3, 0, 6.2832); ctx.fill();
  ctx.fillRect(3, 0.8, 0.8, 5.4);
  ctx.beginPath(); ctx.moveTo(3.6, 0.9); ctx.bezierCurveTo(4.6, 1.5, 5.8, 2.6, 5.6, 4.2); ctx.stroke();
  ctx.restore();
}

export default {
  id: 'wires', name: 'Birds on a wire', accent: [253, 164, 175],

  init(env) {
    const { w, h } = env, strip = env.layout === 'strip';
    const B = strip ? h / 30 : clamp(Math.min(h / 115, w / 210), 2, 11);          // px per art point
    const y1 = Math.max(h * 0.17, env.y0 + 13 * B), ys = strip ? LEVELS.map(v => v / 30 * h) : [0, 1, 2, 3].map(k => y1 + (h * 0.68 - y1) * k / 3);     // the top wire's birds sit below the call card
    const poles = [0.03, 0.34, 0.66, 0.97].map(v => v * w);
    const treeTop = strip ? h * 0.8 : h * 0.84;
    const s = { B, ys, poles, spots: [], pos: new Map(), taps: [], treeTop, far: 9 };
    const wireY = (k, x, t = 0, amp = 0) => {
      let seg = 0;
      while (seg < poles.length - 2 && x > poles[seg + 1]) seg++;
      const a = poles[seg], b = poles[seg + 1], u = clamp((x - a) / (b - a), -0.3, 1.3);
      const sag = (b - a) * (strip ? 0.012 : 0.034);
      return ys[k] + sag * 4 * u * (1 - u) + amp * Math.sin(x * 0.035 + t * 13 + k * 1.7) * Math.sin(Math.PI * clamp(u, 0, 1));
    };
    s.wireY = wireY;
    // the sky, the far hills, the treeline, the poles and the flags: all still
    const c = env.makeCanvas(w, h), g = c.getContext('2d');
    const sky = g.createLinearGradient(0, 0, 0, h);
    sky.addColorStop(0, '#16183F'); sky.addColorStop(0.45, '#4A2C68'); sky.addColorStop(0.78, '#C4567A'); sky.addColorStop(1, '#F5A872');
    g.fillStyle = sky; g.fillRect(0, 0, w, h);
    const rand = rng(0.7);
    for (let i = 0; i < (strip ? 30 : 110); i++) {                                // a few early stars
      g.fillStyle = `rgba(255, 240, 235, ${0.15 + rand() * 0.45})`;
      const r = Math.max(0.8, B * 0.18 * (0.5 + rand()));
      g.fillRect(rand() * w, rand() * h * 0.42, r, r);
    }
    for (let i = 0; i < 9; i++) {                                                  // high clouds as pale streaks
      g.fillStyle = 'rgba(242, 182, 160, 0.10)';
      const len = (30 + rand() * 90) * B, yy = (3 + rand() * 10) / 30 * h * (strip ? 1 : 1.6);
      g.beginPath(); g.ellipse(rand() * w, yy, len, Math.max(1.2, 0.7 * B), 0, 0, 6.2832); g.fill();
    }
    if (!strip) {                                                                  // a thin moon
      g.fillStyle = 'rgba(255, 238, 232, 0.9)'; g.beginPath(); g.arc(w * 0.5, h * 0.09, h * 0.022, 0, 6.2832); g.fill();
      g.fillStyle = '#1D1B4A'; g.beginPath(); g.arc(w * 0.5 + h * 0.012, h * 0.09 - h * 0.004, h * 0.021, 0, 6.2832); g.fill();
    }
    const sun = g.createRadialGradient(w * 0.3, h * 0.9, 0, w * 0.3, h * 0.9, w * 0.45);
    sun.addColorStop(0, 'rgba(255, 190, 150, 0.45)'); sun.addColorStop(1, 'rgba(255, 190, 150, 0)');
    g.fillStyle = sun; g.fillRect(0, 0, w, h);
    if (!strip) {                                                                  // far hills for depth
      g.fillStyle = 'rgba(58, 30, 84, 0.85)'; g.beginPath(); g.moveTo(0, h);
      for (let x = 0; x <= w + 20; x += 20) g.lineTo(x, treeTop - h * 0.03 - Math.sin(x * 0.004 + 1) * h * 0.025 - Math.sin(x * 0.011) * h * 0.012);
      g.lineTo(w, h); g.fill();
    }
    // the poles with a crossarm and an insulator for every wire
    const dark = '#08060F';
    for (const px of poles) {
      g.fillStyle = dark;
      const pw = Math.max(2, 2 * B * 0.8), top = strip ? h * 0.06 : ys[0] - h * 0.07;
      g.fillRect(px - pw / 2, top, pw, h - top);
      g.fillRect(px - 4 * B, top + (strip ? 0.4 : 0.02 * h), 8 * B, Math.max(1.5, B * 1.2));
      for (let k = 0; k < 4; k++) {
        g.fillStyle = '#2B2742'; g.beginPath(); g.arc(px, ys[k], Math.max(1.5, 1.2 * B), 0, 6.2832); g.fill();
        g.fillStyle = dark;
      }
    }
    // the flag of each wire at the first pole, in its computer's colour
    const ms = machinesOf(env);
    for (let k = 0; k < 4; k++) {
      g.fillStyle = rgba(ms[k % ms.length].color); roundRect(g, poles[0] + 2 * B, ys[k] - 1.4 * B - 1, 7 * B, 3 * B, B); g.fill();
    }
    // the treeline
    const r2 = rng(0.31);
    g.fillStyle = '#080610';
    let x = 0;
    while (x < w) {
      const tw = (5 + r2() * 6) * B * (strip ? 1 : 1.5), th = (2 + r2() * 5) * B * (strip ? 0.9 : 1.6);
      g.beginPath(); g.ellipse(x, h * (strip ? 1 : 1.02), tw / 2, th, 0, 0, 6.2832); g.fill();
      g.beginPath(); g.ellipse(x + tw * 0.4, h + th * 0.2, tw / 2, th * 1.1, 0, 0, 6.2832); g.fill();
      x += tw * 0.7;
    }
    g.fillRect(0, h - Math.max(3, 1.4 * B), w, Math.max(3, 1.4 * B));
    s.bg = c;
    return s;
  },

  frame(ctx, s, env) {
    const { w, h, t, audio, agents } = env, B = s.B, dt = env.dt || 0.05;
    ctx.drawImage(s.bg, 0, 0, w, h);
    const tr = track(s, env);
    // the wires shake with the music: a band group of its own for each wire
    const bands = audio.bands;
    const amp = k => B * 0.9 * clamp((bands[k * 4] + bands[k * 4 + 1] + bands[k * 4 + 2] + bands[k * 4 + 3]) / 4 + audio.bass * 0.5);
    const amps = [0, 1, 2, 3].map(amp);
    const strip = env.layout === 'strip';
    ctx.lineJoin = 'round';
    for (let k = 0; k < 4; k++) {
      ctx.strokeStyle = 'rgba(8, 6, 16, 0.95)'; ctx.lineWidth = Math.max(1.3, B * 0.3);
      ctx.beginPath(); ctx.moveTo(0, s.ys[k]);
      for (let x = s.poles[0]; x <= s.poles[3]; x += 8) ctx.lineTo(x, s.wireY(k, x, t, amps[k]));
      ctx.moveTo(s.poles[3], s.ys[k]); ctx.lineTo(w, s.ys[k]);
      ctx.moveTo(0, s.ys[k]); ctx.lineTo(s.poles[0], s.ys[k]);
      ctx.stroke();
    }
    // every agent's place: the waiting ones first, in the left third; the rest take the wires in turn
    const list = ordered(agents, 12).filter(a => {
      const r = tr.get(a.id);
      return !(a.state === 'done' && r.age > hold(r) + 2.8);
    });
    const { x0: lo, x1: hi } = env;
    // wire k belongs to computer k (a few computers have several wires, many share)
    const M = machinesOf(env).length, seat = new Map(), used = new Map();
    for (const a of agents) {
      const mine = [0, 1, 2, 3].filter(k => k % M === a.mi), n = used.get(a.mi) || 0;
      used.set(a.mi, n + 1); seat.set(a.id, mine.length ? mine[n % mine.length] : a.mi % 4);
    }
    const wireOf = a => seat.get(a.id);
    const needs = list.filter(a => a.state === 'needs'), others = list.filter(a => a.state !== 'needs');
    const pitchN = Math.min(18 * B, ((hi - lo) / 3) / Math.max(1, needs.length));
    const xs = new Map();
    needs.forEach((a, i) => xs.set(a.id, lo + 9 * B + i * pitchN));
    const turn = [0, 0, 0, 0];
    const keyed = others.map(a => { const k = wireOf(a); return { a, key: [turn[k]++, k] }; })
      .sort((p, q) => p.key[0] - q.key[0] || p.key[1] - q.key[1]);
    const start = needs.length ? lo + 9 * B + (needs.length - 1) * pitchN + 18 * B : lo + 6 * B;
    const step = (hi - 6 * B - start) / Math.max(1, keyed.length);
    keyed.forEach((p, i) => {
      let x = start + (i + 0.5) * step;
      for (const px of s.poles) if (Math.abs(x - px) < 7 * B) x = x < px ? px - 7 * B : px + 7 * B;
      xs.set(p.a.id, x);
    });
    // taps startle the working birds nearby
    for (const tp of env.taps) s.taps.push({ x: tp.x, t0: t });
    s.taps = s.taps.filter(q => t - q.t0 < 0.4);
    s.spots = [];
    const order = list.slice().sort((p, q) => wireOf(p) - wireOf(q));
    for (const a of order) {
      const r = tr.get(a.id), k = wireOf(a), seed = hash(a.id), chest = a.color, variant = Math.floor(seed * 4);
      const failed = a.state === 'failed';
      const tx = xs.get(a.id);
      const pos = glide(s.pos, a.id, tx, 0, dt, failed || r.first && r.life < 0.2, 1.3);
      const x = pos.x;
      const wy = s.wireY(k, x + 6.5 * B, t, amps[k]);
      let sc = B, pose = 'perch', by = wy - 7.4 * B, bx = x - 6.5 * B, hop = 0;
      if (a.state === 'working') {
        const period = 5 + 4 * seed, ph = (((t + seed * 9) / period) % 1 + 1) % 1;
        pose = (ph >= 0.1 && ph < 0.17) || (ph >= 0.58 && ph < 0.66) ? 'peck' : 'perch';
        if (ph >= 0.4 && ph < 0.5) hop += B * 0.9;
        hop -= B * 0.7 * audio.beat * (0.5 + 0.5 * seed);
        for (const q of s.taps) if (Math.abs(q.x - x) < 60 * B * 0.5) hop -= B * 5 * Math.sin(Math.PI * (t - q.t0) / 0.35) * (t - q.t0 < 0.35 ? 1 : 0);
      } else if (a.state === 'needs') {
        const ph = (t / 1.6) % 1;
        pose = ph >= 0.82 && ph < 0.9 ? 'perch' : 'raise';
        sc = B * 1.2 * (1 + 0.08 * needsPulse(t, seed));
        bx = x - 6.5 * sc; by = wy - 7.4 * sc;
      } else if (failed) pose = 'tuck';
      // landing for a bird that arrives while we watch
      let flying = false;
      if (!r.first && r.life < 0.9 && a.state !== 'done') {
        const u = r.life / 0.9, e = 1 - (1 - u) * (1 - u);
        const x0 = bx - 46 * B, y0 = by - 26 * B, cx = bx - 12 * B, cy = by - 12 * B;
        const m = 1 - e;
        bx = m * m * x0 + 2 * m * e * cx + e * e * bx; by = m * m * y0 + 2 * m * e * cy + e * e * by;
        pose = Math.floor(r.life / 0.15) % 2 ? 'flapDown' : 'flapUp'; flying = true;
      }
      // done: hold the check, then fly off right and up
      let showCheck = false, alpha = 1;
      if (a.state === 'done') {
        const hd = hold(r);
        if (r.age < hd) showCheck = true;
        else {
          const u = clamp((r.age - hd) / 2.6), e = u * u;
          const x0 = bx, y0 = by, x1 = w + 14 * B, y1 = by - (strip ? h * 0.9 : h * 0.3) - (seed - 0.5) * B * 6;
          const cx = (x0 + x1) / 2, cy = y0 - (strip ? h * 0.6 : h * 0.4);
          const m = 1 - e;
          bx = m * m * x0 + 2 * m * e * cx + e * e * x1; by = m * m * y0 + 2 * m * e * cy + e * e * y1;
          pose = Math.floor((r.age - hd) / 0.09) % 2 ? 'flapDown' : 'flapUp'; flying = true;
        }
      }
      if (!flying) by += hop;
      alpha = failed ? 0.92 : 1;
      if (a.state === 'needs' && !flying) {
        const p = needsPulse(t, seed);
        glow(ctx, bx + 6.5 * sc, by + 4 * sc, 13 * sc, [255, 176, 32], 0.16 + 0.3 * p);
        amberRing(ctx, bx - sc, by - 0.5 * sc, 15 * sc, 9 * sc, 3 * sc, p, Math.max(1.5, 0.35 * sc));
        const nb = 0.7 + 0.3 * Math.sin(t * 6.3), ny = by - 9 * sc - sc * (1 + Math.sin(t * 4.5));
        ctx.globalAlpha = nb; note(ctx, bx + 2 * sc, ny, sc * 1.2, AMBER); ctx.globalAlpha = 1;
      }
      ctx.globalAlpha = alpha;
      bird(ctx, bx, by, sc, pose, chest, variant, failed ? [251, 113, 133] : null);
      ctx.globalAlpha = 1;
      if (a.state === 'needs' && !flying) drawBadge(ctx, 'needs', bx + 14 * sc, by - 1 * sc, 3.4 * sc * (1 + 0.2 * needsPulse(t, seed)), chest);
      else if (showCheck) drawBadge(ctx, 'done', bx + 14 * sc, by - 1 * sc, 3.4 * sc, chest);
      else if (failed) drawBadge(ctx, 'failed', bx + 14 * sc, by - 1 * sc, 3.2 * sc, chest);
      if (!flying) s.spots.push({ id: a.id, x: bx + 6.5 * sc, y: by + 4 * sc, r: Math.max(20, 9 * sc) });
    }
    forget(s.pos, agents);
    // at rest: the idle birds sleep on the lower wires, and one that has finished and flown off is back with its check
    if (!strip) {
      const gone = agents.filter(a => a.state === 'done' && !list.includes(a)), b = B * 0.92, busy = order.map(a => [wireOf(a), xs.get(a.id)]);
      let n = 0;
      for (const a of [...gone, ...(env.idle || [])].slice(0, 8)) {
        let k, x;
        do { k = 3 - (n % 2); x = hi - 9 * B - (n >> 1) * 15 * B - (n % 2) * 7 * B; n++; } while (n < 40 && (busy.some(q => q[0] === k && Math.abs(q[1] - x) < 14 * B) || s.poles.some(p => Math.abs(p - x) < 7 * B)));
        if (x < lo + 7 * B) break;
        const seed = hash(a.id), done = a.state === 'done', y = s.wireY(k, x, t, amps[k]) - 7.4 * b + Math.sin(t * 1.1 + seed * 9) * 0.14 * B;
        ctx.globalAlpha = done ? 0.92 : 0.62; bird(ctx, x - 6.5 * b, y, b, done ? 'perch' : 'tuck', a.color, Math.floor(seed * 4), null); ctx.globalAlpha = 1;
        if (done) drawBadge(ctx, 'done', x + 7.5 * b, y - b, 3 * b); else drawZzz(ctx, x + 6 * b, y + b, 5.5 * b, t, seed);
        s.spots.push({ id: a.id, x, y: y + 4 * b, r: Math.max(20, 8 * b) });
      }
    }
    // one distant bird crossing the dusk now and then
    s.far = (s.far + dt) % 70;
    if (s.far < 28) {
      const u = s.far / 28, dx = w * (1.05 - 1.1 * u), dy = h * (0.12 + 0.05 * Math.sin(u * 9));
      ctx.strokeStyle = 'rgba(13, 10, 26, 0.7)'; ctx.lineWidth = Math.max(1, B * 0.25);
      const fl = Math.sin(t * 7) * B * 0.8;
      ctx.beginPath(); ctx.moveTo(dx - 3 * B, dy - fl); ctx.quadraticCurveTo(dx - B, dy + B * 0.3, dx, dy);
      ctx.quadraticCurveTo(dx + B, dy + B * 0.3, dx + 3 * B, dy - fl); ctx.stroke();
    }
    dim(ctx, env);
  },
};

function hold(r) { return r.first ? 9 : 1.6; }
