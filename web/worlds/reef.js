// REEF: deep teal water with light rays drifting right, marine snow, swaying kelp, a quiet school of grey fish, bubbles from three
// vents and anemones on the floor. Each agent is a fish on one of three depths, its fins in its computer's colour: working
// fish flick their tails and bob, a waiting one hangs nose up under the amber "!" in the left third, a done one spreads its
// fins under a green check, a failed one is folded, rose and perfectly still. Every working agent also raises a jellyfish
// that bursts into green sparks when it finishes and flashes rose once when it fails. The anemones glow green or rose after
// a finish or a failure. Music: rays brighten, kelp sways harder, the vents blow more bubbles, the jellies pulse. A tap:
// rings, a burst of bubbles and the school scatters.
import { rng, clamp, mix, rgba, machinesOf, drawZzz } from '../engine.js';
import { ROSE_RGB, makerColor, mixc, scalec, variantOf, placeAgents, wrapPos, glide, forget, glow, dim, stateMark } from './kit.js';

const INK = '#0B0D14';
const CYAN = [125, 211, 252];

// ---- the fish sprite (AgentSprite.fish), vector, in its 20 x 11 box facing right ----
function fishShapes(pose, body, fin, variant, rose) {
  const T = c => (rose ? mixc(c, ROSE_RGB, 0.55) : c);
  let br;
  if (variant === 0) br = { x: 4.4, y: 3.2, w: 11.6, h: 6.4 };
  else if (variant === 1) br = { x: 4.0, y: 4.4, w: 13.2, h: 4.0 };
  else br = { x: 4.4, y: 4.0, w: 11.6, h: 4.8 };
  const midY = br.y + br.h / 2, midX = br.x + br.w / 2;
  const flick = pose === 'swim1' ? 1 : pose === 'swim0' ? -1 : 0;
  const tailOpen = pose === 'folded' ? 1.4 : pose === 'spread' ? 3.4 : 2.6;
  let finTop;
  if (pose === 'folded') finTop = br.y - 0.4;
  else if (pose === 'spread' || pose === 'upright') finTop = br.y - (variant === 2 ? 3.2 : 2.6);
  else finTop = br.y - (variant === 2 ? 2.8 : 2.1);
  const shapes = [
    { poly: [[br.x + 1.2, midY], [0.6, midY - tailOpen + flick], [1.6, midY + flick * 0.5], [0.6, midY + tailOpen + flick]], c: T(scalec(body, 0.75)) },
    { poly: [[br.x + 2.6, br.y + 0.8], [br.x + 4.4, finTop], [br.x + 8.0, finTop + 0.4], [br.x + 8.6, br.y + 0.8]], c: T(fin) },
    { ell: [midX, midY, br.w / 2, br.h / 2], c: T(body) },
  ];
  if (variant === 1) shapes.push({ poly: [[br.x + br.w - 1, midY - 1], [19.4, midY + 0.2], [br.x + br.w - 1, midY + 1]], c: T(body) });
  const pec = pose === 'spread' ? 2.2 : pose === 'folded' ? 0.6 : 1.5;
  shapes.push({ poly: [[midX - 0.6, midY + 0.6], [midX - 2.4, midY + pec + 0.8], [midX + 0.6, midY + 1.0]], c: T(scalec(body, 0.7)) });
  return { shapes, eye: [br.x + br.w - 3.2, midY - 1.4] };
}
function tracePath(ctx, sh) {
  ctx.beginPath();
  if (sh.poly) { sh.poly.forEach((p, i) => (i ? ctx.lineTo(p[0], p[1]) : ctx.moveTo(p[0], p[1]))); ctx.closePath(); }
  else ctx.ellipse(sh.ell[0], sh.ell[1], sh.ell[2], sh.ell[3], 0, 0, Math.PI * 2);
}
// (x, y) is the middle of the sprite, u px per art point
function drawFish(ctx, x, y, u, pose, body, fin, variant, rose) {
  const { shapes, eye } = fishShapes(pose, body, fin, variant, rose);
  ctx.save();
  ctx.translate(x, y); ctx.scale(u, u); ctx.translate(-10, -5.5);
  if (pose === 'upright') { ctx.translate(10, 6); ctx.rotate(-0.26); ctx.translate(-10, -6); }
  ctx.lineJoin = 'round'; ctx.strokeStyle = INK; ctx.lineWidth = 1.0; ctx.fillStyle = INK;
  for (const sh of shapes) { tracePath(ctx, sh); ctx.stroke(); ctx.fill(); }
  for (const sh of shapes) { tracePath(ctx, sh); ctx.fillStyle = rgba(sh.c); ctx.fill(); }
  ctx.fillStyle = '#F1F5F9'; ctx.beginPath(); ctx.arc(eye[0], eye[1], 1, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = INK; ctx.beginPath(); ctx.arc(eye[0] + 0.1, eye[1], 0.5, 0, Math.PI * 2); ctx.fill();
  ctx.restore();
}

// ---- jellyfish parts, prerendered per colour ----
function jellyParts(env, color, js) {
  const mk = (w, h, draw) => {
    const c = env.makeCanvas(Math.ceil(w * js) + 2, Math.ceil(h * js) + 2), g = c.getContext('2d');
    g.scale(js, js); draw(g); return c;
  };
  const bell = mk(40, 24, g => {
    const cx = 20, cy = 16, bw = 28, bh = 13;
    const sd = g.createRadialGradient(cx, cy - 4, 0, cx, cy - 4, 19);
    sd.addColorStop(0, rgba(color, 0.32)); sd.addColorStop(1, rgba(color, 0));
    g.fillStyle = sd; g.fillRect(0, 0, 40, 24);
    g.save();
    g.beginPath(); g.rect(0, 0, 40, cy); g.clip();
    g.beginPath(); g.ellipse(cx, cy, bw / 2, bh, 0, 0, Math.PI * 2); g.clip();
    const gr = g.createRadialGradient(cx, cy - bh * 0.55, 1, cx, cy - bh * 0.3, bw * 0.62);
    gr.addColorStop(0, 'rgba(255, 255, 255, 0.95)'); gr.addColorStop(0.35, rgba(color, 0.85)); gr.addColorStop(1, rgba(color, 0.1));
    g.fillStyle = gr; g.fillRect(0, 0, 40, 24);
    g.restore();
    g.fillStyle = rgba(color, 0.5);
    g.beginPath(); g.moveTo(cx - bw / 2, cy); g.quadraticCurveTo(cx, cy + 3, cx + bw / 2, cy); g.closePath(); g.fill();
    g.strokeStyle = rgba(color, 0.9); g.lineWidth = 1.2;
    g.save(); g.beginPath(); g.rect(0, 0, 40, cy); g.clip();
    g.beginPath(); g.ellipse(cx, cy, bw / 2, bh, 0, 0, Math.PI * 2); g.stroke(); g.restore();
  });
  const tent = mk(40, 34, g => {
    g.strokeStyle = rgba(color, 0.55); g.lineWidth = 1;
    for (let j = 0; j < 6; j++) {
      const x0 = 20 - 14 + 4 + j * 4;
      g.beginPath(); g.moveTo(x0, 1);
      for (let q = 1; q <= 12; q++) g.lineTo(x0 + Math.sin(q * 0.55 + j * 1.3) * q * 0.28, 1 + q * 2.3);
      g.stroke();
    }
  });
  const arm = mk(40, 28, g => {
    g.strokeStyle = rgba(color, 0.7); g.lineWidth = 2.2; g.lineCap = 'round';
    for (const s of [-1, 1]) {
      g.beginPath(); g.moveTo(20 + s * 3, 1);
      for (let q = 1; q <= 8; q++) g.lineTo(20 + s * 3 + Math.sin(q * 0.7 + s) * q * 0.5, 1 + q * 2);
      g.stroke();
    }
  });
  return { bell, tent, arm, js };
}
function anemoneImg(env, color, glow, sc) {
  const c = env.makeCanvas(Math.ceil(40 * sc), Math.ceil(30 * sc)), g = c.getContext('2d');
  g.scale(sc, sc);
  g.strokeStyle = rgba(color); g.lineWidth = 1.6; g.lineCap = 'round';
  for (let j = 0; j < 9; j++) {
    const a = -Math.PI / 2 + (j - 4) * 0.26, len = 7 + (j % 3) + (j % 3) * 0.5;
    g.beginPath(); g.moveTo(20, 27);
    g.quadraticCurveTo(20 + Math.cos(a) * len * 0.5, 27 + Math.sin(a) * len * 0.6, 20 + Math.cos(a) * len, 27 + Math.sin(a) * len);
    g.stroke();
  }
  if (glow) {
    const gr = g.createRadialGradient(20, 22, 0, 20, 22, 14);
    gr.addColorStop(0, rgba(color, 0.35)); gr.addColorStop(1, rgba(color, 0));
    g.fillStyle = gr; g.fillRect(0, 0, 40, 30);
  }
  return c;
}

export default {
  id: 'reef', name: 'Reef', accent: [94, 234, 212],

  init(env) {
    const { w, h } = env;
    const strip = env.layout === 'strip';
    const rand = rng(0.21);
    const u = strip ? h / 30 : clamp(Math.min(h / 230, w / 330), 2.4, 5.5);
    const floorY = Math.round(h * (strip ? 0.9 : 0.88));
    const s = {
      u, floorY, strip, T: 0, spots: [], pos: new Map(), jelly: new Map(), parts: [], rings: [], jparts: new Map(),
      anem: [0, 1, 2, 3].map(() => ({ done: 0, fail: 0 })), seen: new Set(), whaleOffset: 90,
    };
    // the water, then the seabed in front of the kelp
    const water = env.makeCanvas(w, h), g = water.getContext('2d');
    const gr = g.createLinearGradient(0, 0, 0, h);
    gr.addColorStop(0, '#05303D'); gr.addColorStop(0.45, '#021820'); gr.addColorStop(1, '#000306');
    g.fillStyle = gr; g.fillRect(0, 0, w, h);
    s.water = water;
    const bed = env.makeCanvas(w, h), b = bed.getContext('2d');
    b.fillStyle = '#010A0D';
    b.beginPath(); b.moveTo(0, h);
    const k = h / 300;
    for (let x = 0; x <= w + 20; x += 12) b.lineTo(x, floorY - (strip ? 1 : 3) * k * 1.4 - Math.sin(x * 0.013) * 1.6 * k - Math.sin(x * 0.041) * k);
    b.lineTo(w, h); b.closePath(); b.fill();
    if (!strip) {                                                     // a few rocks and shells on the sand
      for (let i = 0; i < 14; i++) {
        const x = rand() * w, rw = (10 + rand() * 30) * k, rh = rw * (0.35 + rand() * 0.3), y = floorY + (rand() * 0.5) * (h - floorY);
        b.fillStyle = i % 3 ? '#02131A' : '#031A22';
        b.beginPath(); b.ellipse(x, y, rw, rh, 0, Math.PI, 0); b.fill();
      }
    }
    s.bed = bed;
    // a ray
    const rh = floorY * 0.9, rw = rh * 0.9;
    const ray = env.makeCanvas(Math.ceil(rw), Math.ceil(rh)), rg = ray.getContext('2d');
    const rgr = rg.createLinearGradient(0, 0, 0, rh);
    rgr.addColorStop(0, 'rgba(127, 220, 255, 1)'); rgr.addColorStop(1, 'rgba(127, 220, 255, 0.25)');
    rg.fillStyle = rgr; rg.beginPath();
    rg.moveTo(0, 0); rg.lineTo(rw * 0.41, 0); rg.lineTo(rw, rh); rg.lineTo(rw * 0.27, rh); rg.closePath(); rg.fill();
    s.ray = ray; s.rw = rw; s.rh = rh;
    // kelp
    const kn = Math.round(54 * w / 1013 * 0.75 * (strip ? 0.75 : 0.55));
    s.kelp = [];
    for (let i = 0; i < kn; i++) {
      const hh = (strip ? 0.1 + rand() * 0.14 : 0.06 + rand() * 0.2) * h;
      s.kelp.push({ x: 20 + rand() * (w - 40), h: hh, green: rand() > 0.5, ph: rand() * 6.3, lean: (rand() - 0.5) * hh * 0.25 });
    }
    s.kelp.sort((a, b2) => a.h - b2.h);
    // marine snow, fixed seeds moved by the clock
    const sn = Math.round(clamp(w * h / 9000, 40, 260));
    s.snow = Array.from({ length: sn }, () => ({ x: rand(), y: rand(), v: 0.012 + rand() * 0.022, r: 0.7 + rand() * 1.6, ph: rand() * 6.3 }));
    // the quiet school
    s.school = Array.from({ length: 48 }, (_, i) => ({
      ox: (rand() * 2 - 1) * w * 0.07, oy: (rand() * 2 - 1) * h * (strip ? 0.12 : 0.07), gold: rand() > 0.82,
      dx: 0, dy: 0, vx: 0, vy: 0, bp: 1.3 + (i % 7) * 0.2, ph: i * 0.37,
    }));
    const L = strip ? h * 0.3 : clamp(h * 0.032, 14, 40);
    const fishImg = col => {
      const c = env.makeCanvas(Math.ceil(L * 1.2), Math.ceil(L * 0.5)), q = c.getContext('2d');
      q.scale(L / 18, L / 18); q.fillStyle = rgba(col, 0.9);
      q.beginPath(); q.ellipse(9, 4, 4.6, 1.9, 0, 0, Math.PI * 2); q.fill();
      q.beginPath(); q.moveTo(5.2, 4); q.lineTo(1.4, 1.2); q.lineTo(1.4, 6.8); q.closePath(); q.fill();
      return c;
    };
    s.sf = [fishImg([123, 139, 163]), fishImg([138, 151, 171])]; s.L = L;
    // anemones
    const asc = strip ? h * 0.9 / 30 : h * 0.14 / 30 * 1.1;
    s.asc = asc;
    s.aimg = { dim: anemoneImg(env, [29, 58, 68], false, asc), lit: anemoneImg(env, [52, 211, 153], true, asc), red: anemoneImg(env, ROSE_RGB, true, asc) };
    s.ax = [0.2, 0.4, 0.58, 0.76].map(f => f * w);
    s.vents = [0.12, 0.5, 0.86].map(f => f * w);
    s.vphase = 0;
    // a whale silhouette
    const wl = strip ? h * 1.6 : w * 0.2, wh = wl * 24 / 116;
    const whale = env.makeCanvas(Math.ceil(wl), Math.ceil(wh)), wg = whale.getContext('2d');
    wg.scale(wl / 116, wl / 116);
    wg.fillStyle = 'rgba(40, 97, 114, 0.7)';
    wg.beginPath(); wg.ellipse(58, 12.5, 44, 7.5, 0, 0, Math.PI * 2); wg.fill();
    wg.beginPath(); wg.moveTo(20, 12); wg.lineTo(0, 1); wg.lineTo(5, 12); wg.lineTo(0, 23); wg.closePath(); wg.fill();
    wg.beginPath(); wg.moveTo(69, 15); wg.lineTo(56, 24); wg.lineTo(49, 13); wg.closePath(); wg.fill();
    wg.fillStyle = '#90C7C8'; wg.beginPath(); wg.arc(95, 10.6, 0.8, 0, Math.PI * 2); wg.fill();
    s.whale = whale;
    return s;
  },

  frame(ctx, s, env) {
    const { w, h, audio } = env;
    const dt = env.dt || 0.05;
    s.T += dt * (1 - 0.5 * env.rest);
    const T = s.T, u = s.u, floorY = s.floorY, strip = s.strip;
    const bass = audio.bass, beat = audio.beat;
    ctx.drawImage(s.water, 0, 0, w, h);

    // light rays drift right
    const travel = w + s.rw * 1.4, speed = strip ? 12 : h * 0.04;
    for (let i = 0; i < 9; i++) {
      const x = wrapPos(i * travel / 9 + T * speed, travel) - s.rw * 0.9;
      const a = mix(0.02, 0.07, 0.5 - 0.5 * Math.cos(Math.PI * (T + i * 2.84) / 5.2));
      ctx.globalAlpha = clamp(a * (1 + 1.4 * bass) + 0.05 * beat, 0, 0.2);
      ctx.drawImage(s.ray, x, 0);
    }
    ctx.globalAlpha = 1;

    // marine snow
    ctx.fillStyle = `rgba(191, 232, 245, ${(0.4 + 0.3 * bass).toFixed(2)})`;
    for (const p of s.snow) {
      const y = wrapPos(p.y - T * p.v, 1) * h, x = (p.x + Math.sin(T * 0.3 + p.ph) * 0.004) * w;
      ctx.fillRect(x, y, p.r, p.r);
    }

    // the whale: a rare visitor, 19 s of every 97
    const wt = wrapPos(T + s.whaleOffset, 97);
    if (wt < 19) {
      const k = wt / 19;
      ctx.globalAlpha = 0.6 * Math.sin(Math.PI * clamp(k * 1.05, 0, 1)) ** 0.5;
      ctx.drawImage(s.whale, -s.whale.width + k * (w + s.whale.width * 2), h * (strip ? 0.25 : 0.2));
      ctx.globalAlpha = 1;
    }

    // kelp: two shades, tips under the fish
    const swayAmp = 1 + 0.9 * bass + 0.5 * beat;
    for (const green of [false, true]) {
      ctx.strokeStyle = green ? '#11584C' : '#0E3F52';
      ctx.lineWidth = Math.max(2, h * (strip ? 0.05 : 0.0042)); ctx.lineCap = 'round';
      ctx.beginPath();
      for (const kp of s.kelp) {
        if (kp.green !== green) continue;
        const sw = Math.sin(Math.PI * 2 * T / 6.98 + kp.ph) * kp.h * 0.11 * swayAmp;
        const by = floorY + 3;
        ctx.moveTo(kp.x, by);
        ctx.quadraticCurveTo(kp.x + kp.h * 0.22 + kp.lean * 0.3 + sw * 0.4, by - kp.h * 0.55, kp.x + kp.lean + sw, by - kp.h);
      }
      ctx.stroke();
    }
    ctx.drawImage(s.bed, 0, 0, w, h);

    const agents = env.agents;
    // anemones: green after a finish, rose after a failure, until the next task of their group
    for (let i = 0; i < 4; i++) {
      const grp = agents.filter(a => a.mi % 4 === i % machinesOf(env).length);
      const failed = grp.some(a => a.state === 'failed');
      const done = !failed && grp.some(a => a.state === 'done');
      const an = s.anem[i], r = Math.min(1, dt / 0.6);
      an.done += ((done ? 1 : 0) - an.done) * r; an.fail += ((failed ? 1 : 0) - an.fail) * r;
      const ang = Math.sin(Math.PI * 2 * (T / 3.5 + i * 0.07)) * 0.07 * (1 - an.fail);
      const bx = s.ax[i], by = floorY + (h - floorY) * 0.1 + 3, sc = s.asc;
      ctx.save(); ctx.translate(bx, by); ctx.rotate(ang); ctx.translate(-20 * sc, -27 * sc);
      ctx.globalAlpha = 1 - 0.7 * Math.max(an.done, an.fail); ctx.drawImage(s.aimg.dim, 0, 0);
      if (an.done > 0.01) { ctx.globalAlpha = an.done; ctx.drawImage(s.aimg.lit, 0, 0); }
      if (an.fail > 0.01) { ctx.globalAlpha = an.fail; ctx.drawImage(s.aimg.red, 0, 0); }
      ctx.restore();
    }
    ctx.globalAlpha = 1;

    // vents: rings of bubbles, more of them with the bass
    s.vphase += dt * (0.2 + 0.25 * bass) * (1 - 0.5 * env.rest);
    ctx.lineWidth = Math.max(1, h / 700);
    const riseH = floorY * (strip ? 0.9 : 0.8);
    s.vents.forEach((vx, vi) => {
      const n = 8 + Math.round(8 * bass);
      for (let i = 0; i < n; i++) {
        const age = wrapPos(s.vphase + i / n + vi * 0.31, 1);
        const wob = Math.sin(age * 9 + i * 1.7 + vi) * u * (strip ? 1 : 3) * (0.3 + age);
        const r = (strip ? 1.4 : 3 + 3 * ((i * 7 + vi) % 5) / 5) * (1 + 0.5 * beat) * (0.6 + 0.6 * age);
        ctx.strokeStyle = `rgba(191, 240, 255, ${(0.7 * (1 - age) * (1 - age * 0.3)).toFixed(3)})`;
        ctx.beginPath(); ctx.arc(vx + wob, floorY - age * riseH, r, 0, Math.PI * 2); ctx.stroke();
      }
    });

    // taps: rings, bubbles and a scatter
    for (const tap of env.taps) {
      s.rings.push({ x: tap.x, y: tap.y, t0: T });
      for (let i = 0; i < 14; i++) s.parts.push({ x: tap.x + (Math.random() - 0.5) * 20, y: tap.y, vx: (Math.random() - 0.5) * 40, vy: -20 - Math.random() * 50, life: 1.4, age: 0, c: [190, 240, 255], r: 2 + Math.random() * 2, ring: true });
      for (const f of s.school) {
        const ddx = f.ox + w / 2 + f.dx - tap.x, ddy = f.oy + h * 0.42 + f.dy - tap.y, d = Math.max(1, Math.hypot(ddx, ddy));
        if (d < w * 0.14) { f.vx += ddx / d * w * 0.3; f.vy += ddy / d * w * 0.12; }
      }
    }

    // the school: wanders slowly on a long path, facing the way it swims
    const gx = w / 2 + Math.sin(T * 0.11) * w * 0.36, gy = h * (strip ? 0.5 : 0.42) + Math.sin(T * 0.53) * h * (strip ? 0.14 : 0.1);
    const dir = Math.cos(T * 0.11) >= 0 ? 1 : -1;
    ctx.globalAlpha = (strip ? 0.5 : 0.55) * (1 - 0.3 * env.rest);
    for (const f of s.school) {
      f.vx += (-f.dx * 1.4 - f.vx * 1.9) * dt; f.vy += (-f.dy * 1.4 - f.vy * 1.9) * dt;
      f.dx += f.vx * dt; f.dy += f.vy * dt;
      const x = gx + dir * f.ox + f.dx, y = gy + f.oy + f.dy + Math.sin(T * Math.PI * 2 / (f.bp * 2) + f.ph) * h * 0.005;
      ctx.save(); ctx.translate(x, y); ctx.scale(dir, 1);
      ctx.drawImage(s.sf[f.gold ? 1 : 0], -s.L * 0.6, -s.L * 0.25);
      ctx.restore();
    }
    ctx.globalAlpha = 1;

    // jellies: one per working agent, as scenery above the fish
    const working = agents.filter(a => a.state === 'working').slice(0, 8);
    const lo = env.x0, hi = env.x1;
    const js = strip ? u * 0.5 * 0.8 : u * 0.5 * 1.5;
    working.forEach((a, k) => {
      let j = s.jelly.get(a.id);
      if (!j) {
        const base = mixc(a.color, CYAN, 0.35);
        const key = base.join(',') + '/' + js.toFixed(2);
        let parts = s.jparts.get(key);
        if (!parts) { if (s.jparts.size > 24) s.jparts.clear(); parts = jellyParts(env, base, js); s.jparts.set(key, parts); }
        j = { born: T, parts, key, x: 0, y: 0, ph: k * 0.37 + hash01(a.id) * 0.6 };
        s.jelly.set(a.id, j);
      }
      j.k = k;
      const home = lo + (hi - lo) * (k + 0.5) / working.length;
      j.x = home + Math.sin(Math.PI * 2 * (T + j.ph * 10) / 21) * w * 0.02;
      j.y = h * (strip ? 0.5 : 0.2) + Math.sin(Math.PI * 2 * (T + j.ph * 5) / 7) * h * (strip ? 0.08 : 0.025);
      j.alive = true;
    });
    for (const [id, j] of s.jelly) {
      const a = agents.find(q => q.id === id);
      if (a && a.state === 'working' && working.includes(a)) continue;
      s.jelly.delete(id);
      if (a && a.state === 'done') {
        for (const [col, n, v, r] of [[DONE_RGB, 34, 0.5, 2.6], [[167, 243, 208], 18, 0.42, 2.2], [[236, 253, 245], 12, 0.32, 2]]) {
          for (let i = 0; i < n; i++) {
            const ang = Math.random() * Math.PI * 2, sp = v * h * (0.4 + Math.random() * 0.6);
            s.parts.push({ x: j.x, y: j.y, vx: Math.cos(ang) * sp, vy: Math.sin(ang) * sp - 10, life: 1.1, age: 0, c: col, r: r * (strip ? 0.6 : 1) });
          }
        }
      } else if (a && a.state === 'failed') {
        const key = 'rose/' + js.toFixed(2);
        let rp = s.jparts.get(key);
        if (!rp) { rp = jellyParts(env, ROSE_RGB, js); s.jparts.set(key, rp); }
        s.rings.push({ x: j.x, y: j.y, t0: T, flash: true, parts: rp });
      }
    }
    for (const [id, j] of s.jelly) {
      const fade = clamp((T - j.born) / 0.6);
      const sq = 0.5 - 0.5 * Math.cos(Math.PI * 2 * (T + j.ph) / 1.4);
      drawJelly(ctx, j.parts, j.x, j.y, T, j.ph, sq, beat, fade * (1 - 0.25 * env.rest));
    }
    for (const r of s.rings) if (r.flash) {
      const k = (T - r.t0) / 0.3;
      if (k < 1) drawJelly(ctx, r.parts, r.x, r.y, 0, 0, 0, 0, 1 - k, true);
    }

    // agents: the fish
    s.spots = [];
    const lo2 = lo, hi2 = hi;
    const places = placeAgents(agents, { lo: lo2, hi: hi2, rows: 3 });
    const rowY = r => h * (strip ? [0.3, 0.5, 0.7][r] : [0.37, 0.545, 0.72][r]);
    // the fewer the fish, the bigger
    const want = strip ? s.u : clamp(Math.min(h * 0.175 / 15, (hi2 - lo2) / Math.max(2.2, Math.ceil(agents.length / 3) + 0.4) / 43), 2.4, 12);
    s.fu = s.fu ? s.fu + (want - s.fu) * Math.min(1, dt * 2) : want;
    const alone = agents.filter(a => a.state === 'needs').length < 2;
    for (const a of agents) {
      const u = s.fu, pl = places.get(a.id);
      const ty = a.state === 'needs' && alone ? rowY(1) : rowY(pl.row);
      const p = glide(s.pos, a.id, pl.x, ty, dt, a.state === 'failed');
      const idx = hash01(a.id);
      let y = p.y, x = p.x, pose;
      const body = makerColor(a), fin = a.color;
      if (a.state === 'working') {
        const slot = agents.indexOf(a);
        y += Math.sin(Math.PI * 2 * (T / 3.4 + slot * 0.37)) * 0.8 * u;
        x += Math.sin(T * 0.45 + idx * 20) * 1.6 * u;
        pose = Math.floor((T / 0.5 + slot * 0.13) % 2) === 0 ? 'swim0' : 'swim1';
      } else pose = a.state === 'needs' ? 'upright' : a.state === 'done' ? 'spread' : a.state === 'failed' ? 'folded' : 'swim0';
      drawFish(ctx, x, y, u, pose, body, fin, variantOf(a.id, 5), a.state === 'failed');
      stateMark(ctx, a, x + 1 * u, y - 8.2 * u, 4 * u * (strip ? 0.85 : 1), T);
      s.spots.push({ id: a.id, x, y, r: Math.max(18, 6 * u) });
    }
    forget(s.pos, agents);
    // at rest: the idle fish hang low over the sand and sleep
    if (!strip) (env.idle || []).forEach((a, i) => {
      const u = clamp(h * 0.0046, 1.9, 5.6), seed = hash01(a.id), x = hi - (i + 0.5) * Math.min(38 * u, (hi - lo) / 6.2), y = floorY - (5 + (i % 2) * 8) * u + Math.sin(T * 0.8 + seed * 9) * 0.6 * u;
      ctx.save(); ctx.globalAlpha = 0.6; drawFish(ctx, x, y, u, 'swim0', mixc(makerColor(a), [14, 70, 84], 0.4), mixc(a.color, [14, 70, 84], 0.4), variantOf(a.id, 5), false); ctx.restore();
      drawZzz(ctx, x + 13 * u, y - 6 * u, 6.5 * u, T, seed);
      s.spots.push({ id: a.id, x, y, r: Math.max(18, 6 * u) });
    });

    // effects: tap rings, sparks, bubbles
    ctx.lineWidth = Math.max(1, h / 700);
    for (const r of s.rings) {
      if (r.flash) continue;
      for (let k = 0; k < 2; k++) {
        const e = (T - r.t0 - k * 0.15) / 0.92;
        if (e < 0 || e > 1) continue;
        ctx.strokeStyle = `rgba(165, 243, 252, ${(0.7 * (1 - e)).toFixed(3)})`;
        ctx.beginPath(); ctx.ellipse(r.x, r.y, 5 + e * w * 0.07, 2 + e * w * 0.025, 0, 0, Math.PI * 2); ctx.stroke();
      }
    }
    s.rings = s.rings.filter(r => T - r.t0 < (r.flash ? 0.3 : 1.2));
    for (const p of s.parts) {
      p.age += dt; p.x += p.vx * dt; p.y += p.vy * dt; p.vy += (p.ring ? -12 : -8) * dt * 4; p.vx *= 0.985;
      const k = p.age / p.life;
      if (k >= 1) continue;
      if (p.ring) { ctx.strokeStyle = rgba(p.c, 0.7 * (1 - k)); ctx.beginPath(); ctx.arc(p.x, p.y, p.r, 0, Math.PI * 2); ctx.stroke(); }
      else { ctx.fillStyle = rgba(p.c, 1 - k); ctx.beginPath(); ctx.arc(p.x, p.y, p.r * (1 - 0.4 * k), 0, Math.PI * 2); ctx.fill(); }
    }
    s.parts = s.parts.filter(p => p.age < p.life).slice(-400);

    if (env.rest > 0.01) { ctx.fillStyle = `rgba(0, 0, 0, ${(0.3 * env.rest).toFixed(3)})`; ctx.fillRect(0, 0, w, h); }
  },
};

const DONE_RGB = [52, 211, 153];
function hash01(id) { let h = 2166136261; for (const c of String(id)) { h ^= c.charCodeAt(0); h = Math.imul(h, 16777619); } return (h >>> 0) / 4294967296; }

// the bell breathes (squeeze 0..1), the tentacles sway; (x, y) is the lip
function drawJelly(ctx, p, x, y, T, ph, sq, beat, alpha, still) {
  const js = p.js;
  ctx.globalAlpha = alpha;
  const sway = still ? 0 : Math.sin(Math.PI * 2 * (T + ph) / 2.4);
  const reach = still ? 1 : 0.92 + 0.16 * sq;
  ctx.save(); ctx.translate(x, y); ctx.rotate(0.09 * sway); ctx.scale(1, reach);
  ctx.drawImage(p.tent, -20 * js, 0);
  ctx.restore();
  ctx.save(); ctx.translate(x, y); ctx.rotate(-0.08 * (still ? 0 : Math.sin(Math.PI * 2 * (T + ph * 1.3) / 2)));
  ctx.drawImage(p.arm, -20 * js, 0);
  ctx.restore();
  ctx.save(); ctx.translate(x, y); ctx.scale(1 - 0.14 * sq, 1 + 0.12 * sq + 0.08 * beat);
  ctx.drawImage(p.bell, -20 * js, -16 * js);
  ctx.restore();
  ctx.globalAlpha = 1;
}
