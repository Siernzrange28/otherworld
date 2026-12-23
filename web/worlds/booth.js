// BOOTH: a club at night. One long DJ booth across the room, an LED wall of spectrum bars behind it, a truss throwing blue and
// white beams, a crowd with hands up in front. Each agent is a DJ behind two platters, headphones in its maker's colour,
// shirt in its computer's. Working: the platters spin, the head nods. Needs you: the DJ stops, raises a hand and moves to
// the left, an amber "!" over it, the record stopped. Done: green check, headphones round the neck, a wave. Failed: rose,
// needle up, perfectly still. Music drives everything: spectrum wall, beams, platter speed, nods, crowd arms, kick flash.
// A tap scratches the nearest platter.
import { needsPulse, hash, rng, clamp, rgba } from '../engine.js';
import { makerColor, mixc, grey, toward, dim, needsMark, stamp, bars } from './kit.js';

const SKINS = [[241, 201, 165], [198, 142, 98], [138, 90, 60]];
const HAIRS = [[31, 26, 23], [74, 52, 38], [203, 213, 225]];
const BEAMS = [[191, 219, 254], [96, 165, 250], [232, 121, 249], [165, 243, 252]];
const ASH = [107, 114, 128];

function beamImage(env, L, color) {
  const sp = L * 0.16, c = env.makeCanvas(Math.ceil(sp * 2 + 2), Math.ceil(L)), g = c.getContext('2d');
  const grad = g.createLinearGradient(0, 0, 0, L);
  grad.addColorStop(0, rgba(color, 0.55)); grad.addColorStop(0.5, rgba(color, 0.16)); grad.addColorStop(1, rgba(color, 0.01));
  g.fillStyle = grad;
  g.beginPath(); g.moveTo(sp, 0); g.lineTo(sp * 2, L); g.lineTo(0, L); g.closePath(); g.fill();
  return c;
}

function layoutOf(env) {
  const { w, h } = env;
  const strip = env.layout === 'strip', tall = env.layout === 'tall';
  return {
    strip, tall,
    B: Math.round(h * (strip ? 0.8 : tall ? 0.5 : 0.6)),            // the deck surface line of the (back) booth
    panelBottom: Math.round(h * (strip ? 1 : tall ? 0.67 : 0.74)),
  };
}

export default {
  id: 'booth', name: 'Booth', accent: [232, 121, 249],

  init(env) {
    const { w, h } = env, L = layoutOf(env), rand = rng(0.37);
    const s = { L, spots: [], pos: new Map(), ang: new Map(), scr: new Map(), pulse: 0, lastKick: 0, ripples: [] };
    // the back wall, once: gradient, faint shafts, stars of light, the LED panel's dark body and its dot matrix
    const wall = env.makeCanvas(w, h), g = wall.getContext('2d');
    const gr = g.createLinearGradient(0, 0, 0, h);
    gr.addColorStop(0, '#0E0B1C'); gr.addColorStop(0.7, '#0A0814'); gr.addColorStop(1, '#07060E');
    g.fillStyle = gr; g.fillRect(0, 0, w, h);
    for (const fx of [0.22, 0.4, 0.58, 0.76]) {
      const sh = g.createLinearGradient(w * fx - w * 0.04, 0, w * fx + w * 0.04, 0);
      sh.addColorStop(0, 'rgba(99, 102, 241, 0)'); sh.addColorStop(0.5, 'rgba(99, 102, 241, 0.07)'); sh.addColorStop(1, 'rgba(99, 102, 241, 0)');
      g.fillStyle = sh; g.fillRect(w * fx - w * 0.04, 0, w * 0.08, L.B);
    }
    // LED panel
    const px0 = w * 0.1, px1 = w * 0.9, py0 = h * (L.strip ? 0.08 : 0.17), py1 = L.B - (L.strip ? h * 0.22 : h * 0.21);
    s.panel = { x0: px0, x1: px1, y0: py0, y1: py1 };
    if (!L.strip) {
      g.fillStyle = '#05040C'; g.fillRect(px0 - 6, py0 - 6, px1 - px0 + 12, py1 - py0 + 12);
      g.fillStyle = '#0B0A18'; g.fillRect(px0, py0, px1 - px0, py1 - py0);
      g.strokeStyle = 'rgba(143, 163, 199, 0.35)'; g.lineWidth = 1.5; g.strokeRect(px0 - 6, py0 - 6, px1 - px0 + 12, py1 - py0 + 12);
    }
    // truss
    const ty = Math.max(6, h * 0.045);
    g.fillStyle = '#394152'; g.fillRect(w * 0.04, ty, w * 0.92, Math.max(2, h * 0.006));
    g.fillStyle = '#5A6478';
    for (let x = w * 0.04; x < w * 0.96; x += Math.max(8, w * 0.007)) g.fillRect(x, ty, 1.5, Math.max(2, h * 0.006));
    s.truss = ty;
    s.wall = wall;
    // LED matrix overlay: dark gaps in a fine grid over the panel (it only gets drawn over the bars)
    if (!L.strip) {
      const cell = Math.max(5, Math.round(h / 170)), ov = env.makeCanvas(Math.ceil(px1 - px0), Math.ceil(py1 - py0)), og = ov.getContext('2d');
      og.fillStyle = 'rgba(5, 4, 12, 0.62)';
      for (let x = 0; x < ov.width; x += cell) og.fillRect(x, 0, 1.2, ov.height);
      for (let y = 0; y < ov.height; y += cell) og.fillRect(0, y, ov.width, 1.2);
      s.matrix = ov;
    }
    s.beams = BEAMS.map(c => beamImage(env, Math.max(80, L.B * 1.05), c));
    // crowd, fixed members
    s.crowd = [];
    if (!L.strip) {
      const rows = [{ y: 0.865, r: 0.021, n: Math.round(w / 78) }, { y: 0.955, r: 0.031, n: Math.round(w / 110) }];
      rows.forEach((row, ri) => {
        for (let i = 0; i < row.n; i++) {
          s.crowd.push({ x: (i + 0.25 + rand() * 0.5) / row.n * w, y: row.y * h, r: row.r * h * (0.9 + rand() * 0.25), ri, ph: rand() * 6.28,
            arm: rand(), arm2: rand(), lean: rand() * 2 - 1 });
        }
      });
    }
    s.fog = [0, 1, 2].map(i => ({ ph: i * 2.1, y: 0.72 + i * 0.1, sz: 0.5 + i * 0.15 }));
    s.rand = rand;
    return s;
  },

  frame(ctx, s, env) {
    const { w, h, t, audio } = env, L = s.L, dt = env.dt || 0.05, rest = env.rest || 0;
    const agents = env.agents;
    ctx.drawImage(s.wall, 0, 0, w, h);
    const anyNeeds = agents.some(a => a.state === 'needs');
    const kick = audio.kick, beat = audio.beat, bass = audio.bass;
    s.pulse = Math.max(s.pulse * Math.exp(-dt * 4), kick);

    // ---- the LED wall: mirrored spectrum bars, a beat ring in the middle
    const P = s.panel;
    const nb = L.strip ? 24 : 48, bv = bars(env, nb / 2, 0.05);
    // no music: a slow wave rolls over the wall instead
    const hush = clamp(1 - audio.level * 5) * (1 - 0.6 * rest);
    for (let i = 0; i < bv.length; i++) bv[i] = Math.max(bv[i], hush * (0.24 + 0.15 * Math.sin(i * 0.42 - t * 1.1) + 0.1 * Math.sin(i * 0.19 + t * 0.6)));
    const bwid = (P.x1 - P.x0) / nb, ph = P.y1 - P.y0;
    ctx.save();
    ctx.beginPath(); ctx.rect(P.x0, P.y0, P.x1 - P.x0, ph); ctx.clip();
    const lg = ctx.createLinearGradient(0, P.y1, 0, P.y0);
    lg.addColorStop(0, '#22D3EE'); lg.addColorStop(0.5, '#818CF8'); lg.addColorStop(1, '#E879F9');
    ctx.fillStyle = lg;
    ctx.globalAlpha = 0.55 + 0.4 * (1 - rest);
    for (let i = 0; i < nb; i++) {
      const v = bv[i < nb / 2 ? nb / 2 - 1 - i : i - nb / 2];
      const bh = ph * (0.08 + 0.88 * v * (0.8 + 0.4 * audio.level));
      ctx.fillRect(P.x0 + i * bwid + 1, P.y1 - bh, bwid - 2, bh);
    }
    ctx.globalAlpha = 1;
    // a ring that jumps on the kick
    if (!L.strip) {
      const cx = (P.x0 + P.x1) / 2, cy = (P.y0 + P.y1) / 2, rr = ph * (0.2 + 0.16 * beat + 0.06 * bass);
      const rg = ctx.createRadialGradient(cx, cy, rr * 0.2, cx, cy, rr * 1.5);
      rg.addColorStop(0, `rgba(232, 121, 249, ${0.25 + 0.4 * beat})`); rg.addColorStop(1, 'rgba(232, 121, 249, 0)');
      ctx.fillStyle = rg; ctx.fillRect(cx - rr * 1.5, cy - rr * 1.5, rr * 3, rr * 3);
      ctx.strokeStyle = `rgba(207, 250, 254, ${0.5 + 0.4 * beat})`; ctx.lineWidth = 2 + 5 * beat;
      ctx.beginPath(); ctx.arc(cx, cy, rr, 0, Math.PI * 2); ctx.stroke();
    }
    ctx.restore();
    if (s.matrix) ctx.drawImage(s.matrix, P.x0, P.y0);

    // ---- the rig: eight lamps on the truss, blue and white, never amber; it holds still while anyone waits
    const lamps = L.strip ? 4 : 8, still = anyNeeds ? 0.15 : 1;
    ctx.globalCompositeOperation = 'lighter';
    for (let i = 0; i < lamps; i++) {
      const lx = w * (0.1 + 0.8 * (i + 0.5) / lamps), dir = i % 2 ? 1 : -1;
      const ang = (Math.sin(t * (0.45 + 0.07 * i) + i * 1.7) * 0.55 + dir * 0.35 * s.pulse) * still + (i - lamps / 2 + 0.5) * 0.12;
      ctx.save(); ctx.translate(lx, s.truss + 3); ctx.rotate(ang);
      const im = s.beams[i % 4];
      ctx.globalAlpha = clamp((0.22 + 0.7 * (bass * 0.8 + beat * 0.5) + 0.2 * audio.level) * (1 - 0.5 * rest));
      ctx.drawImage(im, -im.width / 2, 0);
      ctx.restore();
    }
    ctx.globalAlpha = 1; ctx.globalCompositeOperation = 'source-over';
    for (let i = 0; i < lamps; i++) {          // lamp housings
      const lx = w * (0.1 + 0.8 * (i + 0.5) / lamps), rr = Math.max(3, h * 0.008);
      ctx.fillStyle = '#232836'; ctx.fillRect(lx - rr, s.truss + 1, rr * 2, rr * 1.4);
      ctx.fillStyle = rgba(BEAMS[i % 4], 0.5 + 0.5 * beat); ctx.beginPath(); ctx.arc(lx, s.truss + rr * 2.4, rr * 0.8, 0, Math.PI * 2); ctx.fill();
    }

    // ---- the DJs (needing ones go left, the rest keep their order)
    const list = [...agents.filter(a => a.state === 'needs'), ...agents.filter(a => a.state !== 'needs')];
    const n = list.length;
    const rows = L.tall && n > 5 ? 2 : 1;
    const { x0, x1 } = env;
    const perRow = Math.ceil(n / rows), pitch = (x1 - x0) / Math.max(perRow, 3);
    const nodes = [];
    list.forEach((a, i) => {
      const row = rows === 2 ? i % 2 : 0, col = rows === 2 ? Math.floor(i / 2) : i;
      const B = row === 0 && rows === 2 ? L.B - h * 0.09 : rows === 2 ? L.B + h * 0.07 : L.B;
      const tx = x0 + pitch * (col + 0.5) + (row ? pitch * 0.0 : 0);
      let p = s.pos.get(a.id);
      if (!p) p = { x: tx };
      p.x = a.state === 'failed' ? tx : toward(p.x, tx, dt, 4);
      s.pos.set(a.id, p);
      nodes.push({ a, x: p.x, B, row });
    });
    const u0 = clamp(Math.min(pitch / 26, L.B / 17), 1.5, rows === 2 ? 5.4 : 10);
    // back row first
    nodes.sort((p, q) => p.B - q.B);
    // the counter: top edge, front panel with seams
    const counters = [...new Set(nodes.map(nd => nd.B))];
    if (!counters.length) counters.push(L.B);
    for (const B of counters.sort((a, b) => a - b)) {
      const front = B === Math.max(...counters), bot = front ? L.panelBottom : B + (L.panelBottom - L.B) * 0.7;
      ctx.fillStyle = '#14161E'; ctx.fillRect(w * 0.04, B + u0 * 1.2, w * 0.92, bot - B - u0 * 1.2);
      ctx.fillStyle = '#2A2F3B'; ctx.fillRect(w * 0.04, B, w * 0.92, u0 * 1.4);
      ctx.fillStyle = 'rgba(143, 163, 199, 0.7)'; ctx.fillRect(w * 0.04, B, w * 0.92, Math.max(1, u0 * 0.2));
      ctx.fillStyle = '#1F2230';
      for (let x = w * 0.04 + pitch; x < w * 0.96; x += pitch) ctx.fillRect(x - 0.5, B + u0 * 1.4, 1, bot - B - u0 * 1.4);
    }
    // a pulse of light along the panel edge on the kick
    ctx.fillStyle = `rgba(165, 243, 252, ${0.12 + 0.5 * s.pulse})`;
    for (const B of counters) ctx.fillRect(w * 0.04, B + u0 * 1.4, w * 0.92, Math.max(1.5, u0 * 0.25));

    // taps: scratch the nearest DJ's platter
    for (const tp of env.taps) {
      let best = null, bd = 1e9;
      for (const nd of nodes) { const d = Math.hypot(nd.x - tp.x, nd.B - tp.y); if (d < bd) { bd = d; best = nd; } }
      if (best && bd < w * 0.5) s.scr.set(best.a.id, t);
      s.ripples.push({ x: tp.x, y: tp.y, t0: t });
    }
    s.ripples = s.ripples.filter(r => t - r.t0 < 1);

    s.spots = [];
    const lowBand = audio.bands;
    nodes.forEach((nd, i) => {
      const a = nd.a, B = nd.B, x = nd.x, u = u0 * (nd.row === 0 && rows === 2 ? 0.92 : 1);
      const seed = hash(a.id), state = a.state;
      const working = state === 'working', needs = state === 'needs', failed = state === 'failed', done = state === 'done';
      const machine = a.color, prov = makerColor(a);
      let shirt = machine, phones = prov, label = machine;
      if (needs) { shirt = grey(machine); phones = grey(prov); label = grey(machine); }
      else if (failed) { shirt = mixc(machine, [251, 113, 133], 0.6); label = [251, 113, 133]; }
      const skin = SKINS[Math.floor(seed * 3)], hair = HAIRS[Math.floor(seed * 7) % 3];
      // spin and nod
      let ang = s.ang.get(a.id) || seed * 6;
      const band = lowBand[(i * 3) % 16] || 0;
      const speed = working ? (3.2 + 5 * bass + 5 * band) * (1 - 0.8 * rest) : 0;
      ang += speed * dt;
      const sc = s.scr.get(a.id), scrK = sc !== undefined ? clamp(1 - (t - sc) / 0.7) : 0;
      if (scrK > 0) ang += Math.sin((t - sc) * 38) * 0.35 * scrK;
      s.ang.set(a.id, ang);
      const nod = working ? (0.25 + 0.75 * beat) * u * 0.9 + Math.abs(Math.sin(t * 3 + seed * 9)) * u * 0.25 * (1 - rest) : 0;
      const top = B + u * 1.2 - 14 * u + nod, ox = x - 5 * u;
      const Q = (ux, uy) => [ox + ux * u, top + uy * u];
      const headY = failed ? 5.4 : 4.4;
      // the amber glow behind a waiting DJ
      if (needs) {
        const p = needsPulse(t, seed);
        const gg = ctx.createRadialGradient(x, top + 6 * u, 0, x, top + 6 * u, 14 * u);
        gg.addColorStop(0, `rgba(255, 176, 32, ${0.1 + 0.25 * p})`); gg.addColorStop(1, 'rgba(255, 176, 32, 0)');
        ctx.fillStyle = gg; ctx.fillRect(x - 14 * u, top - 8 * u, 28 * u, 28 * u);
      }
      // hands
      const sway = working ? Math.sin(t * 5 + seed * 8 + band * 3) * 0.7 * (1 - rest) + beat * 0.5 : 0;
      let hands;
      if (done) hands = [[1.4, 13.4], [8.9, 1.0 + 0.8 * Math.sin(t * 6 + seed * 5)]];
      else if (needs) hands = [[1.4, 13.4], [8.9, 1.0 + 0.5 * needsPulse(t, seed)]];
      else if (failed) hands = [[2.2, 13.8], [7.8, 13.8]];
      else hands = [[0.8 + sway * 0.5, 12.8 + sway * 0.4], [9.2 - sway * 0.5, 12.8 - sway * 0.3]];
      // arms
      ctx.lineCap = 'round';
      ctx.strokeStyle = rgba(shirt.map(v => v * 0.85)); ctx.lineWidth = 1.3 * u;
      ctx.beginPath();
      let q = Q(2.6, 8.4), r = Q(hands[0][0], hands[0][1]); ctx.moveTo(q[0], q[1]); ctx.lineTo(r[0], r[1]);
      q = Q(7.4, 8.4); r = Q(hands[1][0], hands[1][1]); ctx.moveTo(q[0], q[1]); ctx.lineTo(r[0], r[1]);
      ctx.stroke();
      // torso
      ctx.fillStyle = rgba(shirt);
      ctx.beginPath(); ctx.roundRect ? ctx.roundRect(...Q(2.2, 7.2), 5.6 * u, 6.8 * u, 1.6 * u) : ctx.rect(...Q(2.2, 7.2), 5.6 * u, 6.8 * u); ctx.fill();
      // head, hair
      ctx.fillStyle = rgba(skin);
      let c = Q(5, headY); ctx.beginPath(); ctx.arc(c[0], c[1], 2.3 * u, 0, Math.PI * 2); ctx.fill();
      ctx.fillStyle = rgba(hair);
      const hv = Math.floor(seed * 7) % 3;
      if (hv === 0) ctx.fillRect(...Q(2.7, headY - 2.4), 4.6 * u, 1.5 * u);
      else { c = Q(5, headY - 1.9); ctx.beginPath(); ctx.ellipse(c[0], c[1], (hv === 1 ? 2.7 : 2.4) * u, (hv === 1 ? 1.5 : 1.1) * u, 0, 0, Math.PI * 2); ctx.fill(); }
      // headphones
      ctx.strokeStyle = rgba(phones); ctx.fillStyle = rgba(phones); ctx.lineWidth = 0.8 * u;
      ctx.beginPath();
      if (done) {
        q = Q(2.9, 7.6); ctx.moveTo(q[0], q[1]); r = Q(5, 9.6); c = Q(7.1, 7.6); ctx.quadraticCurveTo(r[0], r[1], c[0], c[1]); ctx.stroke();
        ctx.fillRect(...Q(2.2, 6.8), 1.4 * u, 2 * u); ctx.fillRect(...Q(6.4, 6.8), 1.4 * u, 2 * u);
      } else {
        q = Q(2.5, headY + 0.2); ctx.moveTo(q[0], q[1]); r = Q(5, headY - 4.4); c = Q(7.5, headY + 0.2); ctx.quadraticCurveTo(r[0], r[1], c[0], c[1]); ctx.stroke();
        ctx.fillRect(...Q(1.8, headY - 0.9), 1.5 * u, 2.4 * u); ctx.fillRect(...Q(6.7, headY - 0.9), 1.5 * u, 2.4 * u);
      }
      // the deck: two plinths with records, tonearms, the mixer between
      const dy = B - 0.1 * u, pdx = 6.6 * u;
      ctx.fillStyle = '#232733'; ctx.fillRect(x - 1.8 * u, dy - 1.8 * u, 3.6 * u, 3.6 * u);
      ctx.fillStyle = '#3A4152'; ctx.fillRect(x - 1.8 * u, dy - 1.8 * u, 3.6 * u, 0.5 * u);
      // the mixer's meter: a few LEDs that follow this DJ's band
      const lit = working ? Math.round(clamp(band * 1.4 + beat * 0.3) * 4) : 0;
      for (let k = 0; k < 4; k++) {
        ctx.fillStyle = k < lit ? (k > 2 ? '#F0ABFC' : '#67E8F9') : '#10131B';
        ctx.fillRect(x - 1.4 * u + k * 0.75 * u, dy + 0.4 * u, 0.55 * u, 1.1 * u);
      }
      for (const sgn of [-1, 1]) {
        const cx = x + sgn * pdx;
        ctx.fillStyle = '#1C1F28'; ctx.beginPath(); ctx.ellipse(cx, dy, 4.8 * u, 2.3 * u, 0, 0, Math.PI * 2); ctx.fill();
        ctx.strokeStyle = '#3C4250'; ctx.lineWidth = 0.4 * u; ctx.stroke();
        ctx.save(); ctx.translate(cx, dy - 0.1 * u); ctx.scale(1, 0.5); ctx.rotate(ang * sgn);
        const dk = failed || needs ? 0.55 : 1;
        ctx.fillStyle = '#0E0F14'; ctx.beginPath(); ctx.arc(0, 0, 4.2 * u, 0, Math.PI * 2); ctx.fill();
        ctx.strokeStyle = '#2E3240'; ctx.lineWidth = 0.35 * u;
        for (const rr of [3.6, 2.9]) { ctx.beginPath(); ctx.arc(0, 0, rr * u, 0, Math.PI * 2); ctx.stroke(); }
        ctx.fillStyle = rgba(label.map(v => v * dk)); ctx.beginPath(); ctx.arc(0, 0, 1.4 * u, 0, Math.PI * 2); ctx.fill();
        ctx.fillStyle = 'rgba(255, 255, 255, 0.9)'; ctx.beginPath(); ctx.arc(2.9 * u, 0, 0.55 * u, 0, Math.PI * 2); ctx.fill();
        ctx.strokeStyle = 'rgba(255, 255, 255, 0.2)'; ctx.lineWidth = 0.5 * u;
        ctx.beginPath(); ctx.moveTo(0, 0); ctx.lineTo(-3 * u, -2.6 * u); ctx.stroke();
        ctx.restore();
        // tonearm
        ctx.strokeStyle = '#C9D1DC'; ctx.lineWidth = 0.5 * u;
        const up = needs || failed || done;
        ctx.beginPath(); ctx.moveTo(cx + sgn * 3.6 * u, dy - 1.5 * u);
        ctx.lineTo(up ? cx + sgn * 3.2 * u : cx - sgn * 0.6 * u, up ? dy - 2.9 * u : dy + 0.7 * u); ctx.stroke();
        // a ring of light round a spinning record on the beat
        if (working) { ctx.strokeStyle = rgba(machine, 0.15 + 0.55 * beat); ctx.lineWidth = 0.35 * u; ctx.beginPath(); ctx.ellipse(cx, dy, 4.7 * u, 2.3 * u, 0, 0, Math.PI * 2); ctx.stroke(); }
      }
      // hands on top of the deck
      ctx.fillStyle = rgba(skin);
      for (const hd of hands) { const hp = Q(hd[0], hd[1]); ctx.beginPath(); ctx.arc(hp[0], hp[1], 0.75 * u, 0, Math.PI * 2); ctx.fill(); }
      // front panel: this DJ's strip
      ctx.fillStyle = rgba(failed ? [251, 113, 133] : label, working ? 0.55 + 0.4 * band : 0.7);
      ctx.fillRect(x - 11 * u, B + 1.4 * u, 22 * u, Math.max(2, u * 0.45));
      // the mark over the head
      const mr = L.strip ? 5 : Math.max(7, 2.4 * u), markY = top - (L.strip ? 0.8 * mr : 3.4 * u);
      if (needs) needsMark(ctx, x + 4 * u, markY, mr, t, seed);
      else if (done) stamp(ctx, true, x + 4 * u, markY, mr);
      else if (failed) stamp(ctx, false, x + 4 * u, markY, mr);
      s.spots.push({ id: a.id, x, y: top + 7 * u, r: Math.max(20, 7 * u) });
    });

    // ripples from taps
    for (const r of s.ripples) {
      const k = (t - r.t0);
      ctx.strokeStyle = `rgba(207, 250, 254, ${0.5 * (1 - k)})`; ctx.lineWidth = 2;
      ctx.beginPath(); ctx.arc(r.x, r.y, 20 + k * w * 0.1, 0, Math.PI * 2); ctx.stroke();
    }

    // ---- the floor and the crowd
    if (!L.strip) {
      const fy = L.panelBottom;
      const fg = ctx.createLinearGradient(0, fy, 0, h);
      fg.addColorStop(0, '#0A0914'); fg.addColorStop(1, '#05040A');
      ctx.fillStyle = fg; ctx.fillRect(0, fy, w, h - fy);
      // floor light pools in the beams' colours, throbbing with the bass
      ctx.globalCompositeOperation = 'lighter';
      for (let i = 0; i < 4; i++) {
        const cx = w * (0.15 + 0.23 * i + 0.04 * Math.sin(t * 0.5 + i)), rr = w * 0.12;
        const pg = ctx.createRadialGradient(cx, fy + (h - fy) * 0.35, 0, cx, fy + (h - fy) * 0.35, rr);
        pg.addColorStop(0, rgba(BEAMS[i], 0.05 + 0.2 * (bass * 0.7 + beat * 0.4))); pg.addColorStop(1, rgba(BEAMS[i], 0));
        ctx.fillStyle = pg; ctx.fillRect(cx - rr, fy, rr * 2, h - fy);
      }
      ctx.globalCompositeOperation = 'source-over';
      const armLift = clamp(bass * 1.4 + beat * 0.6 + 0.12);
      for (const m of s.crowd) {
        const bob = (Math.sin(t * 3.1 + m.ph) * 0.3 + beat) * m.r * 0.22 * (1 - 0.8 * rest);
        const x = m.x + Math.sin(t * 1.3 + m.ph) * m.r * 0.15 * m.lean, y = m.y - bob;
        const body = m.ri ? '#07060D' : '#0B0A15';
        // arms up
        if (m.arm < armLift) {
          ctx.strokeStyle = body; ctx.lineWidth = m.r * 0.28; ctx.lineCap = 'round';
          const hh = m.r * (1.2 + 1.0 * armLift) , sw = Math.sin(t * 4 + m.ph) * m.r * 0.3;
          ctx.beginPath(); ctx.moveTo(x - m.r * 0.9, y + m.r * 1.3); ctx.lineTo(x - m.r * 1.4 + sw, y - hh);
          if (m.arm2 < armLift) { ctx.moveTo(x + m.r * 0.9, y + m.r * 1.3); ctx.lineTo(x + m.r * 1.4 - sw, y - hh * 0.9); }
          ctx.stroke();
        }
        // rim light first, then the dark body over it
        ctx.fillStyle = 'rgba(129, 140, 248, 0.5)';
        ctx.beginPath(); ctx.arc(x, y - 1.5, m.r, 0, Math.PI * 2); ctx.fill();
        ctx.beginPath(); ctx.ellipse(x, y + m.r * 2.1 - 1.5, m.r * 1.7, m.r * 1.3, 0, 0, Math.PI * 2); ctx.fill();
        ctx.fillStyle = body;
        ctx.beginPath(); ctx.arc(x, y, m.r, 0, Math.PI * 2); ctx.fill();
        ctx.beginPath(); ctx.ellipse(x, y + m.r * 2.1, m.r * 1.7, m.r * 1.3, 0, 0, Math.PI * 2); ctx.fill();
      }
      // at rest: the idle ones are off shift, down in the crowd in their own colours
      (env.idle || []).forEach((a, i, all) => {
        const seed = hash(a.id), r = clamp(h * 0.021, 8, 26), x = w * (0.5 + (i - (all.length - 1) / 2) * 0.12) + Math.sin(t * 0.9 + seed * 9) * r * 0.2, y = h * 0.865 + Math.sin(t * 1.7 + seed * 7) * r * 0.08 - beat * r * 0.15;
        const coat = mixc(makerColor(a), [7, 6, 13], 0.45), skin = mixc(SKINS[Math.floor(seed * 3)], [7, 6, 13], 0.3);
        ctx.fillStyle = 'rgba(129, 140, 248, 0.55)'; ctx.beginPath(); ctx.arc(x, y - 1.5, r * 1.04, 0, Math.PI * 2); ctx.fill();
        ctx.fillStyle = rgba(coat); ctx.beginPath(); ctx.ellipse(x, y + r * 2.15, r * 1.75, r * 1.35, 0, 0, Math.PI * 2); ctx.fill();
        ctx.strokeStyle = rgba(mixc(a.color, [7, 6, 13], 0.25)); ctx.lineWidth = r * 0.34; ctx.beginPath(); ctx.arc(x, y + r * 0.75, r * 0.8, 0.35, Math.PI - 0.35); ctx.stroke();
        ctx.fillStyle = rgba(skin); ctx.beginPath(); ctx.arc(x, y, r, 0, Math.PI * 2); ctx.fill();
        ctx.fillStyle = rgba(HAIRS[Math.floor(seed * 7) % 3]); ctx.beginPath(); ctx.arc(x, y - r * 0.12, r * 1.02, Math.PI, 0); ctx.fill();
        s.spots.push({ id: a.id, x, y: y + r, r: Math.max(18, r * 2) });
      });
      // haze drifting low
      for (const f of s.fog) {
        const fx = ((t * 0.012 * (1 + f.ph * 0.2) + f.ph * 0.31) % 1.4 - 0.2) * w;
        const fr = w * f.sz * 0.5, fyy = h * f.y;
        const fgg = ctx.createRadialGradient(fx, fyy, 0, fx, fyy, fr);
        fgg.addColorStop(0, 'rgba(129, 140, 248, 0.07)'); fgg.addColorStop(1, 'rgba(129, 140, 248, 0)');
        ctx.fillStyle = fgg; ctx.fillRect(fx - fr, fyy - fr * 0.4, fr * 2, fr * 0.8);
      }
    }
    // the kick flash
    if (s.pulse > 0.02) { ctx.fillStyle = `rgba(190, 215, 255, ${(0.05 * clamp(s.pulse)).toFixed(3)})`; ctx.fillRect(0, 0, w, h); }
    dim(ctx, env);
  },
};
