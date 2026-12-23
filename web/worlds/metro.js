// METRO: a transit map of what everybody is doing. One track per agent, the tracks of one computer running side by side in its
// colour, and a stop for everything an agent can do. A train stands where its agent is: at EDITING while it edits, at RUNNING
// while a command runs, between two stops when nobody can tell. Needs you: it waits at the first stop under an amber halo.
// Done: it has run to the end of the line, outlined green. Failed: rose, dimmed and perfectly still, the track ahead of it
// dark. A computer with nobody at work keeps one faint, empty track. Music: every kick sends a pulse of light down the
// lines. A tap rings the nearest stop.
import { AMBER, needsPulse, hash, clamp, rgba, rng, drawBadge, machinesOf, ROSE, DONE } from '../engine.js';
import { SANS, makerColor, spot, roundRect, glowSprite, drawGlow, drawCross } from './kit.js';

const STOPS = ['NEEDS YOU', 'THINKING', 'READING', 'BROWSING', 'EDITING', 'RUNNING', 'REPLYING', 'DONE'], LAST = STOPS.length - 1;
const AT = { think: 1, read: 2, web: 3, edit: 4, run: 5, talk: 6 };
const STEEL = [213, 219, 228], WINDOW = [20, 24, 33], BG = '#08090d';
const stopOf = a => (a.state === 'needs' ? 0 : a.state === 'done' ? LAST : AT[a.activity] || 1.5);

function geom(env, rows, bundles) {
  const { w, h, layout } = env, strip = layout === 'strip', G = { strip };
  const labelW = clamp((env.x1 - env.x0) * 0.135, 90, 270);
  G.labelW = labelW; G.x0 = env.x0 + labelW + 14; G.x1 = env.x1 - (strip ? 10 : 34); G.step = (G.x1 - G.x0) / LAST;
  G.top = strip ? 8 : env.y0 + clamp(h * 0.035, 12, 40); G.bot = h - (strip ? 22 : clamp(h * 0.085, 40, 92));
  G.d = strip ? 0 : clamp(h * 0.035, 12, 40);                       // how far every line bends together, at 45 degrees
  const units = rows + Math.max(0, bundles - 1) * 0.8;
  G.row = Math.min((G.bot - G.top - G.d * 1.2) / units, h * (strip ? 0.3 : 0.135));
  G.lw = clamp(G.row * 0.13, 2.5, 11);
  G.th = Math.min(G.row * (strip ? 0.8 : 0.56), G.step * 0.34, h * 0.075); G.L = G.th * 2.3;
  G.y0 = G.top + G.d + ((G.bot - G.top - G.d * 1.2) - units * G.row) * 0.42 + G.row / 2;
  G.sx = i => G.x0 + i * G.step;
  // up between the 3rd and the 4th stop, down again before the last: the same bend for every line, so they stay side by side
  const up = G.sx(2.5) - G.d / 2, down = G.sx(6.5) - G.d / 2;
  G.bend = x => (x < up ? 0 : x < up + G.d ? -(x - up) : x < down ? -G.d : x < down + G.d ? x - down - G.d : 0);
  G.path = [G.x0 - 14, up, up + G.d, down, down + G.d, G.x1 + 14];
  return G;
}

function drawTrain(ctx, G, y, ang, x, a, t, p) {
  const { L, th } = G, mach = a.color, prov = makerColor(a), failed = a.state === 'failed', hx = L / 2, hy = th / 2, nose = Math.floor(hash(a.id) * 3);
  const shape = () => {
    if (nose === 2) return roundRect(ctx, -hx, -hy, L, th, hy * 0.32);
    if (nose === 0) return roundRect(ctx, -hx, -hy, L, th, hy);
    ctx.beginPath(); ctx.moveTo(-hx + hy, -hy); ctx.lineTo(hx - hy * 1.3, -hy); ctx.quadraticCurveTo(hx, -hy * 0.85, hx, 0); ctx.quadraticCurveTo(hx, hy * 0.85, hx - hy * 1.3, hy);
    ctx.lineTo(-hx + hy, hy); ctx.arc(-hx + hy, 0, hy, Math.PI / 2, -Math.PI / 2); ctx.closePath();
  };
  ctx.save(); ctx.translate(x, y); ctx.rotate(ang);
  ctx.save(); shape(); ctx.clip();
  ctx.fillStyle = failed ? 'rgb(107, 114, 128)' : rgba(STEEL); ctx.fillRect(-hx, -hy, L, th);
  ctx.fillStyle = rgba(failed ? mach.map(v => v * 0.55) : mach); ctx.fillRect(-hx, -hy, L * 0.17, th); ctx.fillRect(hx - L * 0.17, -hy, L * 0.17, th);
  ctx.restore();
  // the window, with somebody in it: the jacket is its maker's colour
  ctx.fillStyle = rgba(WINDOW); roundRect(ctx, -L * 0.3, -th * 0.24, L * 0.6, th * 0.48, th * 0.07); ctx.fill();
  ctx.fillStyle = rgba(failed ? prov.map(v => v * 0.6) : prov); roundRect(ctx, -L * 0.1, 0, L * 0.2, th * 0.24, th * 0.05); ctx.fill();
  ctx.fillStyle = failed ? 'rgba(241, 227, 207, 0.6)' : 'rgb(241, 227, 207)'; ctx.beginPath(); ctx.arc(0, -th * 0.08, th * 0.1, 0, Math.PI * 2); ctx.fill();
  shape(); ctx.strokeStyle = a.state === 'done' ? DONE : 'rgba(5, 5, 8, 0.9)'; ctx.lineWidth = Math.max(1.2, th * (a.state === 'done' ? 0.09 : 0.05)); ctx.stroke();
  if (a.state === 'needs') { ctx.strokeStyle = `rgba(255, 176, 32, ${(0.45 + 0.55 * p).toFixed(3)})`; ctx.lineWidth = Math.max(2, th * 0.09); ctx.stroke(); }
  if (a.state === 'working') {                                      // the headlight breathes while it works
    const b = 0.5 + 0.5 * Math.sin(t * Math.PI / 0.6 + hash(a.id) * 9);
    ctx.fillStyle = `rgba(255, 247, 217, ${(0.45 + 0.5 * b).toFixed(3)})`; ctx.beginPath(); ctx.arc(hx - th * 0.13, 0, th * 0.1, 0, Math.PI * 2); ctx.fill();
  }
  if (failed) drawCross(ctx, 0, 0, th * 0.9, ROSE);
  ctx.restore();
}

export default {
  id: 'metro', name: 'Metro', accent: [239, 68, 68],

  init(env) {
    const { w, h } = env, c = env.makeCanvas(w, h), g = c.getContext('2d'), r = rng(0.31);
    g.fillStyle = BG; g.fillRect(0, 0, w, h);
    if (env.layout !== 'strip') {                                   // a faint city behind the map: blocks, a park, a river
      g.save(); g.translate(w / 2, h / 2); g.rotate(-0.12); g.translate(-w * 0.6, -h * 0.75);
      const s = clamp(h * 0.085, 40, 110);
      for (let y = 0; y < h * 1.6; y += s) for (let x = 0; x < w * 1.25; x += s * 1.5) {
        g.fillStyle = r() < 0.08 ? 'rgba(52, 211, 153, 0.035)' : `rgba(148, 170, 220, ${(0.018 + r() * 0.022).toFixed(3)})`;
        g.fillRect(x, y, s * 1.5 - s * 0.14, s - s * 0.14);
      }
      g.restore();
      g.strokeStyle = 'rgba(56, 130, 200, 0.12)'; g.lineWidth = h * 0.085; g.lineCap = 'round';
      g.beginPath(); g.moveTo(-40, h * 0.9); g.bezierCurveTo(w * 0.28, h * 0.62, w * 0.55, h * 1.06, w + 40, h * 0.64); g.stroke();
    }
    return { bg: c, spots: [], glows: new Map(), ys: new Map(), xs: new Map(), pulses: [], dings: [], lastBeat: 0, row: 0, at: new Map() };
  },

  frame(ctx, st, env) {
    const { w, h, t, audio } = env, dt = env.dt || 0.05, list = env.agents, ms = machinesOf(env);
    ctx.drawImage(st.bg, 0, 0, w, h);
    // the tracks: every computer's agents side by side, one faint track for a computer where nobody works
    const tracks = [], sets = [];
    let u = 0;
    ms.forEach((m, k) => {
      const mine = list.filter(a => a.mi === k);
      for (const a of mine.length ? mine : [null]) tracks.push({ m, a, k, id: a ? a.id : '-' + m.id, u: u++ });
      sets.push({ m, k, empty: !mine.length }); u += 0.8;
    });
    const G = geom(env, tracks.length, ms.length), ease = (map, id, v, rate) => { const o = map.get(id), n = o == null ? v : o + (v - o) * Math.min(1, dt * rate); map.set(id, n); return n; };
    for (const tr of tracks) tr.y = ease(st.ys, tr.id, G.y0 + tr.u * G.row, 5);
    for (const id of [...st.ys.keys()]) if (!tracks.some(q => q.id === id)) { st.ys.delete(id); st.xs.delete(id); st.at.delete(id); }

    // the lines
    ctx.lineJoin = 'round'; ctx.lineCap = 'round';
    for (const tr of tracks) {
      ctx.strokeStyle = rgba(tr.m.color, tr.a ? (tr.a.state === 'failed' ? 0.4 : 1) : 0.22); ctx.lineWidth = G.lw;
      ctx.beginPath(); G.path.forEach((x, i) => (i ? ctx.lineTo(x, tr.y + G.bend(x)) : ctx.moveTo(x, tr.y + G.bend(x)))); ctx.stroke();
    }
    // the stops: one white capsule across all the tracks of a computer
    const cr = G.lw * 1.15, wait = list.some(a => a.state === 'needs');
    for (const s of sets) {
      const of = tracks.filter(q => q.k === s.k), ya = Math.min(...of.map(q => q.y)), yb = Math.max(...of.map(q => q.y));
      for (let i = 0; i <= LAST; i++) {
        const x = G.sx(i), b = G.bend(x), v = clamp((audio.bands[(i * 2) % 16] || 0) * 1.4);
        ctx.globalAlpha = s.empty ? 0.3 : 1;
        roundRect(ctx, x - cr, ya + b - cr, cr * 2, yb - ya + cr * 2, cr); ctx.fillStyle = v > 0.05 ? rgba([8 + 120 * v, 9 + 130 * v, 13 + 150 * v]) : BG; ctx.fill();
        ctx.strokeStyle = 'rgb(236, 240, 247)'; ctx.lineWidth = Math.max(1.4, G.lw * 0.42); ctx.stroke();
      }
      ctx.globalAlpha = s.empty ? 0.5 : 1;
      // whose lines these are
      const fs = clamp(Math.min(G.row * 0.42, G.labelW * 0.13), 10, 34), y = (ya + yb) / 2, room = G.labelW * 0.72;
      ctx.fillStyle = rgba(s.m.color); ctx.textAlign = 'left'; ctx.textBaseline = 'middle'; ctx.font = `800 ${fs}px ${SANS}`;
      const long = ctx.measureText(s.m.label).width;
      if (long > room) ctx.font = `800 ${Math.max(9, fs * room / long)}px ${SANS}`;
      ctx.fillText(ctx.measureText(s.m.label).width > room * 1.15 ? s.m.code : s.m.label, env.x0, y);
      ctx.globalAlpha = 1;
    }
    // what each stop means
    const ls = clamp(Math.min(G.step * 0.125, h * 0.022), 8, 26);
    ctx.textAlign = 'center'; ctx.textBaseline = 'top'; ctx.font = `750 ${ls}px ${SANS}`;
    const under = Math.max(...tracks.map(q => q.y)) + (G.strip ? G.th * 0.62 : Math.max(G.row * 0.75, 44));
    for (let i = 0; i <= LAST; i++) {
      const here = list.some(a => Math.abs(stopOf(a) - i) < 0.1);
      ctx.fillStyle = i === 0 && wait ? AMBER : here ? 'rgb(236, 240, 247)' : 'rgba(150, 160, 180, 0.62)';
      ctx.fillText(STOPS[i], G.sx(i), Math.min(under, h - ls * 1.3));
    }

    // the ear: every kick sends a pulse of light down the lines
    if (audio.beat > 0.9 && st.lastBeat <= 0.9) st.pulses.push(t);
    st.lastBeat = audio.beat; st.pulses = st.pulses.filter(p => t - p < 1.6);
    const white = glowSprite(env, st.glows, [255, 255, 255]);
    for (const p of st.pulses) for (const tr of tracks) {
      const k = (t - p) / 1.6, x = G.x0 + (G.x1 - G.x0) * k;
      drawGlow(ctx, white, x, tr.y + G.bend(x), G.lw * 3, 0.8 * (1 - k));
    }
    for (const tap of env.taps) {
      const i = clamp(Math.round((tap.x - G.x0) / G.step), 0, LAST), tr = tracks.reduce((p, q) => (Math.abs(q.y - tap.y) < Math.abs(p.y - tap.y) ? q : p));
      st.dings.push({ x: G.sx(i), y: tr.y + G.bend(G.sx(i)), t0: t, c: tr.m.color });
    }
    st.dings = st.dings.filter(d => t - d.t0 < 0.7);
    for (const d of st.dings) {
      const k = (t - d.t0) / 0.7;
      ctx.strokeStyle = rgba(d.c, 0.9 * (1 - k)); ctx.lineWidth = G.lw * 0.6; ctx.beginPath(); ctx.arc(d.x, d.y, G.lw * (1.6 + 5 * k), 0, Math.PI * 2); ctx.stroke();
    }

    // the trains
    st.spots = [];
    for (const tr of tracks) {
      const a = tr.a; if (!a) continue;
      if (a.state !== 'failed') st.at.set(a.id, stopOf(a)); else if (!st.at.has(a.id)) st.at.set(a.id, AT[a.activity] || 1.5);
      const at = st.at.get(a.id), tx = G.sx(at) + (at === 0 ? G.L * 0.12 : 0);
      if (a.state === 'failed') {                                    // nothing gets past it
        ctx.strokeStyle = 'rgba(5, 6, 10, 0.75)'; ctx.lineWidth = G.lw * 1.3; ctx.beginPath();
        for (let x = tx, first = true; x <= G.x1; x += 4, first = false) first ? ctx.moveTo(x, tr.y + G.bend(x)) : ctx.lineTo(x, tr.y + G.bend(x));
        ctx.stroke();
      }
      let x = st.xs.get(a.id);
      if (x == null) x = env.t < 1.5 || a.state === 'failed' ? tx : G.x0 - 14;
      const d = tx - x, v = G.step * 1.5 * dt * (1 - 0.5 * env.rest);
      x = a.state === 'failed' || Math.abs(d) < 0.3 ? tx : x + clamp(d * (1 - Math.exp(-dt * 2.6)), -v, v);
      st.xs.set(a.id, x);
      const y = tr.y + G.bend(x), ang = Math.atan2(G.bend(x + 3) - G.bend(x - 3), 6) * 0.9, p = a.state === 'needs' ? needsPulse(t, hash(a.id)) : 0;
      if (a.state === 'needs') drawGlow(ctx, glowSprite(env, st.glows, [255, 176, 32], 0.3), x, y, G.L * 0.95, 0.35 + 0.5 * p);
      // a little shake while it rolls
      drawTrain(ctx, G, y + (Math.abs(d) > 2 && a.state !== 'failed' ? Math.sin(t * 40) * G.th * 0.012 : 0), ang, x, a, t, p);
      if (a.state === 'needs' || a.state === 'done') drawBadge(ctx, a.state, x + G.L * 0.5, y - G.th * 0.55, G.th * (G.strip ? 0.42 : 0.32) * (1 + 0.25 * p), a.color);
      st.spots.push(spot(a, x, y, G.th * 0.62));
    }
    if (env.rest > 0.01) { ctx.fillStyle = `rgba(0, 0, 0, ${(0.3 * env.rest).toFixed(3)})`; ctx.fillRect(0, 0, w, h); }
  },
};
