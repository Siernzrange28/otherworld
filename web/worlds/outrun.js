// SUNSET DRIVE: a striped synthwave sun sinking behind two layers of neon mountains, a grid rushing toward you and palms passing
// on both sides. The scenery is quiet (violet and pink sun, a steady pink horizon); the agents are the cars: each one is an
// original car in its computer's colour with its maker's driver at the wheel, on one of two road rows. Working cars drive in
// place while the road moves under them; a car that needs you pulls into the left third with hazard lamps and the amber "!";
// a done car is parked at the far end under a green check; a failed one sits nose down, rose and perfectly still. Music is
// the gas: the bass and the kick speed the road and the mountains up and flare the sun and the grid. A tap sends a shockwave
// ring across the grid and a surge of speed.
import { rng, clamp, rgba, drawZzz, needsPulse, hash } from '../engine.js';
import { ROSE_RGB, makerColor, mixc, variantOf, placeAgents, wrapPos, glide, forget, dim, stateMark } from './kit.js';

const INK = '#0B0D14';
const PINK = [255, 46, 136];

// ---- the car (AgentSprite.car), vector, in its 21 x 10 box facing right ----
function drawCar(ctx, x, y, u, pose, chassis, driver, variant, rose, t, pulse) {
  const T = c => (rose ? mixc(c, ROSE_RGB, 0.55) : c);
  const hexc = h => [parseInt(h.slice(1, 3), 16), parseInt(h.slice(3, 5), 16), parseInt(h.slice(5, 7), 16)];
  let cabin, body;
  if (variant === 0) {
    cabin = { poly: [[6.5, 5.2], [9.5, 2.6], [14.5, 2.9], [16.8, 5.2]] };
    body = { poly: [[1, 8.4], [1, 5.6], [6, 5.0], [20.4, 6.0], [20.4, 8.4]] };
  } else if (variant === 1) {
    cabin = { rr: [6.5, 2.2, 9, 4.2, 2.2] };
    body = { rr: [1, 5.0, 19.4, 3.4, 1.4] };
  } else {
    cabin = { poly: [[4.2, 5.2], [4.6, 2.2], [13.2, 2.2], [16.2, 5.2]] };
    body = { poly: [[1.4, 8.4], [1.4, 4.8], [19.6, 5.2], [20.4, 6.4], [20.4, 8.4]] };
  }
  const shapes = [
    { ...cabin, c: [20, 24, 33] },
    { ...body, c: T(chassis) },
    { ell: [5, 8.5, 1.5, 1.5], c: [17, 19, 24] },
    { ell: [16, 8.5, 1.5, 1.5], c: [17, 19, 24] },
  ];
  const trace = sh => {
    ctx.beginPath();
    if (sh.poly) { sh.poly.forEach((p, i) => (i ? ctx.lineTo(p[0], p[1]) : ctx.moveTo(p[0], p[1]))); ctx.closePath(); }
    else if (sh.rr) {
      const [a, b, w, h, r] = sh.rr;
      ctx.moveTo(a + r, b); ctx.lineTo(a + w - r, b); ctx.quadraticCurveTo(a + w, b, a + w, b + r); ctx.lineTo(a + w, b + h - r);
      ctx.quadraticCurveTo(a + w, b + h, a + w - r, b + h); ctx.lineTo(a + r, b + h); ctx.quadraticCurveTo(a, b + h, a, b + h - r);
      ctx.lineTo(a, b + r); ctx.quadraticCurveTo(a, b, a + r, b); ctx.closePath();
    } else ctx.ellipse(sh.ell[0], sh.ell[1], sh.ell[2], sh.ell[3], 0, 0, Math.PI * 2);
  };
  ctx.save();
  ctx.translate(x, y); ctx.scale(u, u); ctx.translate(-10.5, -5);
  if (pose === 'nose') { ctx.translate(5, 8.4); ctx.rotate(0.16); ctx.translate(-5, -8.4); }
  ctx.lineJoin = 'round'; ctx.strokeStyle = INK; ctx.lineWidth = 1.0; ctx.fillStyle = INK;
  for (const sh of shapes) { trace(sh); ctx.stroke(); ctx.fill(); }
  for (const sh of shapes) { trace(sh); ctx.fillStyle = rgba(sh.c); ctx.fill(); }
  // the driver, seen through the side window
  ctx.fillStyle = rgba(T(driver)); ctx.fillRect(9.6, 3.4, 3, 2);
  ctx.fillStyle = rgba(T(hexc('#F1E3CF'))); ctx.beginPath(); ctx.arc(11.15, 2.95, 0.65, 0, Math.PI * 2); ctx.fill();
  // hubs
  ctx.fillStyle = rgba(T(hexc('#CBD5E1')));
  const spin = pose === 'drive1' ? 0.4 : 0;
  for (const wx of [5, 16]) { ctx.beginPath(); ctx.arc(wx + spin, 8.5, 0.55, 0, Math.PI * 2); ctx.fill(); }
  // lamps: headlight (dim when parked or wrecked), the pink tail light, amber hazards only while it waits on you
  const lit = pose !== 'parked' && pose !== 'nose';
  ctx.fillStyle = `rgba(248, 250, 252, ${lit ? 1 : 0.25})`; ctx.fillRect(19.6, 6.2, 0.9, 0.9);
  ctx.fillStyle = 'rgba(255, 46, 136, 0.95)'; ctx.fillRect(0.9, 5.9, 0.9, 0.9);
  if (pose === 'hazard') {
    ctx.fillStyle = `rgba(255, 176, 32, ${(0.35 + 0.65 * pulse).toFixed(3)})`;
    ctx.beginPath(); ctx.arc(19.85, 7.85, 0.65, 0, Math.PI * 2); ctx.fill();
    ctx.beginPath(); ctx.arc(1.25, 7.85, 0.65, 0, Math.PI * 2); ctx.fill();
  }
  ctx.restore();
}

function palmImage(env, k, lean, hh) {
  const iw = Math.ceil(hh * 1.2), ih = Math.ceil(hh * 1.25), c = env.makeCanvas(iw, ih), g = c.getContext('2d');
  const x = iw / 2 - hh * lean / 2, yb = ih - 2, tx = x + hh * lean + hh * 0.06, ty = yb - hh * 0.95;
  g.lineCap = 'round';
  g.strokeStyle = '#06000C'; g.lineWidth = hh * 0.045;
  g.beginPath(); g.moveTo(x, yb); g.quadraticCurveTo(x + hh * lean * 0.3 + hh * 0.06, yb - hh * 0.55, tx, ty); g.stroke();
  g.strokeStyle = 'rgba(255, 46, 136, 0.45)'; g.lineWidth = Math.max(1, hh * 0.013);
  g.beginPath(); g.moveTo(x + hh * 0.02, yb); g.quadraticCurveTo(x + hh * lean * 0.3 + hh * 0.08, yb - hh * 0.55, tx + hh * 0.02, ty); g.stroke();
  g.strokeStyle = '#06000C'; g.lineWidth = hh * 0.034;
  for (const a of [-2.95, -2.45, -1.95, -1.35, -0.85, -0.35, 0.15]) {
    const L = hh * 0.42;
    g.beginPath(); g.moveTo(tx, ty);
    g.quadraticCurveTo(tx + Math.cos(a) * L * 0.55, ty + Math.sin(a) * L * 0.55 - hh * 0.07, tx + Math.cos(a) * L, ty + Math.sin(a) * L * 0.45 + hh * 0.12);
    g.stroke();
  }
  g.strokeStyle = 'rgba(255, 46, 136, 0.35)'; g.lineWidth = Math.max(1, hh * 0.01);
  for (const a of [-2.45, -1.35, -0.35]) {
    const L = hh * 0.42;
    g.beginPath(); g.moveTo(tx, ty - 1);
    g.quadraticCurveTo(tx + Math.cos(a) * L * 0.55, ty + Math.sin(a) * L * 0.55 - hh * 0.08, tx + Math.cos(a) * L, ty + Math.sin(a) * L * 0.45 + hh * 0.1);
    g.stroke();
  }
  return { c, iw, ih, base: [x, yb] };
}

export default {
  id: 'outrun', name: 'Sunset drive', accent: [255, 46, 136],

  init(env) {
    const { w, h } = env;
    const strip = env.layout === 'strip';
    const rand = rng(0.05);
    const hy = Math.round(h * (strip ? 0.5 : 0.52));
    const cx = w / 2;
    const R = Math.min(hy * 0.58, w * 0.3);
    const sy = hy + R * 0.11;
    const s = {
      hy, cx, R, sy, strip, T: 0, spots: [], pos: new Map(), rings: [], gas: 1, boost: 0,
      sFar: 0, sNear: 0, grid: 0, pp: 0, ub: strip ? h / 30 : clamp(Math.min(h / 165, w / 290), 1.6, 7),
    };
    // sky, ground, glows and the still grid lines, once
    const bg = env.makeCanvas(w, h), g = bg.getContext('2d');
    let gr = g.createLinearGradient(0, 0, 0, hy);
    gr.addColorStop(0, '#04000C'); gr.addColorStop(0.5, '#22053D'); gr.addColorStop(0.85, '#6D0D58'); gr.addColorStop(1, '#FF3D8B');
    g.fillStyle = gr; g.fillRect(0, 0, w, hy);
    gr = g.createLinearGradient(0, hy, 0, h);
    gr.addColorStop(0, '#2A0640'); gr.addColorStop(1, '#05000A');
    g.fillStyle = gr; g.fillRect(0, hy, w, h - hy);
    // low sunset clouds: pink and orange streaks over the sun
    if (!strip) {
      for (let i = 0; i < 9; i++) {
        const y = hy - R * (0.15 + rand() * 0.85), len = w * (0.12 + rand() * 0.22), x = rand() * w, th = Math.max(2, h * (0.004 + rand() * 0.006));
        const sg = g.createLinearGradient(x - len, 0, x + len, 0);
        const col = i % 3 === 0 ? '251, 146, 60' : i % 3 === 1 ? '244, 114, 182' : '240, 171, 252';
        sg.addColorStop(0, `rgba(${col}, 0)`); sg.addColorStop(0.5, `rgba(${col}, 0.22)`); sg.addColorStop(1, `rgba(${col}, 0)`);
        g.fillStyle = sg; g.fillRect(x - len, y, len * 2, th);
      }
    }
    // the sun's glow in the sky and on the ground
    gr = g.createRadialGradient(cx, sy, R * 0.6, cx, sy, R * 1.9);
    gr.addColorStop(0, 'rgba(217, 70, 143, 0.35)'); gr.addColorStop(1, 'rgba(217, 70, 143, 0)');
    g.save(); g.beginPath(); g.rect(0, 0, w, hy); g.clip(); g.fillStyle = gr; g.fillRect(0, 0, w, hy); g.restore();
    g.save(); g.translate(cx, hy); g.scale(1, (h - hy) * 0.55 / (w * 0.38));
    gr = g.createRadialGradient(0, 0, 0, 0, 0, w * 0.38);
    gr.addColorStop(0, 'rgba(255, 61, 139, 0.3)'); gr.addColorStop(1, 'rgba(255, 61, 139, 0)');
    g.fillStyle = gr; g.fillRect(-w * 0.4, 0, w * 0.8, w * 0.4); g.restore();
    g.strokeStyle = 'rgba(192, 38, 211, 0.42)'; g.lineWidth = Math.max(1, h / 900);
    g.beginPath();
    const dh = w * 0.0035, db = w * 0.047;
    for (let j = -36; j <= 36; j++) { g.moveTo(cx + j * dh, hy); g.lineTo(cx + j * db, h); }
    g.stroke();
    s.bg = bg;
    // stars in five groups
    s.stars = [];
    const n = Math.round(clamp(w * hy / 6000, 30, 420));
    for (let k = 0; k < 5; k++) {
      const c = env.makeCanvas(w, hy), sg = c.getContext('2d');
      for (let i = k; i < n; i += 5) {
        sg.fillStyle = `rgba(255, 255, 255, ${(0.3 + rand() * 0.7).toFixed(2)})`;
        const r = Math.max(1, h / 900) * (0.7 + rand());
        sg.fillRect(rand() * w, rand() * hy * 0.62, r, r);
      }
      s.stars.push({ c, half: 0.8 + rand() * 2.2, ph: rand() * 6 });
    }
    // two ridge tiles that repeat every screen width
    const ridge = (count, amp, fill, stroke, sa, seed) => {
      const r2 = rng(seed), hs = Array.from({ length: count }, () => 0.3 + r2() * 0.7);
      const th = Math.ceil(amp + 4), c = env.makeCanvas(w, th), q = c.getContext('2d'), seg = w / count;
      q.beginPath(); q.moveTo(0, th - 1);
      for (let i = 0; i <= count; i++) q.lineTo(i * seg, th - 1 - hs[i % count] * amp);
      q.lineTo(w, th - 1); q.closePath(); q.fillStyle = fill; q.fill();
      q.beginPath();
      for (let i = 0; i <= count; i++) { const px = i * seg, py = th - 1 - hs[i % count] * amp; if (i) q.lineTo(px, py); else q.moveTo(px, py); }
      q.strokeStyle = stroke.replace('A', sa); q.lineWidth = Math.max(1.2, h / 700); q.lineJoin = 'round'; q.stroke();
      return { c, th };
    };
    s.far = ridge(strip ? 22 : 30, hy * (strip ? 0.5 : 0.42), '#170233', 'rgba(0, 229, 255, A)', 0.55, 0.105);
    s.near = ridge(strip ? 16 : 22, hy * (strip ? 0.3 : 0.22), '#0B0119', 'rgba(255, 46, 136, A)', 0.85, 0.106);
    // the sun: disc with its glow, prerendered
    const dsz = Math.ceil(R * 2 + 4), disc = env.makeCanvas(dsz, dsz), dg = disc.getContext('2d');
    gr = dg.createLinearGradient(0, 2, 0, 2 + 2 * R);
    gr.addColorStop(0, '#C4A1F5'); gr.addColorStop(1, '#D9468F');
    dg.fillStyle = gr; dg.beginPath(); dg.arc(R + 2, R + 2, R, 0, Math.PI * 2); dg.fill();
    s.disc = disc;
    // palms, three leans
    const ph = clamp(h * 0.26, 40, 400);
    s.palms = [-0.2, 0.05, 0.22].map(l => palmImage(env, 1, l, ph));
    s.palmH = ph;
    return s;
  },

  frame(ctx, s, env) {
    const { w, h, audio } = env;
    const dt = env.dt || 0.05;
    const { hy, cx, R, sy, strip } = s;
    const calm = 1 - 0.55 * env.rest;
    s.T += dt * calm;
    const T = s.T;
    // the gas: bass and kicks speed everything up, a tap adds a surge that fades
    for (const tap of env.taps) { s.boost = 1.5; s.rings.push({ x: tap.x, t0: T }); }
    s.boost = Math.max(0, s.boost - dt * 1.2);
    const gasT = (1 + 0.7 * audio.bass + 0.5 * audio.beat + s.boost) * calm;
    s.gas += (gasT - s.gas) * Math.min(1, dt * 2.5);
    s.sFar += dt * s.gas * w * 0.004; s.sNear += dt * s.gas * w * 0.0099; s.grid += dt * s.gas * 1.4 / 16; s.pp += dt * s.gas * 0.1;
    const beat = audio.beat, glow = clamp(audio.bass * 0.5 + beat * 0.5);

    ctx.drawImage(s.bg, 0, 0, w, h);
    // stars
    for (const st of s.stars) {
      ctx.globalAlpha = 0.25 + 0.75 * (0.5 + 0.5 * Math.sin((T + st.ph) * Math.PI / st.half));
      ctx.drawImage(st.c, 0, 0);
    }
    ctx.globalAlpha = 1;
    // far ridge
    const ridgeAt = (r, off) => {
      const o = wrapPos(off, w);
      ctx.drawImage(r.c, -o, hy - r.th + 1); ctx.drawImage(r.c, w - o, hy - r.th + 1);
    };
    ridgeAt(s.far, s.sFar);
    // the sun, clipped at the horizon, with its sliding dark bands; it flares with the music
    ctx.save();
    ctx.beginPath(); ctx.rect(0, 0, w, hy); ctx.clip();
    if (glow > 0.02) {
      const g = ctx.createRadialGradient(cx, sy, R * 0.9, cx, sy, R * (1.5 + 0.3 * glow));
      g.addColorStop(0, `rgba(244, 114, 182, ${(0.35 * glow).toFixed(3)})`); g.addColorStop(1, 'rgba(244, 114, 182, 0)');
      ctx.fillStyle = g; ctx.fillRect(cx - R * 2, sy - R * 2, R * 4, R * 4);
    }
    const sc = 1 + 0.025 * beat;
    ctx.drawImage(s.disc, cx - R * sc - 2, sy - R * sc - 2, (2 * R + 4) * sc, (2 * R + 4) * sc);
    ctx.save();
    ctx.beginPath(); ctx.arc(cx, sy, R, 0, Math.PI * 2); ctx.clip();
    ctx.fillStyle = '#3D0838';
    for (let k = 0; k < 6; k++) {
      const p = wrapPos(T / 6.9 + k / 6, 1), y = sy - R * 0.86 + p * R * 0.9, th = R * (0.02 + 0.1 * p);
      ctx.globalAlpha = p > 0.96 ? (1 - p) / 0.04 : 1;
      ctx.fillRect(cx - R, y - th / 2, R * 2, th);
    }
    ctx.restore();
    ctx.restore();
    ctx.globalAlpha = 1;
    ridgeAt(s.near, s.sNear);
    // the horizon: a steady pink line with a soft glow
    let gl = ctx.createLinearGradient(0, hy - h * 0.012, 0, hy + h * 0.012);
    gl.addColorStop(0, 'rgba(255, 122, 198, 0)'); gl.addColorStop(0.5, `rgba(255, 122, 198, ${(0.55 + 0.35 * glow).toFixed(2)})`); gl.addColorStop(1, 'rgba(255, 122, 198, 0)');
    ctx.fillStyle = gl; ctx.fillRect(0, hy - h * 0.012, w, h * 0.024);
    ctx.fillStyle = '#FF7AC6'; ctx.fillRect(0, hy - Math.max(1, h / 900), w, Math.max(1.5, h / 600));

    // the grid rushes toward you: sixteen lines, z = (k + f) / 16
    const gh = h - hy;
    ctx.fillStyle = '#FF2E88';
    for (let k = 0; k < 16; k++) {
      const z = wrapPos(s.grid + k / 16, 1), y = hy + gh * Math.pow(z, 2.1);
      ctx.globalAlpha = clamp((0.1 + 0.8 * z) * 0.5 * (1 + 0.8 * glow));
      const th = (0.6 + 1.5 * z) * h / 420;
      ctx.fillRect(0, y - th / 2, w, th);
    }
    ctx.globalAlpha = 1;

    // palms pass on both sides of the road, coming toward you
    const items = [];
    for (let i = 0; i < 8; i++) {
      const side = i % 2 ? 1 : -1, z = wrapPos(s.pp + Math.floor(i / 2) / 4 + (i % 2) * 0.125, 1);
      items.push({ z, side, v: i % 3 });
    }
    items.sort((a, b) => a.z - b.z);
    for (const it of items) {
      const z = it.z, y = hy + gh * Math.pow(z, 2.1), k = 0.06 + 0.94 * Math.pow(z, 1.35);
      const pm = s.palms[it.v], sw = pm.iw * k * (strip ? 0.8 : 1.5), shh = pm.ih * k * (strip ? 0.8 : 1.5);
      const x = cx + it.side * w * (0.1 + 0.52 * Math.pow(z, 1.25));
      ctx.globalAlpha = clamp(z * 7);
      ctx.drawImage(pm.c, x - pm.base[0] / pm.iw * sw, y - pm.base[1] / pm.ih * shh, sw, shh);
    }
    ctx.globalAlpha = 1;

    // the cars
    s.spots = [];
    const agents = env.agents;
    const lo = env.x0, hi = env.x1;
    // the fewer the cars, the bigger
    if (!strip) s.ub += (clamp(Math.min(h / 105, (hi - lo) / Math.max(2.6, Math.ceil(agents.length / 2) + 0.4) / 42), 1.6, 12) - s.ub) * Math.min(1, dt * 2 + (T < 0.5 ? 1 : 0));
    // at rest: the idle cars are parked far ahead, by the horizon
    if (!strip) (env.idle || []).forEach((a, i) => {
      const u = clamp(h / 215, 1.4, 5.5), x = hi - (i + 0.5) * Math.min(27 * u, (hi - lo) / 6.2), y = hy + gh * 0.075;
      ctx.save(); ctx.globalAlpha = 0.6; drawCar(ctx, x, y, u, 'parked', mixc(a.color, [40, 8, 48], 0.35), mixc(makerColor(a), [40, 8, 48], 0.35), variantOf(a.id, 2), false, 0, 0); ctx.restore();
      drawZzz(ctx, x + 5 * u, y - 5 * u, 6 * u, T, hash(a.id)); s.spots.push({ id: a.id, x, y, r: Math.max(18, 6 * u) });
    });
    const places = placeAgents(agents, { lo, hi, rows: 2, doneAtEnd: true });
    const rowY = r => (strip ? hy + (h - hy) * [0.28, 0.72][r] * 1 + (r ? 0 : 0) : hy + gh * [0.32, 0.74][r]);
    const rowU = r => (strip ? s.ub * (r ? 1.1 : 0.95) : s.ub * [0.82, 1.18][r]);
    const order = [...agents].sort((a, b) => places.get(a.id).row - places.get(b.id).row);
    for (const a of order) {
      const pl = places.get(a.id), row = pl.row, u = rowU(row), ry = rowY(row);
      const p = glide(s.pos, a.id, pl.x, ry, dt, a.state === 'failed');
      const slot = agents.indexOf(a);
      let x = p.x, y = p.y, pose;
      const chassis = a.color, driver = makerColor(a);
      const pulse = a.state === 'needs' ? needs(T, a.id) : 0;
      if (a.state === 'working') {
        pose = Math.floor((T / 0.24 + slot * 0.07) % 2) === 0 ? 'drive0' : 'drive1';
        y += Math.sin(T * Math.PI * 2 / 0.16) * 0.35 * u + Math.sin(T * 0.5 + slot) * 0.2 * u * 0;
        const g = ctx.createRadialGradient(x, y + 4.2 * u, 0, x, y + 4.2 * u, 12 * u);
        g.addColorStop(0, rgba(mixc(chassis, PINK, 0.45), 0.5 + 0.3 * glow)); g.addColorStop(1, rgba(chassis, 0));
        ctx.save(); ctx.translate(x, y + 4.2 * u); ctx.scale(1, 0.18); ctx.translate(-x, -(y + 4.2 * u));
        ctx.fillStyle = g; ctx.fillRect(x - 12 * u, y + 4.2 * u - 12 * u, 24 * u, 24 * u);
        ctx.restore();
      } else pose = a.state === 'needs' ? 'hazard' : a.state === 'done' ? 'parked' : a.state === 'failed' ? 'nose' : 'parked';
      drawCar(ctx, x, y, u, pose, chassis, driver, variantOf(a.id, 2), a.state === 'failed', T, pulse);
      stateMark(ctx, a, x, y - 8.5 * u, 3.4 * u * (strip ? 0.9 : 0.85), T);
      s.spots.push({ id: a.id, x, y, r: Math.max(18, 5.6 * u) });
    }
    forget(s.pos, agents);

    // tap shockwaves
    ctx.lineWidth = Math.max(1.5, h / 500);
    for (const r of s.rings) {
      const e = (T - r.t0) / 1.2;
      if (e < 0 || e > 1) continue;
      ctx.strokeStyle = `rgba(125, 249, 255, ${(0.8 * (1 - e)).toFixed(3)})`;
      ctx.beginPath(); ctx.ellipse(cx, hy + 2, 5 + e * w * 0.6, (5 + e * w * 0.6) * 0.1 + e * gh * 0.9, 0, 0, Math.PI); ctx.stroke();
    }
    s.rings = s.rings.filter(r => T - r.t0 < 1.3);
    dim(ctx, env);
  },
};

function needs(T, id) { return needsPulse(T, hash(id)); }
