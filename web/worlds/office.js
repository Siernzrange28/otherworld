// PIXEL OFFICE: an 8-bit office seen from the side, one part of the floor per computer with its name over its window. Every agent
// is a worker at a CRT desk, its shirt in its maker's colour, its skin, hair and cap its own. Working: a two-frame typing loop
// while the monitor scrolls blue code. Needs you: the worker walks to a front desk and stands with a hand up under a pulsing
// amber "!" bubble. Done: a stretch, a green check on the screen and a puff of pixel confetti. Failed: head on the desk and a
// rose X on the monitor, still. One with nothing to do sits back, screen off. A pixel cat strolls by now and then. The windows
// show the real sky over a small city, the clock on the wall the real time, the wall display how many are at work. Music: that
// display is an equaliser, the ceiling lights pulse with the bass and the typing speeds up.
import { needsPulse, hash, rng, clamp, rgba, machinesOf, countOf } from '../engine.js';
import { makerColor, ordered, glide, forget, track, glow, dim, amberRing, sprites, drawSprite } from './kit.js';

const SKIN = ['#F2C79B', '#E3B48B', '#C99A73', '#A9744F', '#8D5A3C', '#FFDBB4'];
const HAIR = ['#3B2A1E', '#1C1C1C', '#6B3E26', '#9A5B35', '#B7B7B7', '#2A1A12'];
const WALL = '#232C48', CARPET = '#2A2F42', PANTS = '#2B3550', SHOE = '#14161C', DESKTOP = '#A2744A', DESKFRONT = '#6E4A2A';
const BEZEL = '#2A2D36', CHAIR = '#3C4458';
// a pixel alphabet for the plaques and the display: five rows, most letters three wide (M, N and W need more)
const FONT = { A: '010101111101101', B: '110101110101110', C: '011100100100011', D: '110101101101110', E: '111100110100111', F: '111100110100100',
  G: '011100101101011', H: '101101111101101', I: '111010010010111', J: '001001001101010', K: '101101110101101', L: '100100100100111',
  M: '1000111011101011000110001', N: '10011101101110011001', O: '010101101101010', P: '110101110100100', Q: '010101101110011', R: '110101110101101',
  S: '011100010001110', T: '111010010010010', U: '101101101101111', V: '101101101101010', W: '1000110001101011101110001', X: '101101010101101',
  Y: '101101010010010', Z: '111001010100111', 0: '111101101101111', 1: '010110010010111', 2: '110001010100111', 3: '110001010001110',
  4: '101101111001001', 5: '111100110001110', 6: '011100111101111', 7: '111001010010010', 8: '111101111101111', 9: '111101111001110',
  '-': '000000111000000', '.': '000000000000010' };
const LENS = [6, 3, 7, 4, 5, 2, 6, 4];

const between = (a, b, k) => a.map((v, i) => v + (b[i] - v) * k);

function pixelText(g, text, x, y, px, color) {
  g.fillStyle = color;
  let cx = x;
  for (const ch of text) {
    const bits = FONT[ch], n = bits ? bits.length / 5 : 2;
    if (bits) for (let i = 0; i < bits.length; i++) if (bits[i] === '1') g.fillRect(cx + (i % n) * px, y + Math.floor(i / n) * px, px, px);
    cx += (n + 1) * px;
  }
}
const pixelWidth = text => [...text].reduce((v, ch) => v + (FONT[ch] ? FONT[ch].length / 5 : 2) + 1, -1);

// a worker at a CRT desk, 36 x 33 sprite pixels
function deskSprite(g, pose, shirt, screen, look, fascia) {
  const r = (x, y, w, h, c) => { g.fillStyle = c; g.fillRect(x, y, w, h); };
  const sh = rgba(shirt), skin = SKIN[look.skin], hair = HAIR[look.hair], cap = rgba(shirt.map(v => v * 0.7));
  r(15, 21, 21, 2, DESKTOP); r(16, 23, 19, 9, DESKFRONT); r(33, 23, 2, 9, '#56391F');
  if (fascia) r(19, 26, 12, 2, rgba(fascia));
  r(17, 5, 16, 14, BEZEL);
  r(18, 6, 14, 11, { off: '#0B0F14', blue: '#081A2E', green: '#06210F', amber: '#3A2606', red: '#3A0A14' }[screen]);
  r(21, 19, 8, 1, BEZEL); r(20, 20, 10, 1, '#1B1D24');
  if (screen === 'red') for (let k = 0; k < 7; k++) { r(21 + k, 8 + k, 1, 1, '#F43F5E'); r(27 - k, 8 + k, 1, 1, '#F43F5E'); }
  if (screen === 'green') for (const [x, y] of [[20, 11], [21, 12], [22, 13], [23, 14], [24, 13], [25, 12], [26, 11], [27, 10], [28, 9]]) r(x, y, 2, 2, '#34D399');
  const head = (hx, hy, eye = true) => {
    r(hx, hy, 7, 7, skin);
    if (look.cap) { r(hx, hy - 1, 7, 3, cap); r(hx + 5, hy + 1, 3, 1, cap); }
    else if (look.cut === 1) { r(hx, hy - 2, 7, 4, hair); r(hx + 1, hy - 3, 4, 1, hair); }
    else if (look.cut === 2) { r(hx, hy - 1, 7, 3, hair); r(hx - 1, hy, 2, 7, hair); }
    else { r(hx, hy - 1, 7, 2, hair); r(hx, hy, 1, 3, hair); }
    if (eye) r(hx + 5, hy + 3, 1, 1, '#1A1A22');
  };
  if (pose === 'type0' || pose === 'type1') {
    r(2, 11, 4, 16, CHAIR); r(5, 13, 8, 10, sh); head(6, 6);
    r(12, pose === 'type0' ? 18 : 19, 6, 2, skin);
    r(6, 23, 7, 7, PANTS); r(6, 30, 8, 3, SHOE); r(3, 27, 10, 1, CHAIR);
  } else if (pose === 'stand') {
    r(5, 11, 8, 10, sh); head(6, 4); r(3, 12, 2, 8, skin); r(13, 5, 2, 7, sh); r(13, 3, 2, 3, skin);
    r(6, 21, 7, 9, PANTS); r(5, 30, 9, 3, SHOE);
  } else if (pose === 'none') {
    r(3, 11, 4, 16, CHAIR); r(4, 26, 9, 2, CHAIR); r(8, 28, 1, 4, CHAIR); r(5, 32, 7, 1, CHAIR);
  } else if (pose === 'stretch') {
    r(5, 12, 8, 10, sh); head(6, 5); r(8, 10, 3, 1, '#7A2A2A');
    r(2, 3, 2, 10, sh); r(2, 2, 2, 2, skin); r(14, 3, 2, 10, sh); r(14, 2, 2, 2, skin);
    r(6, 22, 7, 8, PANTS); r(5, 30, 9, 3, SHOE);
  } else {
    r(2, 15, 4, 12, CHAIR); r(4, 17, 9, 6, sh); head(10, 15, false); r(13, 19, 6, 2, sh);
    r(6, 23, 7, 7, PANTS); r(6, 30, 8, 3, SHOE);
  }
}

export default {
  id: 'office', name: 'Pixel office', accent: [125, 211, 252],

  init(env) {
    const { w, h } = env, strip = env.layout === 'strip';
    const { x0: lo, x1: hi } = env, safeW = hi - lo;
    const floorTop = strip ? h * 0.1 : h * 0.44;
    const floorH = (strip ? h * 0.98 : h * 0.985) - floorTop;
    let S = strip ? h * 0.9 / 33 : 2, cols = 1, rows = 1;
    if (strip) cols = Math.max(12, Math.floor(safeW / (S * 38)));
    else for (let k = 8; k > 0.5; k -= k > 2 ? 1 : 0.1) {
      const c = Math.floor(safeW / (k * 40)), rw = c ? Math.ceil(12 / c) : 99;
      if (c >= 1 && rw * k * 33 * 0.94 <= floorH) { S = k; cols = c; rows = rw; break; }
    }
    const P = strip ? h / 60 * 1.1 : Math.max(2, Math.round(S * 0.8));              // pixel of the room's own art
    const rowH = floorH / rows;
    const cells = [];
    for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) {
      const cx = strip ? lo + (c + 0.5) * (safeW / cols) : lo + (c + 0.5) * (safeW / cols);
      cells.push({ r, c, x: cx, bottom: strip ? h * 0.97 : floorTop + (r + 1) * rowH - rowH * 0.06 });
    }
    const s = { S, P, cols, rows, cells, floorTop, spots: [], pos: new Map(), flash: [], cat: 30, spr: sprites(env) };
    // the room, once: wall, carpet, wall panels, plaques, ceiling lights, posters
    const c = env.makeCanvas(w, h), g = c.getContext('2d');
    g.fillStyle = WALL; g.fillRect(0, 0, w, h);
    const rand = rng(0.0817);
    g.fillStyle = '#232D47';
    for (let i = 0; i < w * floorTop / 900; i++) g.fillRect(rand() * w, P * 3 + rand() * (floorTop - P * 8), Math.max(1, P * 0.5), Math.max(1, P * 0.5));
    g.fillStyle = '#2C3858'; g.fillRect(0, 0, w, Math.max(2, P * 1.4));
    g.fillStyle = CARPET; g.fillRect(0, floorTop, w, h - floorTop);
    g.fillStyle = '#10131C'; g.fillRect(0, floorTop - Math.max(1, P * 0.5), w, Math.max(2, P * 1.1));
    g.fillStyle = '#2F3447';
    for (let y = floorTop + P * 4, k = 0; y < h; y += P * 7, k++) for (let x = (k % 2) * P * 4; x < w; x += P * 16) g.fillRect(x, y, P * 8, Math.max(1, P * 0.5));
    const ms = machinesOf(env), nz = ms.length, zw = w / nz, top = strip ? 0 : env.y0;
    const wall = !strip && floorTop - P * 18 - top >= P * 8;                       // a low screen has no wall for windows and pictures
    s.win = []; s.skyline = [];
    for (let z = 0; z < nz; z++) {
      const mid = (z + 0.5) * zw;
      // a ceiling light, the computer's name, and its window on the world
      g.fillStyle = 'rgba(221, 230, 255, 0.5)'; g.fillRect(mid - P * 10, P * 1.4, P * 20, P * 1.4);
      g.fillStyle = 'rgba(221, 230, 255, 0.12)'; g.fillRect(mid - P * 14, P * 2.8, P * 28, Math.max(1, P * 0.6));
      let label = ms[z].label.toUpperCase();
      // a long name gets smaller letters before it gets cut
      const p = clamp(Math.floor(zw * 0.86 / (pixelWidth(label) + 4)), Math.min(P, 2), P);
      while (label.length > 3 && p * (pixelWidth(label) + 4) > zw * 0.92) label = label.slice(0, -1);
      const pw = p * (pixelWidth(label) + 4), py = strip ? P * 6 : Math.min(top + P, floorTop - P * 9.5), col = rgba(ms[z].color);
      g.fillStyle = '#0B0F14'; g.fillRect(mid - pw / 2, py, pw, P * 8); g.fillStyle = col; g.fillRect(mid - pw / 2, py, pw, Math.max(1, P * 0.5));
      pixelText(g, label, mid - pw / 2 + p * 2, py + P * 4.3 - p * 2.5, p, col);
      if (!wall) continue;
      const W = { x: Math.round(mid - zw * 0.27), y: top + P * 12, w: Math.round(zw * 0.54), h: floorTop - P * 6 - (top + P * 12) };
      s.win.push(W);
      g.fillStyle = '#3A4468'; g.fillRect(W.x - P * 2, W.y - P * 2, W.w + P * 4, W.h + P * 4);
      g.fillStyle = '#4A5680'; g.fillRect(W.x - P * 4, W.y + W.h + P, W.w + P * 8, P * 1.6);
      // the city outside, once: near and far blocks, some windows lit
      const sk = env.makeCanvas(W.w / P, W.h / P), k = sk.getContext('2d'), lit = env.makeCanvas(W.w / P, W.h / P), l = lit.getContext('2d');
      for (const [far, tone, hh] of [[1, 'rgba(52, 66, 110, 0.75)', 0.5], [0, 'rgb(24, 31, 56)', 0.34]]) for (let x = -2; x < sk.width;) {
        const bw = 4 + Math.floor(rand() * 7), bh = Math.round(sk.height * hh * (0.4 + rand() * 0.8));
        k.fillStyle = tone; k.fillRect(x, sk.height - bh, bw, bh);
        if (!far) for (let yy = sk.height - bh + 2; yy < sk.height - 1; yy += 2) for (let xx = x + 1; xx < x + bw - 1; xx += 2) if (rand() < 0.34) { l.fillStyle = rand() < 0.75 ? '#FFE9B8' : '#BFE3FF'; l.fillRect(xx, yy, 1, 1); }
        x += bw + (far ? 0 : Math.floor(rand() * 3));
      }
      s.skyline.push([sk, lit]);
    }
    if (wall) {
      // what hangs between the windows: the clock at the left end, the display in the first gap, posters and plants after that
      const edge = zw * 0.23, my = (s.win[0].y + s.win[0].y + s.win[0].h) / 2, wh = s.win[0].h;
      s.clock = { x: edge * 0.52, y: my, r: Math.min(wh * 0.27, edge * 0.36) };
      const gap = i => (i === nz ? w - edge * 0.52 : i * zw), room = i => (i === nz ? edge * 0.8 : edge * 1.62), at = nz === 1 ? 1 : 1;
      const dw = Math.min(room(at) * 0.92, wh * 1.25), dh = dw * 0.62;
      s.tv = dw >= 46 && dh >= 26 ? { x: gap(at) - dw / 2, y: my - dh / 2, w: dw, h: dh } : null;      // smaller than its words: no display
      if (s.tv) { g.fillStyle = '#0B0F14'; g.fillRect(s.tv.x - P, s.tv.y - P, dw + 2 * P, dh + 2 * P); }
      const poster = (x, y, pw, ph, a, b) => {
        g.fillStyle = '#0B0F14'; g.fillRect(x - P, y - P, pw + 2 * P, ph + 2 * P);
        g.fillStyle = a; g.fillRect(x, y, pw, ph); g.fillStyle = b;
        g.fillRect(x + pw * 0.15, y + ph * 0.2, pw * 0.7, ph * 0.18); g.fillRect(x + pw * 0.15, y + ph * 0.5, pw * 0.4, ph * 0.12); g.fillRect(x + pw * 0.15, y + ph * 0.72, pw * 0.55, ph * 0.1);
      };
      for (let i = at + 1; i <= nz; i++) {
        const ph = wh * 0.5, pw = ph * 0.72, x = gap(i);
        if (i < nz) { poster(x - pw - P * 3, my - ph * 0.62, pw, ph, '#3A4468', '#7DD3FC'); poster(x + P * 3, my - ph * 0.42, pw * 0.9, ph * 0.9, '#2D3F5E', '#F472B6'); }
        else poster(x - pw / 2, my - ph * 0.6, pw, ph, '#2E4A54', '#5EEAD4');
      }
      // a plant in both corners, where it does not reach into the clock, the display or the poster
      const ph = wh * 0.5, right = nz === 1 ? s.tv && [s.tv.x + dw, s.tv.y + dh] : [w - edge * 0.52 + ph * 0.36, my + ph * 0.4];
      const free = [[s.clock.x - s.clock.r, my + s.clock.r], right && [w - right[0], right[1]]].map(q => !q || q[0] >= P * 12 || floorTop - P * 18 >= q[1]);
      for (const x of [free[0] && P * 6, free[1] && w - P * 6]) if (x) {
        const y = floorTop + P * 2;
        g.fillStyle = '#8A5A3C'; g.fillRect(x - P * 3, y - P * 6, P * 6, P * 6); g.fillStyle = '#A8714D'; g.fillRect(x - P * 4, y - P * 7, P * 8, P * 2);
        for (const [dx, dy, ln, c2] of [[0, 0, 12, '#3F9A6A'], [-2, 1, 9, '#2F7F57'], [2, 1, 9, '#4FB47E'], [-4, 3, 6, '#3F9A6A'], [4, 3, 6, '#2F7F57']]) { g.fillStyle = c2; g.fillRect(x + dx * P - P, y - (7 + ln) * P + dy * P, P * 2, ln * P - dy * P); g.fillRect(x + dx * 1.5 * P - P, y - (7 + ln) * P + dy * P, P * 2, P * 2); }
      }
    }
    s.bg = c;
    return s;
  },

  frame(ctx, s, env) {
    const { w, h, t, audio, agents } = env, S = s.S, dt = env.dt || 0.05, strip = env.layout === 'strip';
    const P = s.P, nz = machinesOf(env).length, zw = w / nz, floorTop = s.floorTop;
    ctx.drawImage(s.bg, 0, 0, w, h);
    const tr = track(s, env);
    if (s.win.length) {
      // the real sky behind the city, a cloud or two, and its light on the carpet
      const d = clamp(env.sun.day), gl = env.sun.glow, dark = 1 - d;
      const top = between(between([9, 14, 42], [74, 150, 226], d), [92, 74, 150], gl * 0.55), bot = between(between([30, 42, 84], [198, 230, 250], d), [255, 158, 104], gl * 0.8);
      s.win.forEach((W, i) => {
        const g = ctx.createLinearGradient(0, W.y, 0, W.y + W.h); g.addColorStop(0, rgba(top)); g.addColorStop(1, rgba(bot));
        ctx.fillStyle = g; ctx.fillRect(W.x, W.y, W.w, W.h);
        if (dark > 0.3) { ctx.fillStyle = `rgba(255, 255, 255, ${(0.75 * dark).toFixed(2)})`; for (let k = 0; k < 14; k++) if (Math.sin(t * (0.6 + hash('w' + k)) + k) > -0.75) ctx.fillRect(W.x + hash(`${i}s${k}`) * (W.w - P), W.y + hash(`${i}t${k}`) * W.h * 0.55, P * 0.6, P * 0.6); }
        ctx.save(); ctx.beginPath(); ctx.rect(W.x, W.y, W.w, W.h); ctx.clip();
        ctx.fillStyle = `rgba(255, 255, 255, ${(0.1 + 0.5 * d).toFixed(2)})`;
        for (let k = 0; k < 2; k++) {
          const cw = P * (16 + k * 8), x = W.x + ((hash(`${i}c${k}`) * 900 + t * P * (0.5 + k * 0.35)) % (W.w + cw * 2)) - cw, y = W.y + W.h * (0.12 + k * 0.17);
          ctx.fillRect(x, y, cw, P * 2); ctx.fillRect(x + P * 3, y - P * 2, cw * 0.5, P * 2);
        }
        ctx.restore();
        drawSprite(ctx, s.skyline[i][0], W.x, W.y, W.w, W.h);
        ctx.globalAlpha = clamp(dark * 1.2 + gl * 0.5); drawSprite(ctx, s.skyline[i][1], W.x, W.y, W.w, W.h); ctx.globalAlpha = 1;
        ctx.fillStyle = '#3A4468'; const panes = Math.max(2, Math.round(W.w / W.h * 1.4));
        for (let k = 1; k < panes; k++) ctx.fillRect(W.x + W.w * k / panes - P * 0.5, W.y, P, W.h);
        ctx.fillRect(W.x, W.y + W.h * 0.3, W.w, P * 0.8);
        // daylight falls in
        const shine = 0.13 * d + 0.12 * gl;
        if (shine > 0.02) {
          const lg = ctx.createLinearGradient(0, floorTop, 0, floorTop + (h - floorTop) * 0.8); lg.addColorStop(0, rgba(between([255, 250, 236], [255, 176, 130], gl), shine)); lg.addColorStop(1, rgba([255, 240, 220], 0));
          ctx.fillStyle = lg; ctx.beginPath(); ctx.moveTo(W.x, floorTop); ctx.lineTo(W.x + W.w, floorTop); ctx.lineTo(W.x + W.w * 1.14, h); ctx.lineTo(W.x + W.w * 0.06, h); ctx.fill();
        }
      });
      if (d > 0.02) { ctx.fillStyle = `rgba(190, 205, 240, ${(0.1 * d).toFixed(3)})`; ctx.fillRect(0, 0, w, h); }
      // the wall clock, the real time. A low screen has no wall for it
      const { x: cx, y: cy, r: cr } = s.clock, ck = env.clock;
      if (cr > P * 2) {
        ctx.fillStyle = '#0B0F14'; ctx.beginPath(); ctx.arc(cx, cy, cr + P, 0, 6.2832); ctx.fill();
        ctx.fillStyle = '#DDE6FF'; ctx.beginPath(); ctx.arc(cx, cy, cr, 0, 6.2832); ctx.fill();
        ctx.fillStyle = '#1A2236';
        for (let i = 0; i < 12; i++) { const a = i / 12 * 6.2832; ctx.fillRect(cx + Math.sin(a) * cr * 0.82 - P * 0.4, cy - Math.cos(a) * cr * 0.82 - P * 0.4, P * 0.8, P * 0.8); }
        ctx.strokeStyle = '#1A2236'; ctx.lineCap = 'square';
        const hand = (a, len, lw) => { ctx.lineWidth = lw; ctx.beginPath(); ctx.moveTo(cx, cy); ctx.lineTo(cx + Math.sin(a) * cr * len, cy - Math.cos(a) * cr * len); ctx.stroke(); };
        hand(((ck.h % 12) + ck.m / 60) / 12 * 6.2832, 0.5, P * 0.9); hand((ck.m + ck.s / 60) / 60 * 6.2832, 0.78, P * 0.6);
        ctx.strokeStyle = '#F43F5E'; hand(ck.s / 60 * 6.2832, 0.82, P * 0.3);
      }
      // the display: an equaliser with music, else how many are at work. A small wall has none
      if (s.tv) {
        const { x: ex, y: ey, w: ew, h: eh } = s.tv, bw = ew / 16;
        ctx.fillStyle = '#05080D'; ctx.fillRect(ex, ey, ew, eh);
        if (audio.level > 0.02) for (let i = 0; i < 16; i++) {
          const n = Math.round(clamp(audio.bands[i] * 1.5 + 0.03) * 10), ch = eh / 11;
          for (let j = 0; j < n; j++) { ctx.fillStyle = j > 7 ? '#F472B6' : j > 4 ? '#A78BFA' : '#7DD3FC'; ctx.fillRect(ex + i * bw + bw * 0.15, ey + eh - (j + 1) * ch, bw * 0.7, ch * 0.75); }
        } else {
          const n = state => countOf(env, state);
          const rows = [[n('needs'), n('needs') === 1 ? 'NEEDS YOU' : 'NEED YOU', '#FFB020'], [n('failed'), 'FAILED', '#FB7185'], [n('working'), 'WORKING', '#7DD3FC'], [n('done'), 'DONE', '#34D399']].filter(r => r[0]).slice(0, 3);
          if (!rows.length) rows.push(['', 'ALL QUIET', '#7DD3FC']);
          const px = Math.max(1, Math.floor(Math.min(ew / 48, eh / 26))), wide = Math.max(...rows.map(r => pixelWidth(`${r[0]} ${r[1]}`.trim())));
          rows.forEach(([c, text, col], i) => pixelText(ctx, `${c} ${text}`.trim(), Math.round(ex + (ew - px * wide) / 2), Math.round(ey + eh / 2 + (i - rows.length / 2) * px * 7.5 + px * 1.2), px, col));
        }
      }
    }
    // the ceiling lights pulse with the bass
    const lit = 0.04 + 0.22 * audio.bass + 0.2 * audio.beat;
    for (let z = 0; z < nz; z++) {
      glow(ctx, z * zw + zw / 2, P * 2, zw * 0.55, [221, 230, 255], lit * 0.55);
      ctx.fillStyle = `rgba(221, 230, 255, ${0.15 + lit})`; ctx.fillRect(z * zw + zw / 2 - P * 10, P * 1.4, P * 20, P * 1.4);
    }
    for (const q of env.taps) s.flash.push({ z: clamp(Math.floor(q.x / zw), 0, nz - 1), t0: t });
    s.flash = s.flash.filter(f => t - f.t0 < 0.5);
    for (const f of s.flash) { const k = (t - f.t0) / 0.5; ctx.fillStyle = `rgba(221, 230, 255, ${0.2 * (k < 0.5 ? 1 - k * 2 : (k - 0.5) * 1.2)})`; ctx.fillRect(f.z * zw, 0, zw, s.floorTop); }

    // who sits where: the waiting ones come to the front row, the rest fill from the back
    const list = ordered(agents, 12);
    // (in their computer's part of the floor, as near as there is a desk)
    const place = new Map(), taken = new Set();
    for (const a of list) {
      const cx = clamp((a.mi + 0.5) * zw, s.cells[0].x, s.cells[s.cells.length - 1].x), front = a.state === 'needs';
      let best = null, bd = 1e9;
      for (const c of s.cells) if (!taken.has(c)) {
        const off = Math.max(0, Math.abs(c.x - cx) - zw * 0.42), d = off * 3 + (front ? s.rows - 1 - c.r : c.r) * w * 0.12 + Math.abs(c.x - cx) * 0.3;
        if (d < bd) { bd = d; best = c; }
      }
      place.set(a.id, best || s.cells[0]); taken.add(best);
    }
    // the ones with nothing to do sit at the desks that are left
    for (const a of env.idle || []) {
      const c = s.cells.find(q => !taken.has(q)); if (!c) break;
      place.set(a.id, c); taken.add(c);
    }
    const mine = new Set(list.map(a => place.get(a.id)));
    // empty desks, dim, then the workers, back row first
    const dw = 36 * S, dh = 33 * S;
    const pos = new Map();
    for (const a of list) {
      const cell = place.get(a.id), failed = a.state === 'failed';
      pos.set(a.id, glide(s.pos, a.id, cell.x, cell.bottom, dt, failed, 2.6));
    }
    forget(s.pos, agents);
    const draws = [];
    for (const cell of s.cells) if (!mine.has(cell)) draws.push({ y: cell.bottom, x: cell.x, empty: true, idle: (env.idle || []).find(a => place.get(a.id) === cell) });
    for (const a of list) { const p = pos.get(a.id); draws.push({ y: p.y, x: p.x, a }); }
    draws.sort((p, q) => p.y - q.y);
    s.spots = [];
    const look = (a) => { const sd = hash(a.id); return { skin: Math.floor(sd * 6), hair: Math.floor(hash('h' + a.id) * 6), cut: Math.floor(hash('c' + a.id) * 3), cap: hash('p' + a.id) > 0.7 }; };
    for (const d of draws) {
      const x0 = d.x - dw * 0.4, y0 = d.y - dh;
      // a soft shadow on the carpet
      ctx.fillStyle = 'rgba(0, 0, 0, 0.28)'; ctx.beginPath(); ctx.ellipse(d.x + dw * 0.05, d.y - S, dw * 0.46, S * 1.8, 0, 0, 6.2832); ctx.fill();
      if (d.empty) {
        const a = d.idle, lk = a && look(a), sh = a && makerColor(a);
        const img = a ? s.spr(`idle|${sh}|${lk.skin}${lk.hair}${lk.cut}${lk.cap}`, 36, 33, g => deskSprite(g, 'type0', sh, 'off', lk, null))
          : s.spr('empty', 36, 33, g => deskSprite(g, 'none', [43, 53, 80], 'off', { skin: 0, hair: 0, cut: 0, cap: false }, null));
        ctx.globalAlpha = a ? 0.7 : 0.5; drawSprite(ctx, img, x0, y0, dw, dh); ctx.globalAlpha = 1;
        if (a) s.spots.push({ id: a.id, x: d.x, y: d.y - dh * 0.5, r: Math.max(20, 15 * S) });
        continue;
      }
      const a = d.a, r = tr.get(a.id), seed = hash(a.id), sh = makerColor(a), lk = look(a);
      const mk = (pose, screen, fascia) => s.spr(`${pose}|${sh}|${screen}|${lk.skin}${lk.hair}${lk.cut}${lk.cap}|${fascia || ''}`, 36, 33, g => deskSprite(g, pose, sh, screen, lk, fascia));
      let img, bob = 0;
      if (a.state === 'working') {
        const per = 0.36 - 0.14 * clamp(audio.level * 1.6);
        img = mk(Math.floor((t + seed * 3) / per) % 2 ? 'type1' : 'type0', 'blue');
      } else if (a.state === 'needs') { img = mk('stand', 'amber', a.color); bob = Math.sin(t * 9 + seed * 6) * S * 0.25; }
      else if (a.state === 'done') img = mk('stretch', 'green');
      else img = mk('slump', 'red');
      const y1 = y0 + bob;
      drawSprite(ctx, img, x0, y1, dw, dh);
      if (a.state === 'working') {
        glow(ctx, x0 + 20 * S, y1 + 11 * S, 20 * S, [96, 190, 255], 0.13);
        // the monitor scrolls cyan code lines (screen px 18..31, 6..16)
        ctx.save(); ctx.beginPath(); ctx.rect(x0 + 18 * S, y1 + 6 * S, 14 * S, 11 * S); ctx.clip();
        const off = ((t * (5 + 6 * audio.level) + seed * 8) % 16);
        ctx.fillStyle = 'rgba(125, 211, 252, 0.9)';
        for (let k = 0; k < 9; k++) {
          const ly = ((k * 2 - off) % 16 + 16) % 16;
          if (ly < 10.5) ctx.fillRect(x0 + (19 + (k % 3 === 1 ? 2 : 0)) * S, y1 + (6 + ly + 0.5) * S, LENS[k % 8] * S, S);
        }
        ctx.restore();
      } else if (a.state === 'needs') {
        const p = needsPulse(t, seed);
        ctx.fillStyle = `rgba(255, 176, 32, ${0.45 + 0.55 * p})`;
        ctx.fillRect(x0 + 24 * S, y1 + 7 * S, 2 * S, 6 * S); ctx.fillRect(x0 + 24 * S, y1 + 14 * S, 2 * S, 2 * S);
        glow(ctx, x0 + 25 * S, y1 + 11 * S, 14 * S, [255, 176, 32], 0.1 + 0.2 * p);
        // the bubble over the worker's raised hand
        const bx = x0 + 6 * S, by = y1 - 8 * S, bs = S * 1.15;
        ctx.fillStyle = '#0B0F14'; ctx.fillRect(bx - bs, by - bs, 12 * bs, 10 * bs); ctx.fillRect(bx - 2 * bs, by, 14 * bs, 8 * bs);
        ctx.fillStyle = `rgba(255, 176, 32, ${0.85 + 0.15 * p})`; ctx.fillRect(bx, by, 10 * bs, 8 * bs);
        ctx.fillStyle = '#0B0F14'; ctx.fillRect(bx + 4 * bs, by + bs, 2 * bs, 4 * bs); ctx.fillRect(bx + 4 * bs, by + 6 * bs, 2 * bs, bs);
        ctx.fillStyle = `rgba(255, 176, 32, ${0.85 + 0.15 * p})`; ctx.fillRect(bx + 4 * bs, by + 8 * bs, 2 * bs, 2 * bs);
        amberRing(ctx, x0 + 1 * S, y1 + 1 * S, 17 * S, 32 * S, 2 * S, p, Math.max(1.5, S * 0.5));
      } else if (a.state === 'done' && !r.first && r.age < 1.5) {
        // a puff of pixel confetti
        const cols = [sh, [255, 224, 102], [52, 211, 153], [244, 114, 182]];
        for (let k = 0; k < 18; k++) {
          const ang = hash(a.id + k) * 6.2832, v = (10 + hash('v' + k + a.id) * 24) * S, u = r.age;
          const px = x0 + 9 * S + Math.cos(ang) * v * u, py = y1 + 4 * S + Math.sin(ang) * v * u * 0.7 + 30 * S * u * u;
          ctx.fillStyle = rgba(cols[k % 4], 1 - u / 1.5); ctx.fillRect(px, py, S * 1.4, S * 1.4);
        }
      }
      s.spots.push({ id: a.id, x: d.x, y: d.y - dh * 0.5, r: Math.max(20, 15 * S) });
    }
    // the cat strolls along the front of the floor every 80 s
    s.cat = (s.cat + dt) % 80;
    if (s.cat < 32 && !strip) {
      const u = s.cat / 32, cs = Math.max(2, Math.round(S * 0.9)), x = -20 * cs + u * (w + 40 * cs), y = h - cs * 11 - (Math.abs(Math.sin(t * 5)) * cs * 0.4);
      const cat = s.spr('cat', 16, 10, g => {
        const f = (x, y, ww, hh, c) => { g.fillStyle = c; g.fillRect(x, y, ww, hh); };
        f(3, 3, 9, 4, '#B8703C'); f(11, 1, 4, 4, '#B8703C'); f(11, 0, 1, 1, '#B8703C'); f(14, 0, 1, 1, '#B8703C'); f(13, 2, 1, 1, '#10100A');
        f(3, 7, 2, 3, '#B8703C'); f(9, 7, 2, 3, '#B8703C'); f(0, 2, 3, 1, '#B8703C'); f(0, 1, 1, 2, '#B8703C');
      });
      drawSprite(ctx, cat, x, y, 16 * cs, 10 * cs);
    }
    dim(ctx, env);
  },
};
