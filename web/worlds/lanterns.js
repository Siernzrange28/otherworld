// LANTERNS: a night river with reflections. A dark far bank with a temple roof, a footbridge and lit windows, and the water below.
// Each agent is a paper lantern floating on the water, its paper in its computer's colour with a candle inside. Working: it
// bobs and sways and its candle flickers; needs you: it drifts into the left of the river and stays, larger, its candle
// quick, under the amber "!" and a pulsing amber border; done: a green check, then it lifts off, rises out of the top and
// leaves a green streak of light on the water; failed: the candle goes out, the paper turns rose and it stays exactly where
// it is. Music: the far windows flicker with the bands and every kick sends a ripple under a lantern. A tap rings a ripple.
import { needsPulse, hash, rng, clamp, mix, rgba, drawBadge } from '../engine.js';
import { ordered, spot, roundRect, glowSprite, drawGlow } from './kit.js';

const CREAM = [255, 236, 214];
// the paper is the computer's colour warmed by the candle, the rim the same colour, deeper
const paperOf = c => c.map((v, i) => v + (CREAM[i] - v) * 0.3), rimOf = c => c.map(v => v * 0.82);
const INK = 'rgb(20, 13, 10)';

function layout(env) {
  const { w, h } = env, strip = env.layout === 'strip';
  const L = { strip, ax0: env.x0, ax1: env.x1 };
  L.span = L.ax1 - L.ax0;
  L.waterTop = strip ? h * 0.32 : env.layout === 'tall' ? h * 0.4 : h * 0.37;
  L.s = strip ? 1.45 : clamp(Math.min(w, h * 1.5) / 185, 4, 11);
  return L;
}

function prerender(env, L) {
  const { w, h } = env, rand = rng(0.21), wt = L.waterTop;
  const c = env.makeCanvas(w, h), g = c.getContext('2d');
  const sky = g.createLinearGradient(0, 0, 0, wt), water = g.createLinearGradient(0, wt, 0, h);
  sky.addColorStop(0, '#070B22'); sky.addColorStop(1, '#141338');
  g.fillStyle = sky; g.fillRect(0, 0, w, wt + 1);
  water.addColorStop(0, '#0A1C2C'); water.addColorStop(1, '#05101A');
  g.fillStyle = water; g.fillRect(0, wt, w, h - wt);
  // a pale moon low in the sky and its glow
  if (!L.strip) {
    const mx = L.ax0 + L.span * 0.8, my = wt * 0.42, mr = h * 0.03;
    const mg = g.createRadialGradient(mx, my, 0, mx, my, mr * 7);
    mg.addColorStop(0, 'rgba(220, 225, 255, 0.28)'); mg.addColorStop(1, 'rgba(220, 225, 255, 0)');
    g.fillStyle = mg; g.fillRect(mx - mr * 7, my - mr * 7, mr * 14, mr * 14);
    g.fillStyle = 'rgb(236, 238, 250)'; g.beginPath(); g.arc(mx, my, mr, 0, Math.PI * 2); g.fill();
    g.fillStyle = '#10143a'; g.beginPath(); g.arc(mx - mr * 0.45, my - mr * 0.1, mr * 0.92, 0, Math.PI * 2); g.fill();
    // its long, broken reflection
    for (let k = 0; k < 16; k++) { g.fillStyle = `rgba(220, 225, 255, ${(0.2 - k * 0.011).toFixed(3)})`; const ew = mr * (1.5 - k * 0.04) * (0.7 + rand() * 0.5); g.fillRect(mx - ew / 2, wt + 6 + k * h * 0.022, ew, Math.max(1.5, h / 450)); }
  }
  // the far bank: a ridge of blocks, a temple roof, a footbridge
  g.fillStyle = '#03060F';
  let x = 0;
  const bankH = L.strip ? h * 0.12 : h * 0.07;
  while (x < w) { const bw = (10 + rand() * 30) * (L.strip ? 0.6 : h / 500), bh = bankH * (0.25 + rand() * 0.8); g.fillRect(x, wt - bh, bw, bh + 1); x += bw; }
  if (!L.strip) {
    const tx = L.ax0 + L.span * 0.3, tw = h * 0.12, ty = wt - h * 0.01;
    g.fillStyle = '#02040C';
    for (let k = 0; k < 3; k++) {                                              // a three-tier roof
      const rw = tw * (1 - k * 0.24), ry = ty - k * h * 0.034;
      g.beginPath(); g.moveTo(tx - rw / 2 - h * 0.012, ry); g.quadraticCurveTo(tx - rw / 4, ry - h * 0.006, tx, ry - h * 0.022); g.quadraticCurveTo(tx + rw / 4, ry - h * 0.006, tx + rw / 2 + h * 0.012, ry); g.closePath(); g.fill();
      g.fillRect(tx - rw * 0.35, ry, rw * 0.7, h * 0.012);
    }
    g.fillRect(tx - 1, ty - h * 0.115, 2, h * 0.04);
    // the footbridge: an arch with posts
    const bx0 = L.ax0 + L.span * 0.56, bx1 = L.ax0 + L.span * 0.86;
    g.fillStyle = '#02040C'; g.beginPath(); g.moveTo(bx0, wt + 2); g.quadraticCurveTo((bx0 + bx1) / 2, wt - h * 0.075, bx1, wt + 2); g.lineTo(bx1, wt + h * 0.005); g.quadraticCurveTo((bx0 + bx1) / 2, wt - h * 0.058, bx0, wt + h * 0.005); g.closePath(); g.fill();
    for (let k = 0; k <= 6; k++) { const u = k / 6, px = mix(bx0, bx1, u), py = wt - h * 0.0625 * 4 * u * (1 - u) * 0.95 + 1; g.fillRect(px - 1, py - h * 0.012, 2, h * 0.012); }
  }
  // stars
  for (let i = 0; i < (L.strip ? 12 : 90); i++) { g.fillStyle = `rgba(255, 255, 245, ${(0.15 + rand() * 0.5).toFixed(2)})`; g.fillRect(rand() * w, rand() * wt * 0.8, 1.1, 1.1); }
  // water ripples
  for (let i = 0; i < (L.strip ? 30 : 160); i++) {
    const rx = rand() * w, ry = wt + 3 + rand() * (h - wt - 4), rl = (6 + rand() * 26) * (L.strip ? 0.6 : h / 900);
    g.fillStyle = `rgba(110, 168, 200, ${(0.05 + rand() * 0.07).toFixed(3)})`; g.fillRect(rx, ry, rl, Math.max(0.6, h / 1500));
  }
  return c;
}

// the lantern (9 x 11 units, y down), centred on (x, y); flip = its reflection
function drawLantern(ctx, x, y, s, rot, paper, rim, lit, unlit, flip, candle) {
  ctx.save();
  ctx.translate(x, y); ctx.rotate(rot); ctx.scale(s, flip ? -s : s); ctx.translate(-4.5, -5.5);
  ctx.fillStyle = INK; ctx.fillRect(2.4, 0.4, 4.2, 1.4); ctx.fillRect(2.6, 8.7, 3.8, 1.0);
  const base = lit ? paper : paper.map(v => v * unlit);
  roundRect(ctx, 0.8, 1.6, 7.4, 7.2, 3.2); ctx.fillStyle = rgba(base); ctx.fill();
  if (lit) {
    ctx.save(); roundRect(ctx, 0.8, 1.6, 7.4, 7.2, 3.2); ctx.clip();
    if (candle) ctx.drawImage(candle, 4.5 - 3.4, 5.2 - 3.4, 6.8, 6.8);
    ctx.restore();
    roundRect(ctx, 1.25, 2.05, 6.5, 6.3, 2.8); ctx.strokeStyle = rgba(rim); ctx.lineWidth = 0.9; ctx.stroke();
  }
  ctx.strokeStyle = 'rgba(26, 13, 10, 0.55)'; ctx.lineWidth = 0.35; ctx.beginPath();
  for (const rx of [2.4, 4.5, 6.6]) { ctx.moveTo(rx, 1.8); ctx.lineTo(rx, 8.6); }
  ctx.stroke();
  ctx.strokeStyle = 'rgba(26, 13, 10, 0.9)'; ctx.beginPath(); ctx.moveTo(4.5, 9.7); ctx.lineTo(4.5, 11); ctx.stroke();
  ctx.restore();
}

export default {
  id: 'lanterns', name: 'Lanterns', accent: [244, 114, 182],

  init(env) {
    const L = layout(env), { w, h } = env, rand = rng(0.65);
    const bg = prerender(env, L);
    // the shimmer strip drifts along the water
    const sh = env.makeCanvas(w, Math.max(4, Math.ceil(h - L.waterTop))), sg = sh.getContext('2d');
    for (let i = 0; i < (L.strip ? 40 : 200); i++) { sg.fillStyle = `rgba(169, 214, 238, ${(0.06 + rand() * 0.1).toFixed(3)})`; sg.fillRect(rand() * w, rand() * sh.height, (4 + rand() * 18) * (L.strip ? 0.7 : h / 900), Math.max(0.7, h / 1300)); }
    // a candle's soft glow, once
    const candle = env.makeCanvas(48, 48), cg = candle.getContext('2d'), gr = cg.createRadialGradient(24, 24, 0, 24, 24, 24);
    gr.addColorStop(0, 'rgba(255, 245, 205, 0.85)'); gr.addColorStop(1, 'rgba(255, 245, 205, 0)');
    cg.fillStyle = gr; cg.fillRect(0, 0, 48, 48);
    const win = Array.from({ length: L.strip ? 14 : 30 }, () => ({ x: rand() * w, y: L.waterTop - (L.strip ? h * 0.1 : h * 0.06) * (0.1 + rand() * 0.8), band: Math.floor(rand() * 16), c: rand() > 0.5 ? [255, 214, 138] : [255, 201, 122] }));
    return { L, bg, shimmer: sh, candle, win, spots: [], glows: new Map(), ls: new Map(), ripples: [], streaks: [], doneSeen: new Set(), lastBeat: 0, first: true };
  },

  frame(ctx, st, env) {
    const { w, h, t, audio } = env, L = st.L, dt = env.dt || 0.05, s0 = L.s, wt = L.waterTop;
    ctx.drawImage(st.bg, 0, 0, w, h);
    st.spots = [];
    const list = ordered(env.agents), warm = glowSprite(env, st.glows, [255, 219, 158], 0.3);
    // the water's shimmer drifts, slower at rest
    const off = (t * (w / 90) * (1 - 0.6 * env.rest)) % w;
    ctx.globalAlpha = 0.9; ctx.drawImage(st.shimmer, -off, wt, w, h - wt); ctx.drawImage(st.shimmer, w - off, wt, w, h - wt); ctx.globalAlpha = 1;
    // the far bank's windows flicker with the bands; their reflections stretch down
    for (const wd of st.win) {
      const v = clamp(0.35 + (audio.bands[wd.band] || 0) * 1.3 + 0.12 * Math.sin(t * 0.8 + wd.x));
      ctx.fillStyle = rgba(wd.c, 0.85 * v); ctx.fillRect(wd.x, wd.y, Math.max(1.2, h / 600), Math.max(1.2, h / 600));
      ctx.fillStyle = rgba(wd.c, 0.18 * v); ctx.fillRect(wd.x, wt + (wt - wd.y) * 0.3 + 2, Math.max(1.2, h / 600), (L.strip ? 3 : h * 0.03) * (0.6 + 0.6 * v));
    }

    // a lantern that finishes lifts off once (one already finished when we looked does not)
    for (const a of list) if (a.state === 'done' && !st.doneSeen.has(a.id)) { st.doneSeen.add(a.id); lanOf(st, a).doneAt = st.first ? null : t; }
    // the lanterns
    const seen = new Set(), needsL = list.filter(a => a.state === 'needs'), drawn = [];
    list.forEach(a => {
      seen.add(a.id);
      const f = lanOf(st, a), hs = hash(a.id), slot = Math.max(0, env.agents.indexOf(a));
      const k = ((slot * 7) % 5) / 4, ry = wt + (h - wt) * (L.strip ? 0.38 + 0.2 * k : 0.26 + 0.5 * k);
      const rx = L.ax0 + L.span * (0.12 + 0.8 * ((slot * 5) % 12) / 11);
      let s = L.strip ? s0 : s0 * (0.78 + 0.45 * k), x, y, rot = 0, lit = true, unlit = 0.28, paper = paperOf(a.color), rim = rimOf(a.color);
      let flick = 1, alpha = 1, extra = null;
      if (a.state === 'working') {
        const bob = Math.sin(t * Math.PI * 2 / (1.9 + (slot % 3) * 0.3) + slot * 0.6) * 0.9 * s, sway = Math.sin(t * Math.PI * 2 / 2.7 + slot * 0.4) * 0.05 * (1 - 0.5 * env.rest);
        if (f.x === undefined) { f.x = rx; f.y = ry; f.fade = 0; }
        const kk = 1 - Math.exp(-dt * 3); f.x += (rx - f.x) * kk; f.y += (ry - f.y) * kk; f.fade = Math.min(1, f.fade + dt / 0.8);
        x = f.x; y = f.y + bob; rot = sway; alpha = f.fade;
        flick = 0.62 + 0.38 * (0.5 + 0.5 * Math.sin(t * Math.PI * 2 / (1.1 + (slot % 4) * 0.2) + slot * 1.3)) + 0.12 * Math.sin(t * 7 + slot);
      } else if (a.state === 'needs') {
        const n = needsL.indexOf(a), per = L.strip ? 12 : 3;
        const tx = L.ax0 + L.span * 0.1 + (n % per) * Math.max(s0 * 14, L.span * 0.085), ty = wt + (h - wt) * (L.strip ? 0.5 : 0.52 - Math.floor(n / per) * 0.16);
        if (f.x === undefined) { f.x = tx; f.y = ty; }
        const kk = 1 - Math.exp(-dt * 1.8); f.x += (tx - f.x) * kk; f.y += (ty - f.y) * kk;
        s = s0 * (L.strip ? 1.2 : 1.3); x = f.x; y = f.y + Math.sin(t * Math.PI * 2 / 1.0 + hs * 6) * 1.0 * s; rot = mix(-0.1, 0.14, 0.5 + 0.5 * Math.sin(t * Math.PI * 2 / 1.2 + hs * 3));
        flick = 0.7 + 0.3 * Math.sin(t * 7 + hs * 9);
      } else if (a.state === 'failed') {
        if (f.x === undefined || f.mode !== 'failed') { f.x = f.x !== undefined && f.mode !== 'done' ? f.x : rx; f.y = f.y !== undefined ? f.y : ry; }
        x = f.x; y = f.y; lit = false; unlit = 0.8; paper = ROSE_PAPER(a.color); alpha = 0.85; flick = 0;
      } else {
        if (f.doneAt == null) return;
        const hold = 1.2, k2 = clamp((t - f.doneAt - hold) / 3.4);
        if (f.sx === undefined) { f.sx = f.x !== undefined ? f.x : rx; f.sy = f.y !== undefined ? f.y : ry; }
        const top = -s0 * 12, e = k2 * k2;                      // an ease-in rise
        const mx = f.sx - s0 * 0.6, my = f.sy + (top - f.sy) * 0.5, u = 1 - e;
        x = k2 <= 0 ? f.sx : u * u * f.sx + 2 * u * e * mx + e * e * (f.sx + s0 * 1.6);
        y = k2 <= 0 ? f.sy : u * u * f.sy + 2 * u * e * my + e * e * top;
        s *= 1 - 0.3 * k2; flick = 0.8 + 0.2 * Math.sin(t * 9);
        if (t - f.doneAt > hold + 3.5) return;
        extra = { k2 };
        if (!f.streaked && t - f.doneAt > hold) { f.streaked = true; st.streaks.push({ x: f.sx, t0: t }); }
      }
      f.mode = a.state;
      drawn.push({ a, x, y, s, rot, lit, unlit, paper, rim, flick, alpha, hs, extra });
    });
    for (const id of [...st.ls.keys()]) if (!seen.has(id)) st.ls.delete(id);

    // ripples: every kick under a working lantern, every tap on the water
    if (audio.beat > 0.9 && st.lastBeat <= 0.9) { const wk = drawn.filter(d => d.a.state === 'working'); if (wk.length) { const d = wk[Math.floor(hash('r' + audio.kicks) * wk.length)]; st.ripples.push({ x: d.x, y: d.y + d.s * 6, t0: t, a: 0.35 }); } }
    st.lastBeat = audio.beat;
    for (const tap of env.taps) st.ripples.push({ x: tap.x, y: Math.max(wt + 6, tap.y), t0: t, a: 0.8 });
    st.ripples = st.ripples.filter(r => t - r.t0 < 1.3).slice(-30);
    for (const r of st.ripples) {
      const k = (t - r.t0) / 1.3;
      ctx.strokeStyle = `rgba(180, 217, 255, ${(r.a * (1 - k)).toFixed(3)})`; ctx.lineWidth = Math.max(1, s0 * 0.14);
      ctx.beginPath(); ctx.ellipse(r.x, r.y, s0 * (1 + 9 * k), s0 * (0.3 + 2.6 * k), 0, 0, Math.PI * 2); ctx.stroke();
    }
    // the green streaks the done lanterns leave on the water
    st.streaks = st.streaks.filter(q => t - q.t0 < 5);
    for (const q of st.streaks) {
      const k = (t - q.t0) / 5, a = k < 0.1 ? k / 0.1 * 0.8 : k < 0.5 ? mix(0.8, 0.5, (k - 0.1) / 0.4) : 0.5 * (1 - k) / 0.5;
      drawGlow(ctx, glowSprite(env, st.glows, [52, 211, 153]), q.x, wt + (h - wt) * 0.3, s0 * 3, a * 0.7);
      ctx.save(); ctx.translate(q.x, wt + (h - wt) * 0.4); ctx.scale(0.18, 1.7); drawGlow(ctx, glowSprite(env, st.glows, [52, 211, 153]), 0, 0, s0 * 10, a); ctx.restore();
    }

    // at rest: idle lanterns lie unlit along the far bank; one that has finished and lifted off hangs in the sky
    if (!L.strip) {
      (env.idle || []).forEach((a, i) => {
        const hs = hash(a.id), s = s0 * 0.6, x = L.ax1 - (i + 0.5) * Math.min(s * 15, L.span / 6.2), y = wt + (h - wt) * (0.07 + 0.05 * (i % 2)) + Math.sin(t * 0.9 + hs * 9) * s * 0.4;
        drawn.push({ a, x, y, s, rot: Math.sin(t * 0.7 + hs * 5) * 0.04, lit: false, unlit: 0.6, paper: paperOf(a.color), rim: rimOf(a.color), flick: 0, alpha: 0.9, hs });
      });
      const top = Math.max(wt * 0.36, env.y0 + s0 * 3.5);
      list.filter(a => a.state === 'done' && !drawn.some(d => d.a === a)).slice(0, 8).forEach((a, i) => {
        const hs = hash(a.id), s = s0 * 0.46, x = L.ax0 + L.span * (0.05 + 0.9 * (((i * 5 + 2) % 8) + hs * 0.5) / 8) + Math.sin(t * 0.13 + hs * 7) * s * 5, y = mix(top, Math.max(top, wt * 0.82), (i % 3) / 2) + Math.sin(t * 0.4 + hs * 9) * s * 1.4;
        drawn.push({ a, x, y, s, rot: Math.sin(t * 0.5 + hs * 5) * 0.06, lit: true, unlit: 0.3, paper: paperOf(a.color), rim: rimOf(a.color), flick: 0.75 + 0.2 * Math.sin(t * 2.1 + hs * 9), alpha: 0.95, hs, sky: true });
      });
    }

    drawn.sort((p, q) => p.y - q.y);
    for (const d of drawn) {
      const { a, x, y, s, rot, lit, unlit, paper, rim, flick, alpha, hs } = d, p = a.state === 'needs' ? needsPulse(t, hs) : 0;
      const bodyY = y, baseY = y + s * 5.5;                       // the water line is under the lantern
      const gl = flick * (a.state === 'needs' ? 1 : 0.8) * (1 + 0.4 * audio.beat);
      // the lantern's reflection, softly wobbling, and the candle's light on the water
      if (lit && !d.sky) drawGlow(ctx, warm, x, baseY + s * 1.5, s * 7, 0.16 * gl * alpha);
      if (!d.sky) { ctx.save(); ctx.globalAlpha = 0.28 * alpha; ctx.translate(Math.sin(t * 1.3 + hs * 8) * s * 0.12, 0);
      drawLantern(ctx, x, baseY + s * 5.8, s * 0.92, -rot, paper, rim, lit, unlit, true, st.candle);
      ctx.restore(); }
      ctx.globalAlpha = alpha;
      if (lit) drawGlow(ctx, warm, x, bodyY, s * (a.state === 'needs' ? 13 : 8.5), clamp(0.3 + 0.55 * gl));
      drawLantern(ctx, x, bodyY, s, rot, paper, rim, lit, unlit, false, st.candle);
      ctx.globalAlpha = 1;
      if (a.state === 'needs') {
        ctx.strokeStyle = `rgba(255, 176, 32, ${(0.35 + 0.65 * p).toFixed(3)})`; ctx.lineWidth = Math.max(2, s * 0.35);
        ctx.save(); ctx.translate(x, bodyY); ctx.rotate(rot); roundRect(ctx, -s * 3.9, -s * 4.9, s * 7.8, s * 9.8, s * 3.2); ctx.stroke(); ctx.restore();
        drawGlow(ctx, glowSprite(env, st.glows, [255, 176, 32], 0.3), x, bodyY, s * 9, 0.1 + 0.3 * p);
        drawBadge(ctx, 'needs', x + s * 4.8, bodyY - s * 5, s * 2.4 * (1 + 0.25 * p));
      } else if (a.state === 'done') drawBadge(ctx, 'done', x + s * 4.8, bodyY - s * 5, s * 2.3);
      st.spots.push(spot(a, x, bodyY, s * 6));
    }
    st.first = false;
    if (env.rest > 0.01) { ctx.fillStyle = `rgba(0, 3, 10, ${(0.3 * env.rest).toFixed(3)})`; ctx.fillRect(0, 0, w, h); }
  },
};

const ROSE_PAPER = base => [251, 113, 133].map((v, i) => v * 0.8 + base[i] * 0.2);

function lanOf(st, a) {
  let f = st.ls.get(a.id);
  if (!f) {
    st.ls.set(a.id, f = { x: undefined, doneAt: null, streaked: false });
  }
  return f;
}
