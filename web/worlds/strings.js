// STRINGS: neon strings on a dark fretboard, one per agent (six at least, twelve at most; four to six on a strip). Each string is a
// 1-D damped wave equation: a pluck from a tap, a kick of the music, or the strum of an agent that just finished rings and
// fades. Working: the string hums in its computer's colour with light running along it. Needs you: it throbs amber, five
// nodes beating. Done: it strums and stays green. Failed: it goes slack and rose, broken in the middle and perfectly still.
// The agent is a glowing bead on its string: roaming while it works, waiting at the nut when it needs you, parked at the
// bridge when done, hanging at the break when failed. Music: every string listens to its own band of the spectrum and each
// kick plucks one.
import { needsPulse, hash, rng, clamp, rgba, drawBadge, machinesOf } from '../engine.js';
import { makerColor, mixc, glowSprite, drawGlow, stars, starGroups, drawStars } from './kit.js';

const N = 140, COURANT2 = 0.5, DAMP = 0.9982;
const WORKC = [56, 189, 248], GREENC = [52, 211, 153], ROSEC = [251, 113, 133], AMBERC = [255, 176, 32];

function makeString() { return { u: new Float32Array(N), v: new Float32Array(N), ringing: false }; }

function board(env) {
  const { w, h } = env;
  if (env.layout === 'strip') return { x0: 8, x1: w - 8, top: 3, bot: h - 3 };
  const bh = Math.min(h * 0.72, env.layout === 'tall' ? w * 1.15 : h * 0.72);
  return { x0: w * 0.03, x1: w * 0.97, top: (h - bh) * 0.45, bot: (h - bh) * 0.45 + bh };
}

export default {
  id: 'strings', name: 'Strings', accent: [240, 171, 252],

  init(env) {
    const { w, h } = env;
    const B = board(env), bw = B.x1 - B.x0, bh = B.bot - B.top, rand = rng(0.27);
    const strip = env.layout === 'strip';
    const k = strip ? 1 : bh / 54;                          // one art pixel of the board
    const back = env.makeCanvas(w, h), g = back.getContext('2d');
    const bg = g.createLinearGradient(0, 0, 0, h);
    bg.addColorStop(0, '#07040C'); bg.addColorStop(1, '#020104');
    g.fillStyle = bg; g.fillRect(0, 0, w, h);
    // the board: a little lighter in the middle, grain along the strings
    const fb = g.createLinearGradient(0, B.top, 0, B.bot);
    fb.addColorStop(0, '#1D1022'); fb.addColorStop(0.5, '#271730'); fb.addColorStop(1, '#1B0F20');
    g.fillStyle = fb; g.fillRect(B.x0, B.top, bw, bh);
    if (!strip) {
      for (let i = 0; i < 90; i++) {
        g.fillStyle = `rgba(190, 150, 220, ${(0.012 + rand() * 0.03).toFixed(3)})`;
        g.fillRect(B.x0, B.top + rand() * bh, bw * (0.3 + rand() * 0.7), Math.max(1, k * 0.12));
      }
    }
    // the sound hole, ringed, with its violet glow
    const cx = B.x0 + bw * 0.72, cy = (B.top + B.bot) / 2, hr = strip ? bh * 0.46 : bh * 0.4;
    const glow = g.createRadialGradient(cx, cy, 0, cx, cy, hr * 1.7);
    glow.addColorStop(0, 'rgba(192, 132, 252, 0.30)'); glow.addColorStop(1, 'rgba(192, 132, 252, 0)');
    g.fillStyle = glow; g.fillRect(B.x0, B.top, bw, bh);
    g.fillStyle = '#040208';
    g.beginPath(); g.ellipse(cx, cy, strip ? hr * 1.15 : hr, hr, 0, 0, Math.PI * 2); g.fill();
    g.strokeStyle = 'rgba(179, 147, 200, 0.6)'; g.lineWidth = Math.max(1, k * 0.3);
    g.beginPath(); g.ellipse(cx, cy, (strip ? hr * 1.15 : hr) + k * 0.4, hr + k * 0.4, 0, 0, Math.PI * 2); g.stroke();
    if (!strip) {
      g.strokeStyle = 'rgba(179, 147, 200, 0.18)'; g.lineWidth = Math.max(1, k * 0.15);
      for (let i = 1; i <= 3; i++) { g.beginPath(); g.arc(cx, cy, hr * (1 - i * 0.07), 0, Math.PI * 2); g.stroke(); }
    }
    // frets, with a bright edge, and the inlay dots
    const step = bw / 12;
    for (let i = 0; i <= 12; i++) {
      const x = B.x0 + i * step;
      g.fillStyle = i === 0 ? '#C9B8D6' : '#4A3058';
      g.fillRect(x - (i === 0 ? k * 0.6 : k * 0.18), B.top, i === 0 ? k * 1.2 : k * 0.36, bh);
      if (i) { g.fillStyle = 'rgba(214, 190, 232, 0.22)'; g.fillRect(x + k * 0.2, B.top, Math.max(1, k * 0.12), bh); }
    }
    g.fillStyle = '#986F9D';
    const dr = Math.max(1.5, k * 0.5);
    for (const i of [2, 4, 6, 8]) { g.beginPath(); g.arc(B.x0 + (i + 0.5) * step, cy, dr, 0, Math.PI * 2); g.fill(); }
    for (const yy of [0.4, 0.6]) { g.beginPath(); g.arc(B.x0 + 11.5 * step, B.top + bh * yy, dr, 0, Math.PI * 2); g.fill(); }
    // the rim of the board
    g.strokeStyle = 'rgba(168, 138, 98, 0.55)'; g.lineWidth = Math.max(1, k * 0.25);
    g.strokeRect(B.x0, B.top, bw, bh);
    // dim reflection of the board edge onto the dark around it
    if (!strip) {
      const sh = g.createLinearGradient(0, B.bot, 0, Math.min(h, B.bot + bh * 0.25));
      sh.addColorStop(0, 'rgba(192, 132, 252, 0.10)'); sh.addColorStop(1, 'rgba(192, 132, 252, 0)');
      g.fillStyle = sh; g.fillRect(B.x0, B.bot, bw, bh * 0.25);
    }
    const strings = [];
    for (let i = 0; i < 12; i++) strings.push(makeString());
    return {
      back, B, spots: [], strings, glows: new Map(), simT: 0, prev: new Map(), strum: [], rings: [], lastKicks: 0, flip: 1,
      stars: starGroups(env, w, Math.max(1, B.top), clamp(w * B.top / 9000, 0, 160), 0.35),
      first: true, wasLive: new Set(),
    };
  },

  frame(ctx, s, env) {
    const { w, h, t, agents, audio } = env;
    const dt = env.dt || 0.05, strip = env.layout === 'strip', B = s.B;
    const list = agents.slice(0, 12), n = list.length;
    const S = clamp(n, strip ? 4 : 6, strip ? 6 : 12);
    const sp = (B.bot - B.top) / S, sc = clamp(sp, 6, 110) / 5.7 * 0.8;
    const calm = 1 - 0.5 * env.rest;
    ctx.drawImage(s.back, 0, 0, w, h);
    drawStars(ctx, s.stars, t, env.rest);

    // which agents sit on which string, and each string's mode
    const own = Array.from({ length: S }, () => []);
    list.forEach((a, i) => own[i % S].push(a));
    const mode = own.map(g => {
      if (!g.length) return 'rest';
      if (g.some(a => a.state === 'needs')) return 'needs';
      if (g.some(a => a.state === 'failed')) return 'failed';
      if (g.some(a => a.state === 'working')) return 'hum';
      return 'done';
    });
    const working = own.map(g => g.filter(a => a.state === 'working').length);
    // a string has the colour of its agent's computer
    const ms = machinesOf(env), hue = own.map((g, i) => (g.length ? g[0].color : ms[i % ms.length].color));

    // plucks: taps, kicks, the strum of whatever just finished
    const pluck = (idx, x01, amp) => {
      const st = s.strings[idx];
      const kk = clamp(Math.round(x01 * (N - 1)), 3, N - 4);
      for (let j = 1; j < N - 1; j++) st.u[j] += amp * (j < kk ? j / kk : (N - 1 - j) / (N - 1 - kk));
      st.ringing = true;
    };
    s.simT += dt;
    for (const a of list) {
      const was = s.prev.get(a.id);
      if (!s.first && was && was !== 'done' && a.state === 'done') s.strum.push({ at: s.simT + s.strum.length * 0.09 + 0.02, idx: list.indexOf(a) % S });
      s.prev.set(a.id, a.state);
    }
    s.first = false;
    s.strum = s.strum.filter(q => { if (s.simT >= q.at) { if (mode[q.idx] !== 'failed') pluck(q.idx, 0.3, 5.5); return false; } return true; });
    for (const tp of env.taps) {
      let best = 0, bd = 1e9;
      for (let i = 0; i < S; i++) { const d = Math.abs(B.top + sp * (i + 0.5) - tp.y); if (d < bd) { bd = d; best = i; } }
      s.flip = -s.flip;
      if (mode[best] !== 'failed') pluck(best, clamp((tp.x - B.x0) / (B.x1 - B.x0), 0.05, 0.95), 6 * s.flip);
      s.rings.push({ x: clamp(tp.x, B.x0, B.x1), y: B.top + sp * (best + 0.5), t0: t, c: hue[best] });
    }
    if (audio.kick > 0.05 && audio.kicks !== s.lastKicks) {
      const idx = audio.kicks % S;
      s.flip = -s.flip;
      if (mode[idx] !== 'failed') pluck(idx, 0.2 + hash(String(audio.kicks)) * 0.6, s.flip * (2 + 3 * clamp(audio.kick)));
    }
    s.lastKicks = audio.kicks;
    s.rings = s.rings.filter(r => t - r.t0 < 0.5);

    // the wave equation, only on strings that ring
    const sub = clamp(Math.round(720 * dt), 1, 24);
    for (let i = 0; i < S; i++) {
      const st = s.strings[i];
      if (!st.ringing) continue;
      const { u, v } = st;
      for (let q = 0; q < sub; q++) {
        for (let j = 1; j < N - 1; j++) v[j] += (u[j - 1] + u[j + 1] - 2 * u[j]) * COURANT2;
        for (let j = 1; j < N - 1; j++) { v[j] *= DAMP; u[j] += v[j]; }
      }
      let busy = false;
      for (let j = 0; j < N; j++) if (Math.abs(u[j]) > 0.02 || Math.abs(v[j]) > 0.02) { busy = true; break; }
      if (!busy) { u.fill(0); v.fill(0); }
      st.ringing = busy;
    }

    // the strings
    const X = j => B.x0 + (B.x1 - B.x0) * j / (N - 1);
    const xs = [], ys = new Float32Array(N), offs = Array.from({ length: S }, () => new Float32Array(N));
    for (let j = 0; j < N; j += 2) xs.push(j);
    if (xs[xs.length - 1] !== N - 1) xs.push(N - 1);
    const halo = clamp(sp * 0.18, 2.6, 16), glowW = clamp(sp * 0.06, 1.2, 5), coreW = clamp(sp * 0.026, 0.8, 2.2);
    const music = audio.level > 0.03;
    ctx.lineCap = 'round'; ctx.lineJoin = 'round';
    for (let i = 0; i < S; i++) {
      const y0 = B.top + sp * (i + 0.5), m = mode[i], st = s.strings[i];
      let col = hue[i], hA = 0.18, gA = 0.65, cA = 1, core = col;
      let amp = 0, modes = 1, omega = 1, ph = 0;
      const pulse = needsPulse(t, i * 0.13);
      if (m === 'hum') {
        col = mixc(col, WORKC, 0.15); hA = 0.26; gA = (0.6 + 0.4 * (0.5 + 0.5 * Math.sin(t * Math.PI * 2 / 1.4 + i))) * 0.95;
        core = mixc(col, [255, 255, 255], 0.25);
        amp = Math.min(2.6, 1.6 + 0.4 * (working[i] - 1)); modes = 5; omega = 14; ph = Math.sin(14 * t + i);
      } else if (m === 'needs') {
        col = AMBERC; hA = 0.3; gA = 0.4 + 0.5 * pulse; core = [255, 255, 255];
        amp = 1.4 * (0.35 + 0.65 * pulse); modes = 1; ph = Math.sin(9 * t + i);
      } else if (m === 'done') {
        col = GREENC; hA = 0.25; gA = 0.65 + 0.3 * (0.5 + 0.5 * Math.sin(t * Math.PI * 2 / 3.4)); core = [255, 255, 255];
        amp = 0.65; modes = 7; ph = Math.sin(9 * t + i);
      } else if (m === 'failed') {
        col = ROSEC; hA = 0.06; gA = 0.3; cA = 0.6; core = col;
      }
      // music: each string listens to its own band
      let extra = 0, ep = 0;
      if (music && m !== 'failed') { extra = (audio.bands[Math.floor(i * 16 / S)] || 0) * 1.5 + audio.beat * 0.3; ep = Math.sin((19 + i * 3.1) * t); }
      const off = offs[i];
      for (let j = 0; j < N; j++) {
        const x01 = j / (N - 1), edge = Math.sin(Math.PI * x01);
        let o = st.ringing && m !== 'failed' ? st.u[j] * 0.5 : 0;
        if (m === 'failed') {
          o = x01 < 0.5 ? 2.4 * Math.sin(Math.min(1, x01 / 0.465) * Math.PI / 2) : -2.4 * Math.sin(Math.min(1, (1 - x01) / 0.465) * Math.PI / 2);
        } else {
          o += amp * calm * ph * Math.sin(Math.PI * modes * x01) + extra * ep * edge * calm;
        }
        off[j] = o * sc;
      }
      const path = (a, b) => {
        ctx.beginPath();
        let first = true;
        for (const j of xs) {
          if (j < a || j > b) continue;
          const x = X(j), y = y0 + off[j];
          if (first) { ctx.moveTo(x, y); first = false; } else ctx.lineTo(x, y);
        }
      };
      const ranges = m === 'failed' ? [[0, Math.floor(N * 0.465)], [Math.ceil(N * 0.535), N - 1]] : [[0, N - 1]];
      for (const [wd, a, c] of [[halo, hA, col], [glowW, gA, col], [coreW, cA, core]]) {
        ctx.strokeStyle = rgba(c, a * (env.rest > 0 ? 1 - 0.3 * env.rest : 1)); ctx.lineWidth = wd;
        for (const [a0, b0] of ranges) { path(a0, b0); ctx.stroke(); }
      }
      // the pegs at both ends
      ctx.fillStyle = rgba(mixc(hue[i], [0, 0, 0], 0.3));
      const pr = Math.max(1.3, sp * 0.07);
      for (const px of [B.x0 - pr * 1.8, B.x1 + pr * 1.8]) { ctx.beginPath(); ctx.arc(px, y0, pr, 0, Math.PI * 2); ctx.fill(); }
      // light pulses running along a humming string, nodes beating on a throbbing one
      if (m === 'hum') {
        const gl = glowSprite(env, s.glows, col), per = 5.8 / (0.6 + 0.4 * calm);
        for (let q = 0; q < 3; q++) {
          const f = (((t + i * 0.37) / per + q / 3) % 1 + 1) % 1, jj = Math.round(f * (N - 1));
          const px = X(jj), py = y0 + off[jj];
          drawGlow(ctx, gl, px, py, Math.max(4, sp * 0.16), 0.9);
          ctx.fillStyle = '#FFFFFF'; ctx.beginPath(); ctx.arc(px, py, Math.max(1.2, sp * 0.03), 0, Math.PI * 2); ctx.fill();
        }
      } else if (m === 'needs') {
        const gl = glowSprite(env, s.glows, AMBERC);
        for (let q = 1; q <= 5; q++) {
          const jj = Math.round((N - 1) * q / 6);
          drawGlow(ctx, gl, X(jj), y0 + off[jj], Math.max(4, sp * 0.17), clamp(0.3 + 0.7 * needsPulse(t, i * 0.13 + q * 0.02)));
        }
      }
    }
    // taps leave a ring on the string
    for (const r of s.rings) {
      const k = (t - r.t0) / 0.5;
      ctx.strokeStyle = rgba(r.c, 0.8 * (1 - k)); ctx.lineWidth = Math.max(1, sp * 0.03);
      ctx.beginPath(); ctx.arc(r.x, r.y, 3 + k * sp * 0.7, 0, Math.PI * 2); ctx.stroke();
    }

    // the agents: a glowing bead on its string
    s.spots = [];
    const bx0 = env.x0, bx1 = env.x1;
    const slot = new Map();
    const beadR = clamp(sp * 0.13, 3, 12);
    list.forEach((a, ai) => {
      const idx = ai % S, off = offs[idx], y0 = B.top + sp * (idx + 0.5);
      const seed = hash(a.id), k = slot.get(idx + a.state) || 0;
      slot.set(idx + a.state, k + 1);
      let x;
      if (a.state === 'working') x = bx0 + (bx1 - bx0) * (0.5 + 0.5 * Math.sin(t * 0.35 * calm + seed * 6.28));
      else if (a.state === 'needs') x = bx0 + sp * 0.9 + k * sp * 1.25;
      else if (a.state === 'done') x = bx1 - sp * 0.9 - k * sp * 1.25;
      else x = (B.x0 + B.x1) / 2;
      x = clamp(x, B.x0 + beadR * 3, B.x1 - beadR * 3);
      const jj = clamp(Math.round((x - B.x0) / (B.x1 - B.x0) * (N - 1)), 0, N - 1);
      const y = y0 + (a.state === 'failed' ? Math.max(0, off[jj]) : off[jj]);
      const needs = a.state === 'needs', failed = a.state === 'failed';
      const bc = failed ? ROSEC : needs ? AMBERC : a.state === 'done' ? GREENC : makerColor(a);
      const gl = glowSprite(env, s.glows, bc);
      const pulse = needs ? needsPulse(t, seed) : 0;
      drawGlow(ctx, gl, x, y, beadR * (needs ? 3 + pulse : 2.6), failed ? 0.55 : 0.85);
      if (needs) {
        ctx.strokeStyle = rgba(AMBERC, 0.5 + 0.5 * pulse); ctx.lineWidth = Math.max(1.5, beadR * 0.3);
        ctx.beginPath(); ctx.arc(x, y, beadR * (1.7 + 0.3 * pulse), 0, Math.PI * 2); ctx.stroke();
      }
      ctx.fillStyle = rgba(mixc(bc, [255, 255, 255], 0.35));
      ctx.beginPath(); ctx.arc(x, y, beadR, 0, Math.PI * 2); ctx.fill();
      if (a.state !== 'working') {
        const br = clamp(sp * 0.16, 5, 15) * (1 + 0.25 * pulse);
        drawBadge(ctx, a.state, x + beadR * 2.1 + br * 0.5, y - beadR * 0.2, br);
      }
      s.spots.push({ id: a.id, x, y: failed ? y : y0, r: Math.max(18, sp * 0.55) });         // the name keeps still while the string shakes
    });
    if (env.rest > 0.01) { ctx.fillStyle = `rgba(0, 0, 0, ${(0.3 * env.rest).toFixed(3)})`; ctx.fillRect(0, 0, w, h); }
  },
};
