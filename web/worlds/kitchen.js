// KITCHEN: a dark tiled kitchen wall, steel ticket rails and the pass (the counter) below. Each agent is an order ticket clipped
// on a rail: a header in its computer's colour with its maker's name, the agent's name under it. Working: a pan sits under the
// ticket on a blue gas ring, two sparks hop out of it and steam rises. Needs you: the ticket moves to the front of the rail
// (the left), solid amber with a glow, and the service bell on the pass rings. Done: a green check and the plate slides out
// along the pass. Failed: the ticket is spiked, rose, tilted and still. Nobody here: the quiet kitchen and a wisp from the
// stockpot. Music: the gas rings flare with the bass, the heat lamps pulse, the stockpot lid rattles on the beat.
import { AMBER, needsPulse, hash, clamp, mix, rgba } from '../engine.js';
import { ordered, toward, glide, forget, track, roundRect, glow, dim, amberRing, stamp } from './kit.js';

const INK = '#10151B', CREAM = '#F1EBD8', STEEL = '#B8C7D9', BLUE = [56, 189, 248];
const TAU = 6.2832;
const mono = px => `bold ${Math.max(6, Math.round(px))}px ui-monospace, monospace`;
const CODE = { claude: 'CLAUDE', codex: 'CODEX', muse: 'MUSE', gemini: 'GEMINI', grok: 'GROK' };

export default {
  id: 'kitchen', name: 'Kitchen', names: true, accent: [184, 199, 217],

  init(env) {
    const { w, h } = env, strip = env.layout === 'strip';
    const counterY = strip ? h * 0.75 : h * 0.8;
    const s = { counterY, spots: [], pos: new Map(), K: 0, bell: -9, sparks: [], wispT: 0 };
    const c = env.makeCanvas(w, h), g = c.getContext('2d');
    const T = strip ? h * 0.5 : h * 0.07;
    const wall = g.createLinearGradient(0, 0, 0, counterY);
    wall.addColorStop(0, '#141A21'); wall.addColorStop(1, '#1C242D');
    g.fillStyle = wall; g.fillRect(0, 0, w, counterY);
    // subway tiles: grout lines, brick-bonded
    g.fillStyle = 'rgba(255, 255, 255, 0.035)';
    for (let y = T * 0.5, row = 0; y < counterY; y += T * 0.5, row++) {
      g.fillRect(0, y, w, Math.max(1, T / 40));
      for (let x = (row % 2) * T; x < w; x += T * 2) g.fillRect(x, y - T * 0.5, Math.max(1, T / 40), T * 0.5);
    }
    // the counter: charcoal steel with a lit edge
    const top = g.createLinearGradient(0, counterY, 0, h);
    top.addColorStop(0, '#2A323C'); top.addColorStop(1, '#181D24');
    g.fillStyle = top; g.fillRect(0, counterY, w, h - counterY);
    g.fillStyle = 'rgba(107, 120, 134, 0.9)'; g.fillRect(0, counterY, w, Math.max(1.5, h / 400));
    if (!strip) {
      // brushed streaks on the pass, and a drawer line
      g.fillStyle = 'rgba(255, 255, 255, 0.025)';
      for (let i = 0; i < 60; i++) g.fillRect(hash('b' + i) * w, counterY + hash('c' + i) * (h - counterY), 40 + hash('d' + i) * 220, 1);
      g.fillStyle = 'rgba(0, 0, 0, 0.35)'; g.fillRect(0, counterY + (h - counterY) * 0.55, w, 2);
      for (let x = w * 0.08; x < w; x += w * 0.17) { g.fillStyle = '#6B7886'; g.fillRect(x, counterY + (h - counterY) * 0.7, w * 0.05, 5); }
    }
    s.bg = c;
    return s;
  },

  frame(ctx, s, env) {
    const { w, h, t, audio, agents } = env, strip = env.layout === 'strip', dt = env.dt || 0.05;
    const counterY = s.counterY;
    const tr = track(s, env);
    ctx.drawImage(s.bg, 0, 0, w, h);
    const list = ordered(agents, 12), n = list.length;
    const { x0: lo, x1: hi } = env, safeW = hi - lo;
    // the size of one art point: the biggest that fits (steady for a few agents, a few, many)
    const nEff = [3, 6, 8, 10, 12].find(v => n <= v) || 12, yTop = Math.max(h * 0.05, env.y0 + h * 0.01);
    let Kt = h / 30, cols = 20, bands = 1;
    if (!strip) {
      for (let K = 8; K >= 1.5; K -= 0.1) {
        const c = Math.floor(safeW / (54 * K));
        if (c < 1) continue;
        const b = Math.ceil(nEff / c);
        if (b * 36 * K <= counterY - yTop - h * 0.03) { Kt = K; cols = c; bands = b; break; }
      }
    }
    s.K = s.K ? toward(s.K, Kt, dt, 4) : Kt;
    const K = s.K, tw = 44 * K, th = 15 * K, pitch = safeW / cols;
    const bandH = strip ? 0 : Math.min(40 * K, (counterY - yTop - h * 0.03) / bands);
    const top0 = strip ? 3.5 * K : yTop + 2 * K + (counterY - yTop - h * 0.03 - bands * bandH) * 0.4;
    // the rails
    const railYs = [];
    for (let b = 0; b < (strip ? 1 : bands); b++) {
      const ry = strip ? 2 * K : top0 + b * bandH - 1.5 * K;
      railYs.push(ry);
      const gr = ctx.createLinearGradient(0, ry, 0, ry + 1.5 * K);
      gr.addColorStop(0, '#DDE5EE'); gr.addColorStop(1, '#77838F');
      ctx.fillStyle = gr; ctx.fillRect(strip ? lo - 12 : w * 0.02, ry, strip ? hi - lo + 24 : w * 0.96, 1.5 * K);
      ctx.fillStyle = 'rgba(0, 0, 0, 0.35)'; ctx.fillRect(strip ? lo - 12 : w * 0.02, ry + 1.5 * K, strip ? hi - lo + 24 : w * 0.96, 0.8 * K);
    }
    // the heat lamps over the pass pulse with the bass (a red glow, never amber)
    if (!strip) {
      const lamps = 7, lw = w * 0.82 / lamps;
      for (let i = 0; i < lamps; i++) {
        const lx = w * 0.09 + (i + 0.5) * lw;
        ctx.fillStyle = '#2A323C'; roundRect(ctx, lx - K * 5, counterY - h * 0.065, K * 10, K * 2.4, K); ctx.fill();
        glow(ctx, lx, counterY - h * 0.045, lw * 0.55, [255, 70, 50], 0.1 + 0.16 * audio.bass + 0.08 * audio.beat);
        ctx.fillStyle = `rgba(255, 110, 90, ${0.55 + 0.4 * audio.bass})`; roundRect(ctx, lx - K * 3, counterY - h * 0.065 + K * 2, K * 6, K * 0.9, K * 0.4); ctx.fill();
      }
    }
    // the stockpot at the far end of the pass; the lid rattles on the beat
    const potW = 22 * K * (strip ? 1 : 1.5), potX = strip ? hi - potW : hi - potW * 0.9, potY = counterY - 8 * K * (strip ? 1 : 1.5) + K;
    {
      const ph = 8 * K * (strip ? 1 : 1.5);
      ctx.fillStyle = '#56616E'; roundRect(ctx, potX, potY, potW, ph, 1.5 * K); ctx.fill();
      ctx.fillStyle = '#3B4450'; ctx.fillRect(potX - 3 * K, potY + 2.6 * K, 3 * K, 1.2 * K); ctx.fillRect(potX + potW, potY + 2.6 * K, 3 * K, 1.2 * K);
      const rat = audio.beat * K * 0.9 * Math.sin(t * 70);
      ctx.fillStyle = '#8C99A8'; ctx.fillRect(potX - K, potY - 0.8 * K - audio.beat * K * 0.5 + rat, potW + 2 * K, 1.4 * K);
      ctx.fillStyle = STEEL; ctx.fillRect(potX + potW / 2 - 2 * K, potY - 2.4 * K - audio.beat * K * 0.5 + rat, 4 * K, 1.6 * K);
    }
    // a wisp from the pot, stronger when the kitchen is quiet
    for (let i = 0; i < 3; i++) {
      const u = ((t / 5 + i / 3) % 1), a = Math.sin(u * Math.PI) * (n ? 0.18 : 0.45);
      ctx.strokeStyle = `rgba(204, 219, 235, ${a})`; ctx.lineWidth = Math.max(1.2, K * 0.35); ctx.lineCap = 'round';
      const x0 = potX + potW / 2 + (i - 1) * K * 2, y0 = potY - 3 * K - u * 18 * K;
      ctx.beginPath(); ctx.moveTo(x0, y0 + 5 * K); ctx.bezierCurveTo(x0 - 3 * K, y0 + 2 * K, x0 + 3 * K, y0 - K, x0, y0 - 3 * K); ctx.stroke();
    }
    // the service bell on the pass
    for (const q of env.taps) s.bell = t;
    for (const a of list) { const r = tr.get(a.id); if (a.state === 'needs' && !r.first && r.age < 0.05) s.bell = t; }
    {
      const bx = strip ? lo + 8 * K : lo + 14 * K, bs = (strip ? 1 : 1.7) * K, by = counterY + 0.4 * K;
      const ba = t - s.bell < 0.7 ? Math.sin((t - s.bell) * 20) * 0.4 * (1 - (t - s.bell) / 0.7) : 0;
      ctx.save(); ctx.translate(bx, by); ctx.rotate(ba);
      ctx.fillStyle = STEEL;
      ctx.beginPath(); ctx.moveTo(-5.8 * bs, 0); ctx.bezierCurveTo(-5.8 * bs, -4.4 * bs, -3.2 * bs, -6.4 * bs, 0, -6.4 * bs); ctx.bezierCurveTo(3.2 * bs, -6.4 * bs, 5.8 * bs, -4.4 * bs, 5.8 * bs, 0); ctx.closePath(); ctx.fill();
      ctx.fillRect(-6.8 * bs, 0, 13.6 * bs, 1.4 * bs); ctx.beginPath(); ctx.arc(0, -7 * bs, 1 * bs, 0, TAU); ctx.fill();
      ctx.fillStyle = 'rgba(255, 255, 255, 0.45)'; ctx.fillRect(-3.6 * bs, -4 * bs, 0.9 * bs, 3 * bs);
      ctx.restore();
      if (t - s.bell < 0.7 && !strip) { ctx.strokeStyle = `rgba(184, 199, 217, ${0.5 * (1 - (t - s.bell) / 0.7)})`; ctx.lineWidth = 2; ctx.beginPath(); ctx.arc(bx, by - 4 * bs, 8 * bs + (t - s.bell) * 40 * bs, -2.4, -0.7); ctx.stroke(); }
    }

    // the tickets: needs first, in the front (left) of the first rail
    s.spots = [];
    const targets = new Map();
    list.forEach((a, j) => {
      const b = strip ? 0 : Math.floor(j / cols), cI = strip ? j : j % cols;
      const x = strip ? lo + j * 54 * K : lo + (cI + 0.5) * pitch - tw / 2;
      targets.set(a.id, { x, y: strip ? top0 : top0 + b * bandH, j });
    });
    for (const a of list) {
      const tg = targets.get(a.id), r = tr.get(a.id), seed = hash(a.id), failed = a.state === 'failed', p = needsPulse(t, seed);
      const pos = glide(s.pos, a.id, tg.x, tg.y, dt, failed, 4);
      const x = pos.x, y = pos.y, mc = a.color;
      // working: the pan, the blue gas ring, sparks and steam
      if (a.state === 'working') {
        const Q = K * (strip ? 1 : 1.5);
        const px = x + tw / 2 - 1 * Q, py = y + th + 1.4 * Q, pw = 18 * Q, ph = 6 * Q;
        const gas = 0.6 + 0.4 * Math.sin(t * 20 + seed * 5), flare = 1 + 0.8 * audio.bass + 0.5 * audio.beat;
        // the flame under the pan
        for (let i = 0; i < 5; i++) {
          const fx = px - 6 * Q + (i * 2.5 + 1) * Q;
          ctx.fillStyle = rgba(BLUE, 0.9 * (0.55 + 0.45 * gas));
          ctx.beginPath(); ctx.ellipse(fx + 0.9 * Q, py + ph + 1.2 * Q * flare, 0.9 * Q, 1.3 * Q * flare, 0, 0, TAU); ctx.fill();
          ctx.fillStyle = 'rgba(217, 242, 255, 0.9)'; ctx.beginPath(); ctx.ellipse(fx + 0.9 * Q, py + ph + 1.7 * Q * flare, 0.45 * Q, 0.65 * Q * flare, 0, 0, TAU); ctx.fill();
        }
        glow(ctx, px + 3 * Q, py + ph + 1.5 * Q, 9 * Q, BLUE, 0.1 + 0.08 * audio.bass);
        // the pan
        ctx.fillStyle = '#8B96A3'; ctx.fillRect(px - 7.6 * Q, py, 12 * Q, 0.9 * Q);
        ctx.fillStyle = '#3A424C'; roundRect(ctx, px - 7.2 * Q, py + 0.8 * Q, 11.2 * Q, 3.8 * Q, 1.4 * Q); ctx.fill();
        ctx.fillStyle = '#1F252C'; ctx.fillRect(px + 4 * Q, py + 1.1 * Q, 5.2 * Q, 1.1 * Q);
        ctx.fillStyle = 'rgba(255, 255, 255, 0.18)'; ctx.fillRect(px - 6.2 * Q, py + 1.2 * Q, 8 * Q, 0.6 * Q);
        // two sparks hop out of the pan, quicker with the music
        const per = mix(1.1, 0.5, clamp(audio.level * 1.5));
        for (let i = 0; i < 2; i++) {
          const u = (((t + i * per * 0.5 + seed * 3) / per) % 1);
          ctx.fillStyle = `rgba(235, 245, 255, ${Math.sin(u * Math.PI)})`;
          ctx.beginPath(); ctx.arc(px + (i ? 3 : -5) * Q, py - u * 3.3 * Q, 0.8 * Q, 0, TAU); ctx.fill();
        }
        // steam
        for (let i = 0; i < 2; i++) {
          const u = ((t / 2.6 + i * 0.5 + seed) % 1);
          ctx.strokeStyle = `rgba(210, 225, 240, ${0.28 * Math.sin(u * Math.PI)})`; ctx.lineWidth = Math.max(1, Q * 0.35);
          const sx = px + (i ? 2 : -3) * Q + Math.sin(u * 6 + i) * Q;
          ctx.beginPath(); ctx.moveTo(sx, py); ctx.quadraticCurveTo(sx + Q * 1.5, py - 3 * Q - u * 5 * Q, sx, py - 5 * Q - u * 8 * Q); ctx.stroke();
        }
      }
      // the ticket
      ctx.save();
      ctx.translate(x + tw / 2, y); if (failed) ctx.rotate(-0.13);
      const lx = -tw / 2;
      if (a.state === 'needs') {
        glow(ctx, 0, th / 2, 44 * K, [255, 176, 32], 0.12 + 0.28 * p);
      }
      const body = a.state === 'needs' ? 'rgba(255, 176, 32, 1)' : a.state === 'done' ? rgba([35, 43, 53].map((v, k) => mix(v, [52, 211, 153][k], 0.16))) : failed ? rgba([35, 43, 53].map((v, k) => mix(v, [251, 113, 133][k], 0.18))) : '#232B35';
      ctx.fillStyle = body; roundRect(ctx, lx, 0, tw, th, 1.5 * K); ctx.fill();
      // header in its colour, with the maker; the agent's name below
      ctx.save(); roundRect(ctx, lx, 0, tw, th, 1.5 * K); ctx.clip();
      ctx.fillStyle = rgba(mc); ctx.fillRect(lx, 0, tw, 6 * K);
      ctx.restore();
      ctx.textBaseline = 'middle'; ctx.textAlign = 'left';
      ctx.font = mono(4.6 * K); ctx.fillStyle = INK; ctx.fillText(CODE[a.provider] || 'AGENT', lx + 2.5 * K, 3.1 * K);
      // the name always fits: smaller letters first, then a cut
      let nm = (a.name || 'ORDER').toUpperCase(), px = clamp((tw - 5 * K) / (0.605 * nm.length), 3.5 * K, 5.8 * K);
      const most = Math.floor((tw - 5 * K) / (0.605 * px) + 0.05); if (nm.length > most) nm = nm.slice(0, most - 1) + '…';
      ctx.font = mono(px); ctx.fillStyle = a.state === 'needs' ? INK : CREAM;
      ctx.fillText(nm, lx + 2.5 * K, 10.6 * K);
      // the steel clip on the rail
      ctx.fillStyle = '#C4CEDA'; roundRect(ctx, -4 * K, -1.8 * K, 8 * K, 3 * K, K); ctx.fill();
      if (a.state === 'done') stamp(ctx, true, lx + tw - 2.6 * K, 2 * K, 4 * K);
      if (failed) {
        stamp(ctx, false, lx + tw - 2.6 * K, 2 * K, 4 * K);
        ctx.fillStyle = '#C4CEDA'; ctx.fillRect(4 * K - 0.7 * K, th * 0.55, 1.4 * K, 9 * K);
        ctx.fillStyle = '#E8EEF4'; ctx.beginPath(); ctx.moveTo(4 * K - 0.7 * K, th * 0.55 + 9 * K); ctx.lineTo(4 * K + 0.7 * K, th * 0.55 + 9 * K); ctx.lineTo(4 * K, th * 0.55 + 11 * K); ctx.fill();
      }
      ctx.restore();
      if (a.state === 'needs') {
        amberRing(ctx, x - 1.8 * K, y - 1.8 * K, tw + 3.6 * K, th + 3.6 * K, 3 * K, p, Math.max(1.5, 1.5 * K * 0.5));
        const br = 4 * K * (1 + 0.15 * p);
        ctx.fillStyle = 'rgb(3, 5, 8)'; ctx.beginPath(); ctx.arc(x + tw - 1.5 * K, y + 1.5 * K, br + 1, 0, TAU); ctx.fill();
        ctx.fillStyle = AMBER; ctx.beginPath(); ctx.arc(x + tw - 1.5 * K, y + 1.5 * K, br, 0, TAU); ctx.fill();
        ctx.fillStyle = 'rgb(3, 5, 8)'; ctx.fillRect(x + tw - 1.5 * K - br * 0.15, y + 1.5 * K - br * 0.55, br * 0.3, br * 0.65); ctx.fillRect(x + tw - 1.5 * K - br * 0.15, y + 1.5 * K + br * 0.25, br * 0.3, br * 0.3);
      }
      // done: the plate slides out along the pass
      if (a.state === 'done' && !r.first && r.age < 1.5) {
        const u = r.age / 1.5, e = u * u, alpha = u < 0.12 ? u / 0.12 : u > 0.7 ? 1 - (u - 0.7) / 0.3 : 1;
        const plx = x + tw / 2 + e * Math.min(78 * K, w * 0.2), ply = counterY + 1.2 * K * (strip ? 1 : 2.5);
        ctx.globalAlpha = alpha;
        ctx.fillStyle = rgba([52, 211, 153]); ctx.beginPath(); ctx.ellipse(plx, ply, 7 * K, 2.1 * K, 0, 0, TAU); ctx.fill();
        ctx.fillStyle = '#F3F4F6'; ctx.beginPath(); ctx.ellipse(plx, ply, 5.6 * K, 1.5 * K, 0, 0, TAU); ctx.fill();
        ctx.globalAlpha = 1;
      }
      s.spots.push({ id: a.id, x: x + tw / 2, y: y + th / 2, r: Math.max(20, tw * 0.5) });
    }
    forget(s.pos, agents);
    dim(ctx, env);
  },

};
