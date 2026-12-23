// HARBOR: a harbour at night. A far shore whose windows are an equaliser, dark water with swells, a lighthouse on the breakwater
// whose white beam sweeps, a quay along the bottom. Each agent is a cargo ship in its computer's colour with a funnel in its
// maker's. Working: a quay crane swings over it and lifts a container. Needs you: the ship anchors in the far row, funnel
// grey, an amber lamp on the mast, and the lighthouse beam rests on the one that has waited longest. Done: a green check on
// the bridge. Failed: dark, rose lamp and a rose cross, perfectly still. Music: the far windows light by band, swells rise
// with the bass, the beam and ship lights flash on the beat, rings spread from working ships on every kick. A tap is a
// foghorn ripple.
import { ROSE, hash, rng, clamp, rgba } from '../engine.js';
import { makerColor, mixc, toward, dim, stars, needsMark, stamp, bars } from './kit.js';

const PALETTE = [[47, 93, 138], [63, 110, 78], [107, 76, 122], [81, 96, 111]];
const hex = c => `rgb(${c[0] | 0}, ${c[1] | 0}, ${c[2] | 0})`;

function layoutOf(env) {
  const { h } = env, strip = env.layout === 'strip', tall = env.layout === 'tall';
  return strip ? { strip, hz: 0.4, front: 0.8, back: 0.8, quay: 0.9 }
    : tall ? { strip, hz: 0.34, back: 0.5, front: 0.69, quay: 0.77 }
      : { strip, hz: 0.42, back: 0.585, front: 0.735, quay: 0.8 };
}

// a cargo ship on its own canvas (20 x 12 units); no lamp, that one is live
function shipSprite(env, u, stripe, funnel, dark, variant) {
  const S = 2, W = Math.ceil(22 * u), Hh = Math.ceil(13 * u);
  const c = env.makeCanvas(W * S, Hh * S), g = c.getContext('2d');
  g.scale(S * u, S * u); g.translate(1, 0.5);
  const R = (col, x, y, w, h) => { g.fillStyle = col; g.fillRect(x, y, w, h); };
  const mixd = (col, k) => hex(dark ? mixc(col, [11, 18, 32], k) : col);
  [[8, 5, 3, 3], [11, 5, 3, 3], [14, 6, 2, 2]].forEach((r, k) => R(mixd(PALETTE[(k + variant) % 4], 0.5), ...r));
  R(dark ? '#475569' : '#CBD5E1', 2, 4, 5, 4);
  R(dark ? '#1E293B' : '#0F172A', 3, 5, 3, 1);
  R(hex(funnel), 3, 1, 2, 3); R('#0F172A', 3, 1, 2, 0.5);
  R('#94A3B8', 16.5, 1.5, 0.5, 6.5);
  g.fillStyle = dark ? '#2B3544' : '#4A5567';
  g.beginPath(); g.moveTo(1, 8); g.lineTo(19.5, 8); g.lineTo(17, 11.5); g.lineTo(2, 11.5); g.lineTo(1, 10); g.closePath(); g.fill();
  R(dark ? '#64748B' : '#C8D2DF', 1, 8, 18.5, 1);
  R(hex(stripe), 2, 9.5, 15.5, 1);
  return c;
}

function beamImage(env, L) {
  const c = env.makeCanvas(Math.ceil(L), Math.ceil(L * 0.2)), g = c.getContext('2d');
  const gr = g.createLinearGradient(0, 0, L, 0);
  gr.addColorStop(0, 'rgba(248, 250, 252, 0.6)'); gr.addColorStop(0.4, 'rgba(226, 232, 240, 0.24)'); gr.addColorStop(1, 'rgba(226, 232, 240, 0)');
  g.fillStyle = gr; g.beginPath(); g.moveTo(0, L * 0.1 - 2); g.lineTo(L, 0); g.lineTo(L, L * 0.2); g.lineTo(0, L * 0.1 + 2); g.closePath(); g.fill();
  return c;
}

export default {
  id: 'harbor', name: 'Harbor', accent: [122, 162, 247],

  init(env) {
    const { w, h } = env, L = layoutOf(env), rand = rng(0.29);
    const hz = h * L.hz, quay = h * L.quay;
    const s = { L, hz, quay, spots: [], pos: new Map(), sprites: new Map(), rings: [], ripples: [], kickRings: [], lastKick: -9 };
    const sky = env.makeCanvas(w, h), g = sky.getContext('2d');
    const sg = g.createLinearGradient(0, 0, 0, hz);
    sg.addColorStop(0, '#060A16'); sg.addColorStop(1, '#0F1A30');
    g.fillStyle = sg; g.fillRect(0, 0, w, hz);
    stars(g, rand, w, hz * 0.9, Math.round(clamp(w * hz / 6000, 30, 500)), 0.7);
    // a pale moon
    if (!L.strip) {
      const mx = w * 0.68, my = hz * 0.32, mr = h * 0.035;
      const mg = g.createRadialGradient(mx, my, mr * 0.5, mx, my, mr * 5);
      mg.addColorStop(0, 'rgba(203, 213, 225, 0.28)'); mg.addColorStop(1, 'rgba(203, 213, 225, 0)');
      g.fillStyle = mg; g.fillRect(mx - mr * 5, my - mr * 5, mr * 10, mr * 10);
      g.fillStyle = '#DDE6F3'; g.beginPath(); g.arc(mx, my, mr, 0, Math.PI * 2); g.fill();
      g.fillStyle = '#C3CFE0'; g.beginPath(); g.arc(mx - mr * 0.3, my + mr * 0.2, mr * 0.25, 0, Math.PI * 2); g.fill();
    }
    // the far shore: building columns; `lit` carries the same columns with every window on
    const NB = L.strip ? 32 : 64, bw = w / NB, maxH = hz * (L.strip ? 0.3 : 0.34);
    const lit = env.makeCanvas(w, Math.ceil(maxH + 2)), lg = lit.getContext('2d');
    s.cols = [];
    const win = Math.max(2, Math.round(h / 270));
    for (let i = 0; i < NB; i++) {
      const bh = maxH * (0.25 + 0.75 * Math.pow(rand(), 1.4)), x = i * bw;
      g.fillStyle = '#0A1222'; g.fillRect(x, hz - bh, bw + 1, bh);
      g.fillStyle = '#0D182C'; g.fillRect(x, hz - bh, bw + 1, Math.max(1, win * 0.4));
      s.cols.push({ x, bh });
      for (let wy = hz - bh + win * 1.5; wy < hz - win; wy += win * 2.2) for (let wx = x + win * 0.8; wx < x + bw - win; wx += win * 1.8) {
        const on = rand();
        g.fillStyle = 'rgba(147, 170, 210, 0.12)'; g.fillRect(wx, wy, win, win);
        if (on < 0.78) { lg.fillStyle = on < 0.3 ? 'rgba(191, 211, 234, 0.95)' : on < 0.55 ? 'rgba(125, 211, 252, 0.9)' : 'rgba(199, 210, 254, 0.85)'; lg.fillRect(wx, wy - (hz - maxH) , win, win); }
      }
    }
    s.lit = lit; s.maxH = maxH; s.NB = NB; s.bw = bw;
    // the water, with faint swells and the sky's last light on the horizon
    const wg = g.createLinearGradient(0, hz, 0, h);
    wg.addColorStop(0, '#0B1B32'); wg.addColorStop(1, '#040C18');
    g.fillStyle = wg; g.fillRect(0, hz, w, h - hz);
    // the lighthouse and its breakwater, left
    const lx = w * (L.strip ? 0.045 : 0.085), top = h * (L.strip ? 0.1 : 0.12), base = hz + h * (L.strip ? 0.1 : 0.07);
    const lw = h * (L.strip ? 0.05 : 0.05);
    g.fillStyle = '#1F2733'; g.beginPath(); g.moveTo(lx - lw * 4, base + h * 0.03); g.lineTo(lx - lw * 2.5, base - 2); g.lineTo(lx + lw * 2.5, base - 2); g.lineTo(lx + lw * 4, base + h * 0.03); g.closePath(); g.fill();
    g.fillStyle = '#3A4456'; g.fillRect(lx - lw * 2.5, base - 2, lw * 5, 1.5);
    g.fillStyle = '#E2E8F0'; g.beginPath(); g.moveTo(lx - lw * 0.75, base - 2); g.lineTo(lx - lw * 0.5, top + lw * 1.7); g.lineTo(lx + lw * 0.5, top + lw * 1.7); g.lineTo(lx + lw * 0.75, base - 2); g.closePath(); g.fill();
    g.fillStyle = '#475569';
    for (const f of [0.35, 0.58, 0.8]) g.fillRect(lx - lw * 0.7, top + (base - top) * f, lw * 1.4, (base - top) * 0.07);
    g.fillStyle = '#1E293B'; g.fillRect(lx - lw * 0.62, top + lw * 0.3, lw * 1.24, lw * 1.4); g.fillRect(lx - lw * 0.45, top - lw * 0.3, lw * 0.9, lw * 0.6);
    s.lamp = { x: lx, y: top + lw, r: lw };
    s.sky = sky;
    s.beam = beamImage(env, Math.max(200, w * 0.9));
    s.swells = [];
    for (let r = 0; r < 14; r++) s.swells.push({ y: hz + (h * (L.quay) - hz) * (r + 0.5) / 14, ph: rand() * 6.28, sp: 0.3 + rand() * 0.5 });
    // the quay, once: concrete wall, top edge, the bottom foreground
    const q = env.makeCanvas(w, h), qg = q.getContext('2d');
    qg.fillStyle = '#2A3140'; qg.fillRect(0, quay, w, h - quay);
    qg.fillStyle = 'rgba(107, 117, 144, 0.8)'; qg.fillRect(0, quay, w, Math.max(1, h * 0.003));
    qg.fillStyle = '#1B212D'; qg.fillRect(0, quay + h * 0.008, w, Math.max(1, h * 0.004));
    qg.strokeStyle = 'rgba(203, 213, 225, 0.25)'; qg.lineWidth = Math.max(1, h / 540); qg.setLineDash([h * 0.03, h * 0.02]);
    qg.beginPath(); qg.moveTo(0, quay + (h - quay) * 0.72); qg.lineTo(w, quay + (h - quay) * 0.72); qg.stroke();
    s.quayImg = q;
    return s;
  },

  frame(ctx, s, env) {
    const { w, h, t, audio, agents } = env, L = s.L, dt = env.dt || 0.05, rest = env.rest || 0;
    const hz = s.hz, quay = s.quay, bass = audio.bass, beat = audio.beat;
    ctx.drawImage(s.sky, 0, 0, w, h);
    // the far shore's windows: one equaliser column per band group, bottom up
    const bv = bars(env, s.NB, 0.12);
    ctx.globalAlpha = 1;
    for (let i = 0; i < s.NB; i++) {
      const c = s.cols[i], k = clamp(bv[i] * 1.25 + 0.1 + 0.1 * Math.sin(t * 0.7 + i));
      const vis = Math.min(c.bh, c.bh * k * 1.2);
      if (vis < 1) continue;
      ctx.drawImage(s.lit, c.x, s.maxH - vis, s.bw + 1, vis, c.x, hz - vis, s.bw + 1, vis);
    }
    // the shore's reflection in the water: the same lit columns flipped, dim, rippling
    ctx.save();
    ctx.beginPath(); ctx.rect(0, hz, w, s.maxH); ctx.clip();
    ctx.globalAlpha = 0.22;
    ctx.translate(0, hz * 2); ctx.scale(1, -1);
    ctx.drawImage(s.lit, 0, hz - s.maxH, w, s.maxH, 0, hz - s.maxH + 0, w, s.maxH);
    ctx.restore();
    ctx.globalAlpha = 1;

    // swells: polylines across the water, taller with the bass, brighter on the beat
    const amp = (0.6 + 6 * bass + 4 * beat) * (h / 1080) * (1 - 0.6 * rest);
    ctx.lineWidth = Math.max(1, h / 900);
    for (let r = 0; r < s.swells.length; r++) {
      const sw = s.swells[r], persp = 0.35 + 0.65 * (r + 1) / s.swells.length;
      ctx.strokeStyle = `rgba(${40 + 40 * beat | 0}, ${90 + 60 * beat | 0}, ${140 + 60 * beat | 0}, ${0.18 + 0.25 * persp + 0.2 * audio.level})`;
      ctx.beginPath();
      for (let x = 0; x <= w; x += 24) {
        const y = sw.y + Math.sin(x * 0.012 / persp + t * sw.sp + sw.ph) * amp * persp + Math.sin(x * 0.005 + t * 0.3 + r) * amp * 0.5 * persp;
        if (x === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
      }
      ctx.stroke();
    }

    // ---- who goes where: waiting ships anchor in the far row, the rest berth at the quay
    const needsL = agents.filter(a => a.state === 'needs'), restL = agents.filter(a => a.state !== 'needs');
    const x0 = Math.max(env.x0, w * 0.1), x1 = env.x1;
    const single = L.strip;
    const frontMax = single ? 12 : 6;
    const frontL = restL.slice(0, frontMax), backL = single ? [] : [...needsL, ...restL.slice(frontMax)];
    const frontAll = single ? [...needsL, ...restL] : frontL;
    const place = [];
    const rowsInfo = [[frontAll, L.front, 1], [backL, L.back, 0.78]];
    for (const [lst, wyF, sc] of rowsInfo) {
      const pitch = (x1 - x0) / Math.max(lst.length, single ? 4 : 3);
      lst.forEach((a, i) => place.push({ a, wy: h * wyF, sc, tx: x0 + pitch * (i + 0.5), pitch, back: wyF === L.back && !single }));
    }
    // the beam target: the oldest waiting ship
    const oldest = needsL.slice().sort((p, q) => p.since - q.since)[0];
    // ---- the lighthouse beam
    const lamp = s.lamp;
    let target = null;
    const free = Math.sin(t * 0.33) * 0.5 + 0.5;
    let beamAng = (0.02 + 0.2 * free) * (1 - 0.6 * rest);
    s.beamAng = s.beamAng === undefined ? beamAng : s.beamAng;
    const op = oldest && place.find(p => p.a.id === oldest.id);
    if (op) { const p = s.pos.get(op.a.id); if (p) beamAng = Math.atan2(op.wy - op.sc * 8 * Math.min(1, 0.6) - lamp.y, p.x - lamp.x); }
    s.beamAng = toward(s.beamAng, beamAng, dt, 2.5);
    ctx.globalCompositeOperation = 'lighter';
    ctx.save(); ctx.translate(lamp.x, lamp.y); ctx.rotate(s.beamAng);
    ctx.globalAlpha = clamp(0.5 + 0.7 * beat + 0.3 * bass) * (1 - 0.4 * rest);
    ctx.drawImage(s.beam, 0, -s.beam.height / 2);
    ctx.restore();
    ctx.globalAlpha = 1;
    const lgl = ctx.createRadialGradient(lamp.x, lamp.y, 0, lamp.x, lamp.y, lamp.r * (1.6 + 1.6 * beat));
    lgl.addColorStop(0, 'rgba(248, 250, 252, 0.8)'); lgl.addColorStop(1, 'rgba(248, 250, 252, 0)');
    ctx.fillStyle = lgl; ctx.fillRect(lamp.x - lamp.r * 4, lamp.y - lamp.r * 4, lamp.r * 8, lamp.r * 8);
    ctx.globalCompositeOperation = 'source-over';

    // kick: a ring spreads from every working ship
    if (audio.kick > 0.15 && t - s.lastKick > 0.12) {
      s.lastKick = t;
      for (const p of place) if (p.a.state === 'working') s.kickRings.push({ id: p.a.id, t0: t });
      if (s.kickRings.length > 60) s.kickRings.splice(0, s.kickRings.length - 60);
    }
    s.kickRings = s.kickRings.filter(r => t - r.t0 < 1.4);

    // ---- the ships (far row first)
    place.sort((p, q) => p.wy - q.wy);
    s.spots = [];
    // at rest: the idle ships ride at anchor far out, dark
    if (!single) (env.idle || []).forEach((a, i) => {
      const u = clamp(w / 480, 1.5, 5), seed = hash(a.id), key = `${a.id}/idle/${u.toFixed(1)}`, night = [17, 24, 39];
      let spr = s.sprites.get(key);
      if (!spr) { spr = shipSprite(env, u, mixc(a.color, night, 0.3), mixc(makerColor(a), night, 0.3), false, Math.floor(seed * 4)); s.sprites.set(key, spr); }
      const x = x1 - (i + 0.5) * Math.min(29 * u, (x1 - x0) / 6.2), y = hz + (h * L.back - hz) * (0.34 + 0.2 * (i % 2)) + Math.sin(t * 0.8 + seed * 9) * u * 0.14, sw = spr.width / 2, sh = spr.height / 2;
      ctx.globalAlpha = 0.62; ctx.drawImage(spr, x - sw / 2, y - sh + 0.5 * u, sw, sh); ctx.globalAlpha = 1;
      s.spots.push({ id: a.id, x, y: y - 5 * u, r: Math.max(18, 8 * u) });
    });
    const seen = new Set();
    const baseU = single ? clamp(Math.min(place.length ? ((x1 - x0) / Math.max(place.length, 4)) / 24 : 5, h * 0.09 / 12 * 1.5), 1, 12) : null;
    const rowU = lst => clamp(((x1 - x0) / Math.max(lst.length, 3)) / 24, 2, 13);
    const uFront = single ? baseU : rowU(frontAll), uBack = rowU(backL);
    for (const p of place) {
      const a = p.a, seed = hash(a.id), state = a.state;
      seen.add(a.id);
      const failed = state === 'failed', needs = state === 'needs', working = state === 'working', done = state === 'done';
      const u = p.back ? uBack * 0.8 : uFront;
      let ps = s.pos.get(a.id); if (!ps) ps = { x: p.tx };
      ps.x = failed ? p.tx : toward(ps.x, p.tx, dt, 3);
      s.pos.set(a.id, ps);
      const x = ps.x;
      const machine = a.color, prov = makerColor(a);
      const sprKey = `${a.id}/${state}/${u.toFixed(1)}`;
      let spr = s.sprites.get(sprKey);
      if (!spr) {
        const stripe = failed ? mixc(machine, [17, 24, 39], 0.5) : machine;
        const funnel = needs ? [156, 163, 175] : failed ? mixc(prov, [17, 24, 39], 0.5) : prov;
        spr = shipSprite(env, u, stripe, funnel, failed, Math.floor(seed * 4));
        if (s.sprites.size > 60) s.sprites.clear();
        s.sprites.set(sprKey, spr);
      }
      const bob = failed ? 0 : Math.sin(t * 1.1 + seed * 9) * u * 0.18 * (1 + 3 * bass) * (1 - 0.6 * rest) + beat * u * 0.15;
      const tilt = failed ? 0 : Math.sin(t * 0.9 + seed * 5) * 0.006 * (1 + 2 * bass);
      const sw = spr.width / 2, sh = spr.height / 2;
      const wy = p.wy;
      const dx = x - 10.5 * u - 0 + 0, dyTop = wy - 11.5 * u - 0.5 * u;           // hull bottom sits on the waterline
      // the crane: legs from the quay, a boom over the ship, a container on a cable
      if (working && !p.back) {
        const cx = x - 8.5 * u, cb = quay + 4, ctop = dyTop - 1.2 * u;
        ctx.strokeStyle = '#94A3B8'; ctx.lineWidth = Math.max(1.5, u * 0.5);
        ctx.beginPath(); ctx.moveTo(cx, cb); ctx.lineTo(cx, ctop); ctx.moveTo(cx + 2.2 * u, cb); ctx.lineTo(cx + 2.2 * u, ctop + 0.5 * u); ctx.stroke();
        ctx.lineWidth = Math.max(1, u * 0.3); ctx.beginPath(); ctx.moveTo(cx, ctop + 4 * u); ctx.lineTo(cx + 2.2 * u, ctop + 4 * u); ctx.stroke();
        const lift = 0.5 - 0.5 * Math.cos((t / 3.6 + seed) * Math.PI * 2) + 0.35 * beat;
        const bl = 13 * u, tipx = cx + 1.1 * u + bl, tipy = ctop - 0.8 * u * lift;
        ctx.strokeStyle = '#CBD5E1'; ctx.lineWidth = Math.max(1.5, u * 0.5);
        ctx.beginPath(); ctx.moveTo(cx + 1.1 * u, ctop + 0.3 * u); ctx.lineTo(tipx, tipy); ctx.stroke();
        ctx.fillStyle = '#475569'; ctx.fillRect(cx - 1.4 * u, ctop - 0.6 * u, 5 * u, 2 * u);
        const hang = (3 + 3 * (1 - clamp(lift))) * u, bx = tipx - 1 * u;
        ctx.strokeStyle = 'rgba(203, 213, 225, 0.7)'; ctx.lineWidth = Math.max(1, u * 0.15);
        ctx.beginPath(); ctx.moveTo(bx, tipy); ctx.lineTo(bx, tipy + hang); ctx.stroke();
        ctx.fillStyle = rgba(PALETTE[Math.floor(seed * 4)]); ctx.fillRect(bx - 1.5 * u, tipy + hang, 3 * u, 1.8 * u);
        ctx.fillStyle = 'rgba(255, 255, 255, 0.25)'; ctx.fillRect(bx - 1.5 * u, tipy + hang, 3 * u, 0.3 * u);
      }
      // reflection (flipped, dim), then the ship
      ctx.save();
      ctx.translate(dx + sw / 2 + 0, wy + bob); ctx.rotate(tilt);
      ctx.save(); ctx.scale(1, -0.55); ctx.globalAlpha = 0.22; ctx.drawImage(spr, -sw / 2, -sh + 1.4 * u * 0.9, sw, sh); ctx.restore();
      ctx.drawImage(spr, -sw / 2, -sh + 0.5 * u, sw, sh);
      // lights: the bridge windows flash on the beat; the mast lamp is white, amber when waiting
      const lx = -sw / 2 + (1 + 16.75) * u, ly = -sh + 0.5 * u + (0.5 + 1.25) * u;
      if (working || done) { ctx.fillStyle = `rgba(224, 242, 254, ${0.2 + 0.6 * beat})`; ctx.fillRect(-sw / 2 + 4 * u, -sh + 0.5 * u + 5.5 * u, 3 * u, u); }
      if (failed) { ctx.fillStyle = ROSE; ctx.beginPath(); ctx.arc(lx, ly, u * 0.9, 0, Math.PI * 2); ctx.fill(); }
      else if (!needs) {
        const g2 = ctx.createRadialGradient(lx, ly, 0, lx, ly, u * 2);
        g2.addColorStop(0, `rgba(248, 250, 252, ${0.35 + 0.5 * beat})`); g2.addColorStop(1, 'rgba(248, 250, 252, 0)');
        ctx.fillStyle = g2; ctx.fillRect(lx - u * 2, ly - u * 2, u * 4, u * 4);
        ctx.fillStyle = '#F8FAFC'; ctx.beginPath(); ctx.arc(lx, ly, u * 0.55, 0, Math.PI * 2); ctx.fill();
      }
      ctx.restore();
      const lamp2 = [dx + sw / 2 + lx * Math.cos(tilt), wy + bob + ly];
      if (needs) needsMark(ctx, lamp2[0], lamp2[1] - 1.4 * u - 6, Math.max(7, u * 1.6), t, seed);
      if (done) stamp(ctx, true, dx + sw / 2 - sw / 2 + 4.5 * u, wy + bob - 11 * u, Math.max(7, u * 1.3));
      if (failed) stamp(ctx, false, dx + sw / 2 - sw / 2 + 4.5 * u, wy + bob - 11 * u, Math.max(7, u * 1.3));
      // wake rings from this ship's kicks
      for (const r of s.kickRings) if (r.id === a.id) {
        const k = (t - r.t0) / 1.4;
        ctx.strokeStyle = `rgba(147, 197, 253, ${0.4 * (1 - k)})`; ctx.lineWidth = Math.max(1, u * 0.2);
        ctx.beginPath(); ctx.ellipse(x, wy, u * (6 + 14 * k), u * (0.9 + 2.2 * k) * 0.6, 0, 0, Math.PI * 2); ctx.stroke();
      }
      s.spots.push({ id: a.id, x, y: wy - 5 * u, r: Math.max(20, 9 * u) });
    }
    for (const id of [...s.pos.keys()]) if (!seen.has(id)) s.pos.delete(id);

    // ---- the quay in front: bollards and a strip in each ship's colour
    ctx.drawImage(s.quayImg, 0, 0, w, h);
    if (!L.strip) {
      for (const p of place) {
        if (p.back) continue;
        const m = p.a.color, ps = s.pos.get(p.a.id), x = ps ? ps.x : p.tx, u = uFront;
        const failed = p.a.state === 'failed';
        ctx.fillStyle = rgba(mixc(m, [42, 49, 64], 0.3));
        ctx.fillRect(x - 9 * u, quay + h * 0.014, 2 * u, 2 * u); ctx.fillRect(x + 7 * u, quay + h * 0.014, 2 * u, 2 * u);
        ctx.fillStyle = rgba(failed ? [251, 113, 133] : m, 0.9); ctx.fillRect(x - 8 * u, quay + h * 0.012 + 2 * u, 16 * u, Math.max(2, u * 0.4));
      }
    }
    // quay lamps between the berths, flashing white with the beat
    if (!L.strip) {
      const nf = Math.max(frontAll.length, 3);
      for (let k = 0; k <= nf; k++) {
        const px = x0 + (x1 - x0) * k / nf, ph2 = h * 0.075, py = quay;
        ctx.strokeStyle = '#475569'; ctx.lineWidth = Math.max(2, h / 360);
        ctx.beginPath(); ctx.moveTo(px, py); ctx.lineTo(px, py - ph2); ctx.stroke();
        const pg = ctx.createRadialGradient(px, py - ph2, 0, px, py - ph2, h * 0.04);
        pg.addColorStop(0, `rgba(226, 240, 255, ${0.45 + 0.5 * beat})`); pg.addColorStop(1, 'rgba(226, 240, 255, 0)');
        ctx.fillStyle = pg; ctx.fillRect(px - h * 0.04, py - ph2 - h * 0.04, h * 0.08, h * 0.08);
        ctx.fillStyle = '#F1F5F9'; ctx.beginPath(); ctx.arc(px, py - ph2, h * 0.004, 0, Math.PI * 2); ctx.fill();
      }
    }
    // a tap: a foghorn ripple on the water
    for (const tp of env.taps) s.ripples.push({ x: tp.x, y: clamp(tp.y, hz + 10, quay - 5), t0: t });
    s.ripples = s.ripples.filter(r => t - r.t0 < 2);
    for (const r of s.ripples) {
      const k = (t - r.t0) / 2;
      ctx.strokeStyle = `rgba(191, 211, 234, ${0.8 * (1 - k)})`; ctx.lineWidth = 2;
      for (let j = 0; j < 3; j++) { const kk = clamp(k - j * 0.12); if (kk <= 0) continue; ctx.beginPath(); ctx.ellipse(r.x, r.y, w * 0.2 * kk, w * 0.04 * kk, 0, 0, Math.PI * 2); ctx.stroke(); }
    }
    dim(ctx, env);
  },
};
