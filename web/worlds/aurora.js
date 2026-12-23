// AURORA: northern lights over a frozen lake. Stars, a dim teal aurora that is always on, the sky reflected in the ice, pines on
// the shore. Each working agent raises a curtain of light in its computer's colour that breathes, with the agent standing on
// the ice under it; one that needs you raises an amber curtain that throbs; when every agent is done the sky floods green
// under a violet corona; a failure leaves a still rose glow over the sky. Music lifts the curtains; a tap sends a shimmer
// outward. A good example to copy: it draws once what does not move, and moves the rest with transforms.
import { needsPulse, hash, rng, clamp, rgba, drawAgent, drawBot, drawZzz } from '../engine.js';

const TEAL = [45, 212, 191], GREEN = [52, 211, 153], MINT = [167, 243, 208], VIOLET = [232, 121, 249];
const ROSE = [251, 113, 133], AMBER_RGB = [255, 176, 32];

// a ribbon of light: columns of a vertical gradient, tallest in the middle
function ribbon(env, wpx, hpx, color, alpha, amp, seed) {
  const c = env.makeCanvas(wpx, hpx), g = c.getContext('2d');
  const grad = g.createLinearGradient(0, 0, 0, hpx);
  grad.addColorStop(0, rgba(color, 0)); grad.addColorStop(0.65, rgba(color, alpha * 0.62)); grad.addColorStop(1, rgba(color, alpha));
  g.fillStyle = grad;
  const k = 1013 / Math.max(200, wpx) * 0.5;                    // the wave numbers are per half point
  for (let x = 0; x < wpx; x += 3) {
    const e = Math.sin(Math.PI * x / wpx);
    const hh = (0.42 + 0.3 * Math.sin(x * 0.011 * k * 2 + seed) + 0.22 * Math.sin(x * 0.031 * k * 2 + seed * 2)) * e * amp * hpx * 0.92;
    if (hh < 1) continue;
    g.globalAlpha = clamp(0.5 + 0.45 * Math.sin(x * 0.05 * k * 2 + seed));
    g.fillRect(x, hpx - hh, 2.3, hh);
  }
  return c;
}

function curtain(env, wpx, hpx, color, alpha, amp, seed) {
  return { a: ribbon(env, wpx, hpx, color, alpha, amp, seed), b: ribbon(env, wpx, hpx, color, alpha * 0.8, amp * 0.8, seed + 3.1), wpx, hpx };
}
// two ribbons drifting against each other (8.5 s and 6.3 s), rising and falling (4.1 s, 5.3 s)
function drawCurtain(ctx, c, cx, baseY, t, phase, lift, alpha) {
  if (alpha <= 0.003) return;
  const ease = x => 0.5 - 0.5 * Math.cos(x);
  for (const [k, img] of [[0, c.a], [1, c.b]]) {
    const drift = (k === 0 ? 14 : -10) * c.wpx / 300 * (2 * ease(Math.PI * 2 * (t + phase + k * 2) / (k === 0 ? 17 : 12.6)) - 1);
    const sy = (k === 0 ? 0.82 + 0.36 * ease(Math.PI * 2 * (t + phase + k) / 8.2) : 1.15 - 0.3 * ease(Math.PI * 2 * (t + phase + k) / 10.6)) * lift;
    const sx = 0.97 + 0.06 * ease(Math.PI * 2 * (t + phase) / (14.2 + k * 3.4));
    ctx.globalAlpha = alpha * (k === 0 ? 1 : 0.7);
    ctx.drawImage(img, cx - c.wpx * sx / 2 + drift, baseY - c.hpx * sy, c.wpx * sx, c.hpx * sy);
  }
  ctx.globalAlpha = 1;
}

export default {
  id: 'aurora', name: 'Aurora', accent: [125, 211, 252],

  init(env) {
    const { w, h } = env;
    const rand = rng(0.44);
    const shoreY = Math.round(h * (env.layout === 'strip' ? 0.82 : 0.78));
    const s = {
      shoreY, spots: [], curtains: new Map(), waves: [], fade: new Map(),
      green: 0, red: 0, lastT: 0,
    };
    // the sky, once
    const sky = env.makeCanvas(w, h), g = sky.getContext('2d');
    const grad = g.createLinearGradient(0, 0, 0, shoreY);
    grad.addColorStop(0, '#01020A'); grad.addColorStop(0.6, '#06102A'); grad.addColorStop(1, '#0D1C3D');
    g.fillStyle = grad; g.fillRect(0, 0, w, shoreY);
    g.fillStyle = '#02040C'; g.fillRect(0, shoreY, w, h - shoreY);
    s.sky = sky;
    // stars in six groups that twinkle at their own pace (small rects drawn each frame: cheaper than six layers)
    s.stars = [];
    const n = Math.round(clamp(w * shoreY / 7000, 40, 600));
    for (let k = 0; k < 6; k++) s.stars.push({ pts: [], half: 0.7 + rand() * 2, phase: rand() * 6 });
    for (let i = 0; i < n; i++) {
      const a = 0.2 + rand() * 0.8, r = Math.max(0.7, h / 900) * (0.6 + rand() * 0.9);
      s.stars[i % 6].pts.push([rand() * w, rand() * shoreY * 0.92, r, a]);
    }
    // the ambient curtain, the green flood and its corona, the failure glow
    const span = w * 0.9, ch = Math.round(shoreY * 0.62);
    s.ambient = curtain(env, Math.round(span), ch, TEAL, 0.24, 0.6, 2.2);
    s.greenA = curtain(env, Math.round(span), ch, GREEN, 1, 1.5, 8.8);
    s.greenB = curtain(env, Math.round(span * 0.8), Math.round(ch * 0.85), MINT, 0.5, 1.1, 3.3);
    s.violet = curtain(env, Math.round(span), Math.round(ch * 1.1), VIOLET, 0.7, 1.6, 2.7);
    s.redC = curtain(env, Math.round(span), ch, ROSE, 0.7, 1.2, 5.5);
    // the corona: a soft violet glow with rays, held still so completion reads in one look
    const cr = env.makeCanvas(Math.round(span), ch), cg = cr.getContext('2d');
    const cx = span * 0.55, cy = ch * 0.35, R = ch * 0.6;
    const rg = cg.createRadialGradient(cx, cy, 0, cx, cy, R);
    rg.addColorStop(0, 'rgba(240, 171, 252, 0.55)'); rg.addColorStop(1, 'rgba(240, 171, 252, 0)');
    cg.fillStyle = rg; cg.fillRect(0, 0, span, ch);
    cg.strokeStyle = 'rgba(251, 207, 232, 0.8)'; cg.lineWidth = Math.max(1, h / 700);
    cg.beginPath();
    for (let k = 0; k < 23; k++) {
      const a = k / 22 * Math.PI;
      cg.moveTo(cx + Math.cos(a) * R * 0.5, ch * 0.7 - Math.sin(a) * R * 0.35);
      cg.lineTo(cx + Math.cos(a) * R * 0.95, ch * 0.7 - Math.sin(a) * R * 0.72);
    }
    cg.stroke();
    s.corona = cr;
    // the shore: hills and pines in silhouette, and the dark ice under them
    const shore = env.makeCanvas(w, h), sh = shore.getContext('2d');
    const ice = sh.createLinearGradient(0, shoreY, 0, h);
    ice.addColorStop(0, 'rgba(2, 4, 14, 0.35)'); ice.addColorStop(1, 'rgba(1, 2, 8, 0.9)');
    sh.fillStyle = ice; sh.fillRect(0, shoreY, w, h - shoreY);
    const u = shoreY / 51;                                         // one art pixel of the shore
    sh.fillStyle = '#02040C';
    sh.beginPath(); sh.moveTo(0, shoreY + u);
    const step = 30 * u * 0.5;
    for (let x = 0; x <= w + step; x += step) sh.lineTo(x, shoreY - (3.5 + rand() * 4.5) * u);
    sh.lineTo(w, shoreY + u); sh.closePath(); sh.fill();
    sh.fillStyle = '#010208';
    sh.beginPath();
    for (let x = 20 * u; x < w; x += (3 + rand() * 16) * u * 0.6) {
      const ph = (4 + rand() * 11) * u;
      sh.moveTo(x, shoreY - ph); sh.lineTo(x - ph * 0.3, shoreY + u * 0.5); sh.lineTo(x + ph * 0.3, shoreY + u * 0.5);
    }
    sh.fill();
    s.shore = shore;
    s.px = clamp(Math.round(h * 0.0045), 2, 7);
    // the lights: drawn at a third of the size into a layer of their own (they are soft), laid on the sky, then flipped on the ice
    s.lights = env.makeCanvas(Math.ceil(w / 3), Math.ceil(shoreY / 3));
    s.shooting = 71 * 0.5;                                          // seconds into the 71 s cycle
    return s;
  },

  frame(ctx, s, env) {
    const { w, h, t, agents, audio } = env;
    const dt = env.dt || 0.05;
    const shoreY = s.shoreY;
    ctx.drawImage(s.sky, 0, 0, w, h);
    // stars twinkle (calmer at rest)
    ctx.fillStyle = '#FFFFFF';
    for (const st of s.stars) {
      const tw = 0.15 + 0.85 * (0.5 + 0.5 * Math.sin((t + st.phase) * Math.PI / st.half / (1 + env.rest)));
      for (const [x, y, r, a] of st.pts) { ctx.globalAlpha = tw * a; ctx.fillRect(x, y, r, r); }
    }
    ctx.globalAlpha = 1;
    // a shooting star once a cycle
    s.shooting = (s.shooting + dt) % 71;
    if (s.shooting < 2.7) {
      const k = s.shooting / 2.7, x = w * (0.73 - 0.3 * k), y = shoreY * (0.05 + 0.2 * k);
      ctx.strokeStyle = `rgba(255, 255, 255, ${(0.7 * (1 - k)).toFixed(2)})`; ctx.lineWidth = Math.max(1, h / 600);
      ctx.beginPath(); ctx.moveTo(x, y); ctx.lineTo(x + w * 0.035, y - shoreY * 0.03); ctx.stroke();
    }

    const L = s.lights.getContext('2d');
    L.setTransform(1, 0, 0, 1, 0, 0);
    L.clearRect(0, 0, s.lights.width, s.lights.height);
    L.setTransform(s.lights.width / w, 0, 0, s.lights.height / shoreY, 0, 0);
    const sky = ctx;
    ctx = L;                                                        // ctx is the lights layer until they are laid down
    const live = agents.filter(a => a.state !== 'done');
    const allDone = agents.length > 0 && agents.every(a => a.state === 'done');
    const anyFailed = agents.some(a => a.state === 'failed');
    const towards = (v, target, rate) => v + (target - v) * Math.min(1, dt * rate);
    s.green = towards(s.green, allDone ? 1 : 0, 1 / 1.1 * 3);
    s.red = towards(s.red, anyFailed && !live.some(a => a.state !== 'failed') ? 1 : anyFailed ? 0.45 : 0, 3);
    const lift = 1 + 0.22 * audio.bass + 0.25 * audio.beat;
    const curtainBase = shoreY - (h - shoreY) * 0.15;

    // ambient teal: always on, dimmer under a green or red sky
    const amb = (1 - 0.8 * s.green) * (1 - 0.9 * s.red);
    drawCurtain(ctx, s.ambient, w * 0.5, curtainBase, t, 0, lift, amb * (0.7 + 0.3 * Math.sin(t * Math.PI / (0.7 + 0.3 * 1.6))));
    // the failure: a still rose glow over the sky (failed things never move)
    if (s.red > 0.01) {
      ctx.globalAlpha = s.red * 0.55;
      ctx.drawImage(s.redC.a, w * 0.05, curtainBase - s.redC.hpx, s.redC.wpx, s.redC.hpx);
      ctx.globalAlpha = 1;
    }
    // one curtain per agent that is not done, centred over where the agent stands
    const places = placeAgents(env, live.length);
    const seen = new Set();
    live.forEach((a, i) => {
      seen.add(a.id);
      const needs = a.state === 'needs', failed = a.state === 'failed';
      const col = needs ? AMBER_RGB : failed ? ROSE : a.color;
      const key = `${a.id}/${col.join(',')}/${w}x${h}`;
      let c = s.curtains.get(a.id);
      if (!c || c.key !== key) {
        const cw = Math.round(clamp(w * 0.32, 80, 900)), chh = Math.round(shoreY * (needs ? 0.7 : 0.58));
        c = { key, cur: curtain(env, cw, chh, col, 0.85, needs ? 1.25 : 1, [1.3, 4.1, 7.7, 10.2][i % 4] + hash(a.id) * 5), fade: 0 };
        s.curtains.set(a.id, c);
      }
      c.fade = towards(c.fade, 1, 1 / 0.7 * 3);
      let alpha;
      if (needs) alpha = 0.45 + 0.55 * needsPulse(t, hash(a.id));          // throbs
      else if (failed) alpha = 0.5;                                          // still
      else alpha = 0.6 + 0.4 * (0.5 + 0.5 * Math.sin(t * Math.PI / (0.7 + 0.4 * 1.6) + i * 0.5));
      drawCurtain(ctx, c.cur, places[i], curtainBase - i % 3 * h * 0.01, failed ? 0 : t, i * 0.5, failed ? 1 : lift, alpha * c.fade);
    });
    for (const id of [...s.curtains.keys()]) if (!seen.has(id)) s.curtains.delete(id);
    // the green flood and violet corona when everything is done
    if (s.green > 0.01) {
      drawCurtain(ctx, s.violet, w * 0.47, curtainBase - shoreY * 0.18, t, 0.4, 1, s.green * 0.85);
      drawCurtain(ctx, s.greenA, w * 0.5, curtainBase, t, 1, lift, s.green);
      drawCurtain(ctx, s.greenB, w * 0.55, curtainBase - shoreY * 0.1, t, 3, lift, s.green * 0.9);
      ctx.globalAlpha = s.green;
      ctx.drawImage(s.corona, w * 0.05, curtainBase - shoreY * 0.85, s.corona.width, s.corona.height);
      ctx.globalAlpha = 1;
    }
    // taps: a bright band runs outward both ways through the lights
    for (const tap of env.taps) s.waves.push({ x: tap.x, t0: t });
    s.waves = s.waves.filter(wv => t - wv.t0 < 1.8);
    for (const wv of s.waves) {
      const k = (t - wv.t0) / 1.8, reach = k * w * 0.5;
      for (const dir of [-1, 1]) {
        const x = wv.x + dir * reach, bw = w * 0.03;
        const g = ctx.createLinearGradient(x - bw, 0, x + bw, 0);
        g.addColorStop(0, 'rgba(179, 242, 255, 0)'); g.addColorStop(0.5, `rgba(179, 242, 255, ${(0.5 * (1 - k)).toFixed(3)})`); g.addColorStop(1, 'rgba(179, 242, 255, 0)');
        ctx.fillStyle = g; ctx.fillRect(x - bw, shoreY * 0.08, bw * 2, shoreY * 0.9);
      }
    }
    ctx = sky;
    ctx.drawImage(s.lights, 0, 0, w, shoreY);
    // the ice reflects the lights, flipped about the shore and dim
    ctx.save();
    ctx.translate(0, 2 * shoreY); ctx.scale(1, -1);
    ctx.globalAlpha = 0.3;
    ctx.drawImage(s.lights, 0, 0, w, shoreY);
    ctx.restore();
    const reflH = h - shoreY;
    ctx.drawImage(s.shore, 0, 0, w, h);
    // sheen drifting over the ice
    ctx.fillStyle = 'rgba(180, 220, 255, 0.07)';
    for (let k = 0; k < 6; k++) {
      const period = w / 40, x = ((t / period + k / 6) % 1) * (w + 200) - 100;
      ctx.fillRect(x, shoreY + reflH * (0.15 + k * 0.12), w * (0.03 + k * 0.005), Math.max(1, h / 900));
    }
    // the agents, standing on the ice under their curtains (done ones a moment longer, to show the check)
    s.spots = [];
    live.forEach((a, i) => {
      s.spots.push(drawAgent(ctx, a, places[i], shoreY + Math.min(reflH * 0.45, s.px * 6), s.px, t));
    });
    const done = agents.filter(a => a.state === 'done');
    const dplaces = placeAgents(env, done.length, 0.3);
    done.forEach((a, i) => s.spots.push(drawAgent(ctx, a, dplaces[i], shoreY + Math.min(reflH * 0.8, s.px * 12), Math.max(2, s.px - 1), t)));
    // the idle ones sleep on the near ice, lying down
    (env.idle || []).forEach((a, i) => {
      const q = Math.max(2, s.px * 0.9), x = env.x0 + (env.x1 - env.x0) * ((i + 0.5) / Math.max(3, env.idle.length)), y = Math.min(h - 6 * q, shoreY + Math.min(reflH * 0.8, s.px * 14));
      ctx.save(); ctx.globalAlpha = 0.62; ctx.translate(x, y); ctx.rotate(-Math.PI / 2); drawBot(ctx, a.provider, 0, -4 * q, -4 * q, q); ctx.restore();
      drawZzz(ctx, x - 5 * q, y - 5 * q, 4.4 * q, t, hash(a.id));
      s.spots.push({ id: a.id, x, y, r: Math.max(18, 6 * q) });
    });
    // a little dimmer at rest
    if (env.rest > 0.01) { ctx.fillStyle = `rgba(0, 0, 0, ${(0.25 * env.rest).toFixed(3)})`; ctx.fillRect(0, 0, w, h); }
  },
};

// x positions for n agents, evenly spread, clear of a panel when one shows
function placeAgents(env, n, shift = 0) {
  const { x0, x1 } = env;
  const out = [];
  for (let i = 0; i < n; i++) out.push(x0 + (x1 - x0) * ((i + 0.5 + shift) / Math.max(1, n)) % (x1 - x0 + 1));
  return out;
}
