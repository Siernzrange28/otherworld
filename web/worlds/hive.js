// HIVE: a flower meadow at golden hour and a hive with one comb per computer, on a stand at the right. (Amber belongs to the
// needs-you mark alone, so the golden hour is cream, tan and brown.) Each agent is a bee, a cream belly with two dark stripes
// and a chest in its computer's colour: working, it flies a figure-8 between a flower and its comb; needs you, it flies to
// the left of the meadow and hovers upright inside an amber waggle trail under an amber "!"; done, it shows a green check,
// then carries its load into the comb and a cell fills with honey (today's count per computer, reset at midnight); failed,
// it lies on the grass in rose, perfectly still, and a cell cracks grey. Music speeds the bees and makes the honey shimmer;
// a tap sends up a puff of pollen. Nobody here: the flowers, the full combs and one bee drifting slowly.
import { needsPulse, hash, rng, clamp, rgba, drawBadge, drawZzz, machinesOf, ROSE } from '../engine.js';
import { SANS, ordered, spot, roundRect, glowSprite, drawGlow } from './kit.js';

const INK = 'rgb(20, 13, 5)', CREAM = [246, 235, 200], BROWN = [139, 115, 85];
const PETALS = ['#F472B6', '#F8FAFC', '#C084FC', '#C7D2FE', '#FB7185', '#93C5FD'];
const NCELL = 12;

function layout(env) {
  const { w, h } = env, strip = env.layout === 'strip';
  const L = { strip };
  L.ax0 = env.x0; L.ax1 = env.x1; L.ms = machinesOf(env);
  const M = L.ms.length;
  L.horizon = strip ? h * 0.52 : env.layout === 'tall' ? h * 0.6 : h * 0.58;
  L.ground = strip ? h * 0.93 : h * 0.95;
  L.s = strip ? 1.5 : clamp(Math.min(w, h * 1.5) / 230, 4, 9);
  const secs = [];
  if (strip) {
    const sw = Math.min(70, (w * 0.28) / Math.max(3, M)), gap = 3, x0 = L.ax1 - M * (sw + gap);
    const r = (sw - 6) / 7.83;
    for (let k = 0; k < M; k++) secs.push(section(k, x0 + k * (sw + gap), 4, sw, h - 8, r, 4, 3, 'left'));
    L.board = null;
  } else {
    // the board grows with the number of computers, up to a little over half of the meadow
    const most = (L.ax1 - L.ax0) * (env.layout === 'tall' ? 0.62 : 0.55), pad = most * 0.025;
    const bottom = h * (env.layout === 'tall' ? 0.5 : 0.54);
    const sw = Math.min((most - (M + 1) * pad) / M, most * 0.29, (bottom - env.y0 - pad * 2) / 1.63), bw = M * sw + (M + 1) * pad, bx1 = L.ax1, bx0 = bx1 - bw, padS = sw * 0.06;
    const r = (sw - 2 * padS) / (3 * 1.74 + 0.87);
    const sh = 6.5 * r + 0.6 * 3 + 2.4 * r + 2 * padS, labelH = r * 1.5;
    const by = bottom - (sh + labelH + pad * 2);
    for (let k = 0; k < M; k++) secs.push(section(k, bx0 + pad + k * (sw + pad), by + pad, sw, sh, r, 3, 4, 'bottom'));
    L.board = { x: bx0, y: by, w: bw, h: sh + labelH + pad * 2, labelY: by + pad + sh + labelH * 0.55 };
  }
  L.secs = secs;
  return L;
}
function section(k, x, y, w, h, r, cols, rows, entr) {
  const sec = { k, x, y, w, h, r, cols, rows, cells: [] };
  const dx = r * 1.74, padS = w * 0.06, cw = cols * dx + dx / 2;
  const ox = x + (w - cw) / 2 + dx * 0.5 + (entr === 'left' ? w * 0.03 : 0), oy = y + padS + r;
  for (let i = 0; i < cols * rows; i++) {
    const c = i % cols, row = Math.floor(i / cols);
    sec.cells.push({ x: ox + c * dx + (row % 2 ? dx / 2 : 0), y: oy + row * (r * 1.5 + 0.6) });
  }
  sec.ent = entr === 'left' ? { x: x - 3, y: y + h / 2 } : { x: x + w / 2, y: y + h - 1.1 * r - padS * 0.5 };
  return sec;
}
function hexPath(g, x, y, r) {
  g.beginPath();
  for (let k = 0; k < 6; k++) { const a = k * Math.PI / 3 + Math.PI / 6; k ? g.lineTo(x + r * Math.cos(a), y + r * Math.sin(a)) : g.moveTo(x + r * Math.cos(a), y + r * Math.sin(a)); }
  g.closePath();
}

function prerender(env, L, flowers) {
  const { w, h } = env, c = env.makeCanvas(w, h), g = c.getContext('2d'), rand = rng(0.77);
  // the golden-hour sky, with a pale cream sun low behind the meadow
  const sky = g.createLinearGradient(0, 0, 0, L.horizon);
  sky.addColorStop(0, '#1F2D4D'); sky.addColorStop(0.45, '#6E5C66'); sky.addColorStop(0.8, '#C4957F'); sky.addColorStop(1, '#E3C9B0');
  g.fillStyle = sky; g.fillRect(0, 0, w, L.horizon + 2);
  const sx = L.ax0 + (L.ax1 - L.ax0) * 0.14, sy = L.horizon - h * 0.05, sr = Math.max(w, h) * 0.6;
  const sun = g.createRadialGradient(sx, sy, 0, sx, sy, sr);
  sun.addColorStop(0, 'rgba(250, 242, 214, 0.9)'); sun.addColorStop(0.08, 'rgba(246, 235, 200, 0.5)'); sun.addColorStop(1, 'rgba(246, 235, 200, 0)');
  g.fillStyle = sun; g.fillRect(0, 0, w, L.horizon + 2);
  // far hills and a treeline
  g.fillStyle = '#4a4a3a';
  g.beginPath(); g.moveTo(0, L.horizon);
  for (let x = 0; x <= w + 40; x += 40) g.lineTo(x, L.horizon - (0.03 + 0.03 * Math.sin(x / w * 5 + 1) + rand() * 0.012) * h);
  g.lineTo(w, L.horizon); g.fill();
  g.fillStyle = '#26301a';
  for (let x = -10; x < w; x += 6 + rand() * 12 * (L.strip ? 0.4 : 1)) {
    const tw = (8 + rand() * 22) * (L.strip ? 0.5 : h / 600), th = tw * (1 + rand() * 0.8);
    g.beginPath(); g.ellipse(x, L.horizon - th * 0.2, tw, th, 0, 0, Math.PI * 2); g.fill();
  }
  // the meadow
  const gr = g.createLinearGradient(0, L.horizon - 2, 0, h);
  gr.addColorStop(0, '#34401f'); gr.addColorStop(0.5, '#243216'); gr.addColorStop(1, '#141d0d');
  g.fillStyle = gr; g.fillRect(0, L.horizon - 2, w, h - L.horizon + 2);
  // long cream beams of low sun across the grass
  if (!L.strip) {
    for (let k = 0; k < 5; k++) {
      const bx = sx + (k - 1) * w * 0.13, bg = g.createLinearGradient(sx, sy, bx + w * 0.3, h);
      bg.addColorStop(0, 'rgba(246, 235, 200, 0.06)'); bg.addColorStop(1, 'rgba(246, 235, 200, 0)');
      g.fillStyle = bg; g.beginPath(); g.moveTo(sx - 8, sy); g.lineTo(sx + 8, sy); g.lineTo(bx + w * 0.34, h); g.lineTo(bx + w * 0.16, h); g.closePath(); g.fill();
    }
  }
  // the hive stand: two posts and a board, behind the combs
  if (L.board) {
    const B = L.board;
    g.fillStyle = '#2b2016';
    g.fillRect(B.x + B.w * 0.08, B.y + B.h, B.w * 0.035, L.ground - (B.y + B.h) - (L.ground - L.horizon) * 0.08);
    g.fillRect(B.x + B.w * 0.885, B.y + B.h, B.w * 0.035, L.ground - (B.y + B.h) - (L.ground - L.horizon) * 0.08);
    g.fillStyle = '#4a3826'; roundRect(g, B.x, B.y, B.w, B.h, 14); g.fill();
    g.strokeStyle = '#15100A'; g.lineWidth = 3; roundRect(g, B.x, B.y, B.w, B.h, 14); g.stroke();
    g.fillStyle = 'rgba(255, 255, 255, 0.05)'; g.fillRect(B.x + 8, B.y + 6, B.w - 16, 3);
  }
  // flowers, far to near
  flowers.sort((a, b) => a.y - b.y);
  for (const f of flowers) {
    const sz = f.sz;
    g.strokeStyle = '#3F6B2A'; g.lineWidth = Math.max(1.5, sz * 0.14);
    g.beginPath(); g.moveTo(f.x - sz * 0.25, f.y + sz * 3.4); g.quadraticCurveTo(f.x - sz * 0.5, f.y + sz * 1.6, f.x, f.y + sz * 0.5); g.stroke();
    g.fillStyle = '#3F6B2A';
    g.beginPath(); g.ellipse(f.x + sz * 0.5, f.y + sz * 2.3, sz * 0.7, sz * 0.28, -0.5, 0, Math.PI * 2); g.fill();
    for (let k = 0; k < 5; k++) {
      const a = k * 2 * Math.PI / 5 + f.rot;
      g.fillStyle = PETALS[f.p]; g.beginPath(); g.arc(f.x + sz * 0.95 * Math.cos(a), f.y + sz * 0.95 * Math.sin(a), sz * 0.62, 0, Math.PI * 2); g.fill();
    }
    g.fillStyle = '#FDF2F8'; g.beginPath(); g.arc(f.x, f.y, sz * 0.42, 0, Math.PI * 2); g.fill();     // pale pink heart, not amber
  }
  // grass blades in front
  g.fillStyle = '#16210d';
  for (let x = 0; x < w; x += 1.5 + rand() * 3) {
    const bh = (L.strip ? 3 : h * 0.02) * (0.4 + rand() * 1.2);
    g.fillRect(x, L.ground - bh * 0.5, 1.4, bh + (h - L.ground) + 2);
  }
  g.fillStyle = '#101809'; g.fillRect(0, L.ground + (h - L.ground) * 0.5, w, h);
  // the combs: frames and empty cells
  for (const sec of L.secs) {
    roundRect(g, sec.x - 1, sec.y - 1, sec.w + 2, sec.h + 2, 4);
    g.fillStyle = '#15100A'; g.fill();
    roundRect(g, sec.x, sec.y, sec.w, sec.h, 4);
    g.fillStyle = rgba(BROWN.map(v => v * 0.45)); g.fill();
    g.strokeStyle = rgba(L.ms[sec.k].color, 0.7); g.lineWidth = Math.max(1, sec.r * 0.07); g.stroke();
    for (const cell of sec.cells) {
      hexPath(g, cell.x, cell.y, sec.r - 0.4);
      g.fillStyle = rgba(BROWN.map((v, i) => v * 0.6 * 0.88 + L.ms[sec.k].color[i] * 0.12)); g.fill();
      g.strokeStyle = rgba(L.ms[sec.k].color, 0.38); g.lineWidth = Math.max(0.6, sec.r * 0.04); g.stroke();
    }
    g.fillStyle = 'rgb(5, 4, 3)'; g.beginPath(); g.ellipse(sec.ent.x, sec.ent.y, sec.r * 0.9, sec.r * 0.7, 0, 0, Math.PI * 2); g.fill();
    g.strokeStyle = rgba(L.ms[sec.k].color, 0.5); g.lineWidth = Math.max(1, sec.r * 0.06); g.stroke();
  }
  return c;
}

// the bee (12 x 8 units, facing right): frame 0/1 wings flicker, 2 waiting (wings open), 3 fallen
function drawBee(ctx, x, y, s, dir, frame, thorax, variant, rose) {
  const curled = (variant & 1) === 1, narrow = (variant & 2) === 2, lying = frame === 3;
  ctx.save();
  ctx.translate(x, y); ctx.scale(s * dir, s); ctx.translate(-6, -4);
  const wing = (rx, ry, rw, rh, ang) => {
    ctx.beginPath(); ctx.ellipse(rx + rw / 2, ry + rh / 2, rw / 2, rh / 2, ang, 0, Math.PI * 2);
    ctx.fillStyle = 'rgba(230, 245, 255, 0.7)'; ctx.fill();
    ctx.strokeStyle = 'rgba(110, 122, 140, 0.8)'; ctx.lineWidth = 0.35; ctx.stroke();
  };
  const ww = narrow ? 4.6 : 3.6, wh = narrow ? 1.8 : 2.5;
  if (frame === 0) { wing(4.0, 0.8, ww, wh, -0.35); wing(3.0, 1.6, ww * 0.8, wh * 0.8, -0.15); }
  else if (frame === 1) { wing(2.4, 1.8, ww + 0.6, wh * 0.7, 0.05); wing(1.8, 2.3, (ww + 0.6) * 0.8, wh * 0.6, 0.12); }
  else if (frame === 2) { wing(4.8, 0.6, ww * 0.85, wh + 0.4, -0.9); wing(3.2, 0.8, ww * 0.8, wh + 0.2, -0.45); }
  else wing(1.2, 1.9, ww + 0.6, wh * 0.6, 0.08);
  ctx.fillStyle = INK; ctx.beginPath(); ctx.moveTo(1.1, 4.8); ctx.lineTo(0.35, 5.2); ctx.lineTo(1.2, 5.6); ctx.closePath(); ctx.fill();
  ctx.fillStyle = rose || 'rgb(233, 223, 196)'; ctx.beginPath(); ctx.ellipse(3.5, 5.2, 2.7, 2.2, 0, 0, Math.PI * 2); ctx.fill();
  ctx.save(); ctx.beginPath(); ctx.ellipse(3.5, 5.2, 2.7, 2.2, 0, 0, Math.PI * 2); ctx.clip();
  ctx.fillStyle = 'rgba(20, 13, 5, 0.95)'; ctx.fillRect(2.3, 2.8, 0.95, 5); ctx.fillRect(3.9, 2.8, 0.95, 5);
  ctx.restore();
  ctx.strokeStyle = 'rgba(20, 13, 5, 0.9)'; ctx.lineWidth = 0.45; ctx.beginPath(); ctx.ellipse(3.5, 5.2, 2.5, 2.0, 0, 0, Math.PI * 2); ctx.stroke();
  ctx.fillStyle = thorax; ctx.beginPath(); ctx.ellipse(7.6, 5.05, 2.0, 1.75, 0, 0, Math.PI * 2); ctx.fill();
  ctx.strokeStyle = 'rgba(20, 20, 20, 0.55)'; ctx.lineWidth = 0.45; ctx.beginPath(); ctx.ellipse(7.6, 5.05, 1.8, 1.55, 0, 0, Math.PI * 2); ctx.stroke();
  ctx.fillStyle = INK; ctx.beginPath(); ctx.ellipse(10.35, 5.15, 1.05, 1.15, 0, 0, Math.PI * 2); ctx.fill();
  if (!lying) { ctx.fillStyle = 'rgba(217, 209, 186, 0.9)'; ctx.beginPath(); ctx.arc(10.7, 4.9, 0.32, 0, Math.PI * 2); ctx.fill(); }
  ctx.strokeStyle = INK; ctx.lineWidth = 0.4; ctx.beginPath(); ctx.moveTo(10.3, 4.2);
  if (lying) ctx.quadraticCurveTo(11.3, 4.4, 11.3, 6.9);
  else if (curled) { ctx.quadraticCurveTo(9.8, 1.8, 11.0, 1.3); ctx.quadraticCurveTo(11.6, 1.3, 11.3, 2.3); }
  else { ctx.lineTo(10.8, 2.7); ctx.lineTo(11.5, 1.8); }
  ctx.stroke();
  ctx.beginPath();
  for (const lx of [6.5, 7.5, 8.5]) { if (lying) { ctx.moveTo(lx, 3.6); ctx.lineTo(lx + 0.3, 2.0); } else { ctx.moveTo(lx, 6.6); ctx.lineTo(lx - 0.4, 7.5); } }
  ctx.stroke();
  ctx.restore();
}

function hexFill(ctx, cx, cy, r, scale, a, sh) {
  const rr = r * scale;
  ctx.globalAlpha = clamp(a);
  hexPath(ctx, cx, cy, rr - 0.4);
  ctx.fillStyle = 'rgb(240, 222, 160)'; ctx.fill();
  hexPath(ctx, cx, cy, rr * 0.62);
  ctx.fillStyle = 'rgb(248, 237, 190)'; ctx.fill();
  ctx.fillStyle = `rgba(255, 252, 236, ${(0.35 + 0.5 * sh).toFixed(3)})`;
  ctx.beginPath(); ctx.arc(cx - rr * 0.28, cy - rr * 0.3, rr * 0.2, 0, Math.PI * 2); ctx.fill();
  ctx.globalAlpha = 1;
}

export default {
  id: 'hive', name: 'Hive', accent: [214, 188, 150],

  init(env) {
    const L = layout(env), { w, h } = env, rand = rng(0.2);
    const flowers = [], n = L.strip ? 14 : Math.round(clamp(w / 52, 24, 44));
    for (let i = 0; i < n; i++) {
      const y = L.horizon + (L.ground - L.horizon) * (0.1 + 0.8 * Math.pow(rand(), 0.8)), k = (y - L.horizon) / (L.ground - L.horizon);
      const sz = (L.strip ? 2.0 : (h / 1080) * (6 + 15 * k)) * (0.8 + rand() * 0.4);
      flowers.push({ x: (i + 0.2 + rand() * 0.6) / n * w, y: L.strip ? L.horizon + (L.ground - L.horizon) * (0.1 + 0.4 * rand()) : y, sz, p: Math.floor(rand() * PETALS.length), rot: rand() * 6 });
    }
    const motes = Array.from({ length: L.strip ? 12 : 44 }, () => ({ x: rand(), y: rand(), v: 4 + rand() * 10, ph: rand() * 6, r: 0.8 + rand() * 1.6 }));
    return { L, spots: [], flowers, bg: prerender(env, L, flowers.map(f => ({ ...f }))), glows: new Map(), bees: new Map(), motes, puffs: [],
      day: -1, done: new Map(), failed: new Map(), honey: L.ms.map(() => []), first: true, drift: 0 };
  },

  frame(ctx, st, env) {
    const { w, h, t, audio } = env, L = st.L, dt = env.dt || 0.05, s = L.s;
    ctx.drawImage(st.bg, 0, 0, w, h);
    st.spots = [];
    const list = ordered(env.agents);

    // today's tally per machine (the local day rolls it over)
    const day = env.clock.day + env.clock.month * 40 + env.clock.year * 500;
    if (day !== st.day) { st.day = day; st.done.clear(); st.failed.clear(); st.honey = L.ms.map(() => []); }
    for (const a of list) {
      const m = a.mi;
      if ((a.state === 'done') && !st.done.has(a.id)) {
        st.done.set(a.id, m); st.failed.delete(a.id);
        const b = beeOf(st, a);
        b.doneAt = st.first ? null : t;                          // a run that was already finished when we looked does not fly
        st.honey[m].push(st.first ? -99 : t + 3.4);
      } else if (a.state === 'failed' && !st.done.has(a.id)) st.failed.set(a.id, m);
    }

    // the ear: a cream glow behind the combs on every kick
    if (L.board) {
      const B = L.board, cg = glowSprite(env, st.glows, CREAM);
      drawGlow(ctx, cg, B.x + B.w / 2, B.y + B.h / 2, B.w * 0.75, 0.1 + 0.3 * audio.beat + 0.2 * audio.level);
    }
    // honey and cracks
    for (const sec of L.secs) {
      const hon = st.honey[sec.k], nd = Math.min(NCELL, hon.length), nf = Math.min(NCELL - nd, [...st.failed.values()].filter(m => m === sec.k).length);
      for (let i = 0; i < nd; i++) {
        const q = clamp((t - hon[i]) / 0.7), cell = sec.cells[i];
        if (q <= 0) continue;
        const sh = clamp((audio.bands[(i * 3 + sec.k) % 16] || 0) * 1.5);
        hexFill(ctx, cell.x, cell.y, sec.r, 1 + 0.5 * Math.sin(Math.PI * q) * (q < 1 ? 1 : 0), q, sh);
      }
      for (let i = nd; i < nd + nf; i++) {
        const cell = sec.cells[i];
        hexPath(ctx, cell.x, cell.y, sec.r - 0.4); ctx.fillStyle = 'rgb(96, 98, 104)'; ctx.fill();
        ctx.strokeStyle = 'rgb(30, 31, 36)'; ctx.lineWidth = Math.max(1, sec.r * 0.09); ctx.beginPath();
        ctx.moveTo(cell.x - sec.r * 0.4, cell.y - sec.r * 0.5); ctx.lineTo(cell.x + sec.r * 0.05, cell.y); ctx.lineTo(cell.x - sec.r * 0.15, cell.y + sec.r * 0.55); ctx.stroke();
      }
      // the count on a dark plate
      const nDone = [...st.done.values()].filter(m => m === sec.k).length, nFail = [...st.failed.values()].filter(m => m === sec.k).length;
      const text = `${L.ms[sec.k].label}  ${nDone}` + (nFail ? `  ×${nFail}` : '');
      const fs = L.strip ? 9 : Math.min(Math.max(11, sec.r * 0.62), sec.w * 1.5 / text.length), ty = L.board ? L.board.labelY : sec.y + sec.h - 3;
      ctx.font = `800 ${fs}px ${SANS}`; ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
      const tw = ctx.measureText(text).width + fs * 0.8;
      if (!L.strip) { ctx.fillStyle = 'rgba(21, 16, 10, 0.82)'; roundRect(ctx, sec.x + sec.w / 2 - tw / 2, ty - fs * 0.8, tw, fs * 1.6, fs * 0.4); ctx.fill(); ctx.fillStyle = 'rgb(255, 244, 214)'; ctx.fillText(text, sec.x + sec.w / 2, ty + 0.5); }
    }

    // pollen motes drifting in the low sun
    ctx.fillStyle = 'rgba(246, 235, 200, 0.35)';
    for (const m of st.motes) {
      const x = ((m.x * w + t * m.v * (1 - 0.6 * env.rest)) % w + w) % w, y = L.horizon + (L.ground - L.horizon) * (0.05 + 0.9 * m.y) + Math.sin(t * 0.7 + m.ph) * h * 0.012;
      ctx.beginPath(); ctx.arc(x, y, m.r * (L.strip ? 0.6 : h / 900), 0, Math.PI * 2); ctx.fill();
    }

    // the bees
    const seen = new Set(), needsList = list.filter(a => a.state === 'needs'), failedList = list.filter(a => a.state === 'failed');
    const span = L.ax1 - L.ax0;
    const wing = (b, a) => Math.floor(t * (10 + 8 * audio.bass) + b.ph * 7) % 2;
    // flowers a bee may visit: inside the safe area, left of the comb
    const comb0 = L.secs[0].x;
    const visit = L.flowers || (L.flowers = st.flowers.filter(f => f.x > L.ax0 + 30 && f.x < comb0 - 60));
    const pool = visit.length ? visit : st.flowers;
    const ordList = list.concat(); const drawn = [];
    ordList.forEach(a => {
      seen.add(a.id);
      const b = beeOf(st, a), m = a.mi, sec = L.secs[m], thorax = rgba(a.color), variant = Math.floor(hash(a.id) * 4);
      const hs = hash(a.id);
      let x, y, dir = b.dir || 1, frame = wing(b, a), alpha = 1, mode = a.state, extra = null;
      if (a.state === 'working') {
        const ent = sec.ent, ex = L.strip ? ent.x - 3 : ent.x - 10 - (hs * 40), ey = L.strip ? ent.y : ent.y + (L.strip ? 0 : h * 0.045) + hs * h * 0.07;
        const cand = pool.filter(f => f.x < ex - Math.max(60, (ex - L.ax0) * 0.18));
        const fl = (cand.length ? cand : pool)[Math.floor(hash(a.id + 'f') * (cand.length || pool.length)) % (cand.length || pool.length)];
        const fx = fl.x, fy = fl.y - fl.sz * 0.6;
        const period = (9 + hs * 6) * (1 + 0.8 * env.rest);
        b.th = (b.th || hs * 6.28) + dt * 2 * Math.PI / period * (1 + 0.6 * audio.level + 0.3 * audio.beat);
        const cx = (fx + ex) / 2, cy = (fy + ey) / 2, ax = (ex - fx) / 2, ay = (ey - fy) / 2, lift = L.strip ? h * 0.1 : h * 0.045;
        const tx = cx + ax * Math.sin(b.th), ty = cy + ay * Math.sin(b.th) + lift * Math.sin(2 * b.th);
        if (b.x === undefined) { b.x = tx; b.y = ty; b.fade = 0; }
        const k = 1 - Math.exp(-dt * 5);
        b.x += (tx - b.x) * k; b.y += (ty - b.y) * k;
        dir = Math.cos(b.th) >= 0 ? 1 : -1; b.fade = Math.min(1, (b.fade || 0) + dt / 0.6);
        alpha = b.fade; x = b.x; y = b.y;
      } else if (a.state === 'needs') {
        const k = needsList.indexOf(a), per = L.strip ? 12 : 3;
        const tx = L.ax0 + (L.strip ? 40 : span * 0.05) + (k % per) * (L.strip ? 34 : Math.max(s * 17, span * 0.1)), ty = L.strip ? h * 0.55 : L.horizon + (L.ground - L.horizon) * (0.42 - Math.floor(k / per) * 0.2);
        if (b.x === undefined) { b.x = tx; b.y = ty; }
        const kk = 1 - Math.exp(-dt * 2.4); b.x += (tx - b.x) * kk; b.y += (ty - b.y) * kk;
        x = b.x; y = b.y + Math.sin(t * Math.PI / 0.9 + hs * 6) * s * 0.5; frame = 2; dir = 1; b.th = undefined;
        extra = { tx, ty };
      } else if (a.state === 'failed') {
        const k = failedList.indexOf(a);
        if (b.x === undefined || b.mode !== 'failed') { b.x = L.ax0 + (L.strip ? 60 : span * 0.06) + k * s * 17 % (comb0 - L.ax0 - span * 0.1); b.y = L.strip ? h * 0.85 : L.ground - (L.ground - L.horizon) * 0.03 + (k % 2) * s * 3; }
        x = b.x; y = b.y; frame = 3; dir = 1;
      } else if (a.state === 'done') {
        if (b.doneAt == null) return;                     // already finished before we looked: not drawn
        const ent = sec.ent, hold = 1.0, k = clamp((t - b.doneAt - hold) / 2.2);
        if (b.sx === undefined) { b.sx = b.x !== undefined ? b.x : ent.x - 200; b.sy = b.y !== undefined ? b.y : ent.y + s * 10; }
        const ex = ent.x - (L.strip ? 1 : 0), ey = ent.y + (L.strip ? 0 : s * 2);
        if (k <= 0) { x = b.sx; y = b.sy; } else {
          const e = k * k * (3 - 2 * k), mx = (b.sx + ex) / 2, my = b.sy + s * 4;
          x = (1 - e) * (1 - e) * b.sx + 2 * (1 - e) * e * mx + e * e * (ex + (L.strip ? s * 14 : 0));
          y = (1 - e) * (1 - e) * b.sy + 2 * (1 - e) * e * my + e * e * (ey - (L.strip ? 0 : s * 9));
          dir = ex >= b.sx ? 1 : -1; if (L.strip) dir = 1;
        }
        alpha = k > 0.8 ? clamp((1 - k) / 0.2) : 1; if (t - b.doneAt > 3.4) return;
        extra = { k };
      }
      b.mode = a.state; b.dir = dir;
      drawn.push({ a, b, x, y, dir, frame, alpha, thorax, variant, extra });
    });
    for (const [id] of st.bees) if (!seen.has(id)) st.bees.delete(id);
    drawn.sort((p, q) => p.y - q.y);
    for (const d of drawn) {
      const { a, x, y, dir, frame, alpha, thorax, variant } = d, hs = hash(a.id), p = a.state === 'needs' ? needsPulse(t, hs) : 0;
      if (a.state === 'needs') {
        // the dance's amber trail: a dashed figure-8, a glow, a quick pulse
        const e = d.extra, tw = s * 9, th2 = s * 4.4;
        ctx.strokeStyle = `rgba(255, 176, 32, ${(0.35 + 0.65 * p).toFixed(3)})`; ctx.lineWidth = Math.max(1.5, s * 0.5); ctx.setLineDash([s * 2.6, s * 2.3]);
        ctx.beginPath();
        for (let k = 0; k <= 36; k++) { const q = k / 36 * Math.PI * 2, px = e.tx + tw * Math.sin(q), py = e.ty + th2 * Math.sin(2 * q); k ? ctx.lineTo(px, py) : ctx.moveTo(px, py); }
        ctx.stroke(); ctx.setLineDash([]);
        drawGlow(ctx, glowSprite(env, st.glows, [255, 176, 32], 0.3), x, y, s * 12, 0.25 + 0.5 * p);
      }
      ctx.globalAlpha = alpha;
      drawBee(ctx, x, y, s, dir, frame, thorax, variant, a.state === 'failed' ? ROSE : null);
      ctx.globalAlpha = 1;
      if (a.state === 'needs') drawBadge(ctx, 'needs', x + s * 5.5, y - s * 5, s * 2.5 * (1 + 0.25 * p));
      else if (a.state === 'done') drawBadge(ctx, 'done', x + s * 5.5, y - s * 5, s * 2.4);
      st.spots.push(spot(a, x, y, s * 7));
    }

    // at rest: the idle bees sleep on the flowers
    if (!L.strip) (env.idle || []).forEach((a, i) => {
      const f = pool[(Math.floor(hash('rest') * pool.length) + i * 3) % pool.length], hs = hash(a.id), x = f.x, y = f.y - f.sz * 0.7 + Math.sin(t * 1.1 + hs * 9) * s * 0.1, d = hs < 0.5 ? 1 : -1;
      ctx.globalAlpha = 0.85; drawBee(ctx, x, y, s * 0.85, d, 1, rgba(a.color), Math.floor(hs * 4), null); ctx.globalAlpha = 1;
      drawZzz(ctx, x + s * 3.5, y - s * 2.5, s * 4, t, hs); st.spots.push(spot(a, x, y, s * 6));
    });

    // a bee drifting by when nothing is happening
    if (!list.length) {
      st.drift += dt * 2 * Math.PI / 40;
      const f1 = st.flowers[1], f2 = st.flowers[Math.min(st.flowers.length - 1, 5)], q = st.drift;
      const x = (f1.x + f2.x) / 2 + (f2.x - f1.x) / 2 * Math.sin(q), y = (f1.y + f2.y) / 2 - h * 0.05 + h * 0.03 * Math.sin(2 * q);
      drawBee(ctx, x, y, s * 0.9, Math.cos(q) >= 0 ? 1 : -1, Math.floor(t * 9) % 2, rgba(L.ms[0].color), 0, null);
    }

    // a tap sends up pollen
    for (const tap of env.taps) for (let i = 0; i < 12; i++) st.puffs.push({ x: tap.x, y: tap.y, vx: (Math.random() - 0.5) * 120, vy: -30 - Math.random() * 80, t0: t });
    st.puffs = st.puffs.filter(p => t - p.t0 < 1.4).slice(-60);
    for (const p of st.puffs) {
      const k = t - p.t0;
      ctx.fillStyle = `rgba(246, 235, 200, ${(0.8 * (1 - k / 1.4)).toFixed(3)})`;
      ctx.beginPath(); ctx.arc(p.x + p.vx * k, p.y + p.vy * k + 50 * k * k, Math.max(1.5, s * 0.5), 0, Math.PI * 2); ctx.fill();
    }
    st.first = false;
    if (env.rest > 0.01) { ctx.fillStyle = `rgba(31, 45, 77, ${(0.45 * env.rest).toFixed(3)})`; ctx.fillRect(0, 0, w, h); }
  },
};

function beeOf(st, a) {
  let b = st.bees.get(a.id);
  if (!b) st.bees.set(a.id, b = { ph: hash(a.id + 'p'), x: undefined, doneAt: null });
  return b;
}
