// THE BOARD: everything about every agent, big enough to read across a room. A header with a count per state and one card per
// agent: the bot of its maker, its name, what it is doing and on which computer, a hairline of progress along the bottom.
// Working bobs and walks with a running clock; needs is a solid amber card with dark text, a beckoning bot and a pulsing
// border; done jumps once, shows a green check and dims after two minutes; failed is rose and still. On a strip the header
// sits on the left and the cards in a row. Nobody here: four sleeping bots. Music lifts the edge and a spectrum along the
// bottom; a tap sends a ring through the cards.
import { AMBER, needsPulse, hash, clamp, rgba, drawBot, drawBadge, drawZzz, machinesOf, countOf } from '../engine.js';
import { SANS, makerColor, roundRect, fit } from './kit.js';

const CYAN = [34, 211, 238], WORK = [56, 189, 248], INK = '#1A1205', GREY = [100, 116, 139];

function geometry(env, n) {
  const { w, h } = env;
  if (env.layout === 'strip') {
    const k = h / 30, hdr = Math.round(70 * k), gap = 6, x0 = 8 + hdr;
    const cw = clamp((w - x0 - 10) / Math.max(1, n) - gap, 108, 270), ch = h - 8;
    const cards = [];
    for (let i = 0; i < n; i++) {
      const x = x0 + i * (cw + gap);
      if (x + cw > w - 6) break;
      cards.push({ x, y: 4, w: cw, h: ch, i });
    }
    return { header: { x: 8, y: 0, w: hdr, h }, cards, compact: true };
  }
  const sx0 = env.x0, sx1 = env.x1, low = h < 560;                    // a low screen has no room for the header (the bar counts too)
  const hh = low ? 0 : clamp(h * 0.07, 44, 84), hy = w < h * 1.7 ? env.y0 : h * 0.04;
  const top = low ? env.y0 : Math.max(env.y0, hy + hh) + h * 0.03, bot = h * (low ? 0.97 : 0.95), gap = Math.max(5, h * 0.012);
  // as many columns as make the cards biggest
  let cols = 1, rows = Math.max(1, n), cw = 0, ch = 0;
  for (let c = 1; c <= 4; c++) {
    const r = Math.max(1, Math.ceil(n / c)), W = Math.min((sx1 - sx0 - gap * (c - 1)) / c, c === 1 ? h * 1.0 : Math.max(h * 0.8, 440)), H = Math.min((bot - top - gap * (r - 1)) / r, Math.max(h * 0.16, 150), W * 0.3);
    if (W * H > cw * ch * 1.04) { cols = c; rows = r; cw = W; ch = H; }
  }
  const blockW = cols * cw + (cols - 1) * gap, blockH = rows * ch + (rows - 1) * gap;
  const bx = (sx0 + sx1) / 2 - blockW / 2, by = top + Math.max(0, (bot - top - blockH) * 0.3);
  const cards = [];
  for (let i = 0; i < n; i++) {
    const col = Math.floor(i / rows), row = i % rows;
    cards.push({ x: bx + col * (cw + gap), y: by + row * (ch + gap), w: cw, h: ch, i });
  }
  return { header: { x: sx0, y: hy, w: sx1 - sx0, h: hh }, cards, compact: false, low, sx0, sx1 };
}

function clock(age) {
  const s = Math.max(0, Math.floor(age));
  if (s >= 3600) return `${Math.floor(s / 3600)}:${String(Math.floor(s / 60) % 60).padStart(2, '0')}h`;
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

export default {
  id: 'agents', name: 'The board', names: true, accent: [34, 211, 238],

  init(env) {
    const { w, h } = env;
    const back = env.makeCanvas(w, h), g = back.getContext('2d');
    const gr = g.createLinearGradient(0, 0, 0, h);
    gr.addColorStop(0, '#0B0F1A'); gr.addColorStop(1, '#05070D');
    g.fillStyle = gr; g.fillRect(0, 0, w, h);
    // a faint dot grid so a big screen is not a flat slab
    if (env.layout !== 'strip') {
      g.fillStyle = 'rgba(148, 163, 184, 0.06)';
      const step = Math.max(24, h / 30);
      for (let y = step; y < h; y += step) for (let x = step; x < w; x += step) g.fillRect(x, y, 1.5, 1.5);
    }
    // the cyan edge along the top and a faint one below
    const top = g.createLinearGradient(0, 0, w, 0);
    top.addColorStop(0, 'rgba(34,211,238,0)'); top.addColorStop(0.1, 'rgba(34,211,238,0.85)');
    top.addColorStop(0.9, 'rgba(34,211,238,0.85)'); top.addColorStop(1, 'rgba(34,211,238,0)');
    g.fillStyle = top; g.fillRect(0, 0, w, Math.max(1.5, h / 360));
    const bot = g.createLinearGradient(0, 0, w, 0);
    bot.addColorStop(0, 'rgba(34,211,238,0)'); bot.addColorStop(0.5, 'rgba(34,211,238,0.35)'); bot.addColorStop(1, 'rgba(34,211,238,0)');
    g.fillStyle = bot; g.fillRect(0, h - Math.max(1.5, h / 360), w, Math.max(1.5, h / 360));
    return { back, spots: [], rings: [], born: new Map() };
  },

  frame(ctx, s, env) {
    const { w, h, t, agents, audio } = env;
    const now = Date.now() / 1000;
    ctx.drawImage(s.back, 0, 0, w, h);
    const strip = env.layout === 'strip';
    // music: the cyan edge brightens with the bass, the lanes' floor carries the spectrum
    if (audio.bass > 0.02) {
      ctx.fillStyle = `rgba(34, 211, 238, ${(0.25 * audio.bass + 0.35 * audio.beat).toFixed(3)})`;
      ctx.fillRect(w * 0.1, 0, w * 0.8, Math.max(2, h / 300));
    }
    if (audio.level > 0.02) {
      const bw = w / 16;
      for (let i = 0; i < 16; i++) {
        const v = audio.bands[i] || 0, bh = v * h * (strip ? 0.5 : 0.05);
        ctx.fillStyle = `rgba(34, 211, 238, ${(0.1 + 0.28 * v).toFixed(3)})`;
        ctx.fillRect(i * bw + bw * 0.4, h - bh, bw * 0.2, bh);
      }
    }
    const list = agents.slice(0, 12);
    const geo = geometry(env, list.length);
    // on a phone the card of somebody who waits is where the header would be
    if (!geo.low && !(env.layout === 'tall' && countOf(env, 'needs'))) drawHeader(ctx, env, geo, list, t);
    s.spots = [];
    if (!list.length) s.spots = drawEmpty(ctx, env, geo, t);
    else if (!geo.low && (env.idle || []).length) {                    // who is at rest, in one quiet line
      const f = clamp(h * 0.019, 10, 22);
      ctx.font = `500 ${f}px ${SANS}`; ctx.textAlign = 'center'; ctx.textBaseline = 'middle'; ctx.fillStyle = 'rgba(160, 174, 200, 0.75)';
      ctx.fillText(fit(ctx, 'At rest: ' + env.idle.map(a => a.name || a.provider).join(', '), w * 0.9), w / 2, h * 0.976); ctx.textAlign = 'left';
    }
    geo.cards.forEach(c => {
      const a = list[c.i];
      const spot = drawCard(ctx, env, s, a, c, geo.compact, t, now);
      s.spots.push(spot);
    });
    // a tap sends a ring through the lanes
    for (const tp of env.taps) s.rings.push({ x: tp.x, y: tp.y, t0: t });
    s.rings = s.rings.filter(r => t - r.t0 < 0.8);
    for (const r of s.rings) {
      const k = (t - r.t0) / 0.8;
      ctx.strokeStyle = `rgba(34, 211, 238, ${(0.6 * (1 - k)).toFixed(3)})`;
      ctx.lineWidth = Math.max(1.5, h / 400);
      ctx.beginPath(); ctx.arc(r.x, r.y, 8 + k * Math.min(w, h) * 0.18, 0, Math.PI * 2); ctx.stroke();
    }
    if (env.rest > 0.01) { ctx.fillStyle = `rgba(0, 0, 0, ${(0.3 * env.rest).toFixed(3)})`; ctx.fillRect(0, 0, w, h); }
  },
};

function drawHeader(ctx, env, geo, list, t) {
  const H = geo.header, strip = geo.compact;
  const c = Object.fromEntries(['working', 'needs', 'done', 'failed'].map(k => [k, countOf(env, k)]));
  const pips = [['working', WORK, 'working'], ['needs', AMBER, 'needs you'], ['done', [52, 211, 153], 'done'], ['failed', [251, 113, 133], 'failed']];
  ctx.textBaseline = 'middle';
  if (strip) {
    const fs = Math.max(10, H.h * 0.26);
    ctx.font = `700 ${fs}px ${SANS}`;
    pips.forEach(([k, col], i) => {
      const x = H.x + (i % 2) * (H.w / 2) + fs * 0.7, y = H.h * (i < 2 ? 0.3 : 0.72);
      const on = c[k] > 0;
      ctx.fillStyle = on ? rgba(typeof col === 'string' ? [255, 176, 32] : col) : rgba(GREY, 0.6);
      if (k === 'needs' && on) {
        ctx.strokeStyle = AMBER; ctx.lineWidth = 1.5;
        ctx.globalAlpha = 0.4 + 0.6 * needsPulse(t);
        ctx.beginPath(); ctx.arc(x, y, fs * 0.42, 0, Math.PI * 2); ctx.stroke();
        ctx.globalAlpha = 1;
      }
      ctx.beginPath(); ctx.arc(x, y, fs * 0.24, 0, Math.PI * 2); ctx.fill();
      ctx.fillStyle = on ? '#F8FAFC' : rgba(GREY);
      ctx.textAlign = 'left'; ctx.fillText(String(c[k]), x + fs * 0.6, y);
    });
    ctx.fillStyle = 'rgba(34, 211, 238, 0.3)'; ctx.fillRect(H.x + H.w + 1, 6, 1, H.h - 12);
    return;
  }
  const big = H.h * 0.5;
  ctx.font = `800 ${big}px ${SANS}`;
  ctx.textAlign = 'left';
  ctx.fillStyle = '#E5E7EB';
  ctx.save();
  if ('letterSpacing' in ctx) ctx.letterSpacing = `${(big * 0.12).toFixed(1)}px`;
  ctx.fillText('AGENTS', H.x, H.y + H.h * 0.46);
  ctx.restore();
  ctx.font = `500 ${H.h * 0.26}px ${SANS}`;
  ctx.fillStyle = 'rgba(148, 163, 184, 0.9)';
  ctx.fillText(list.length ? `${list.length} on the board` : 'nobody on the board', H.x + 2, H.y + H.h * 0.88);
  // the four counts, right aligned
  const fs = H.h * 0.4;
  let x = H.x + H.w;
  ctx.textAlign = 'right';
  for (let i = pips.length - 1; i >= 0; i--) {
    const [k, col, label] = pips[i], on = c[k] > 0, rgb = typeof col === 'string' ? [255, 176, 32] : col;
    ctx.font = `800 ${fs}px ${SANS}`;
    ctx.fillStyle = on ? '#F8FAFC' : rgba(GREY);
    ctx.fillText(String(c[k]), x, H.y + H.h * 0.42);
    const nw = ctx.measureText(String(c[k])).width;
    ctx.font = `600 ${fs * 0.42}px ${SANS}`;
    ctx.fillStyle = on ? rgba(rgb) : rgba(GREY, 0.8);
    const lw = ctx.measureText(label).width;
    ctx.fillText(label, x, H.y + H.h * 0.88);
    const colw = Math.max(nw, lw);
    // the pip dot to the left of the count
    const dx = x - colw - fs * 0.45, dy = H.y + H.h * 0.42;
    if (k === 'needs' && on) {
      ctx.strokeStyle = AMBER; ctx.lineWidth = 2; ctx.globalAlpha = 0.3 + 0.7 * needsPulse(t);
      ctx.beginPath(); ctx.arc(dx, dy, fs * 0.36, 0, Math.PI * 2); ctx.stroke(); ctx.globalAlpha = 1;
    }
    ctx.fillStyle = on ? rgba(rgb) : rgba(GREY, 0.5);
    ctx.beginPath(); ctx.arc(dx, dy, fs * 0.2, 0, Math.PI * 2); ctx.fill();
    x = dx - fs * 0.9;
  }
  ctx.fillStyle = 'rgba(34, 211, 238, 0.3)';
  ctx.fillRect(H.x, H.y + H.h + H.h * 0.14, H.w, 1);
}

// nobody at work: the idle ones asleep with their names, or four sleepers when there is nobody at all. Returns their spots.
function drawEmpty(ctx, env, geo, t) {
  const { w, h } = env, strip = geo.compact, rest = (env.idle || []).slice(0, 6), who = rest.length ? rest : ['claude', 'codex', 'gemini', 'muse'].map(p => ({ provider: p }));
  const span = strip ? 110 : Math.min((w * 0.9) / who.length, clamp(h * 0.24, 110, 330)), px = strip ? 2.5 : clamp(Math.min(h * 0.011, span / 19), 3, 12);
  const cy = h * (strip ? 0.5 : 0.52), x0 = strip ? geo.header.w + 24 + 150 : w / 2 - span * (who.length - 1) / 2, spots = [];
  ctx.textBaseline = 'middle'; ctx.textAlign = strip ? 'left' : 'center'; ctx.fillStyle = 'rgba(217, 224, 242, 0.9)';
  ctx.font = `700 ${strip ? 13 : clamp(h * 0.034, 18, 44)}px ${SANS}`;
  ctx.fillText(rest.length ? 'All quiet' : 'Nobody here yet', strip ? geo.header.w + 20 : w / 2, strip ? cy : cy - px * 13);
  who.forEach((a, i) => {
    const x = x0 + i * span, y = cy + (strip ? 0 : px * 2) + Math.sin(t * 1.1 + i * 1.7) * px * 0.12, seed = hash(a.id || a.provider);
    ctx.globalAlpha = 0.6; drawBot(ctx, a.provider, 0, x - 4 * px, y - 4 * px, px, makerColor(a).map(v => v * 0.55)); ctx.globalAlpha = 1;
    drawZzz(ctx, x + 4.4 * px, y - 2 * px, px * 3.4, t, seed);
    if (!a.id) return;
    if (!strip) {
      const f = clamp(span * 0.085, 11, 22), ms = machinesOf(env);
      ctx.textAlign = 'center'; ctx.textBaseline = 'middle'; ctx.font = `600 ${f}px ${SANS}`; ctx.fillStyle = 'rgba(217, 224, 242, 0.72)';
      ctx.fillText(fit(ctx, a.name || '', span * 0.92), x, y + px * 7.4);
      ctx.font = `400 ${f * 0.82}px ${SANS}`; ctx.fillStyle = rgba(a.color, 0.6); ctx.fillText(fit(ctx, ms[a.mi].label, span * 0.92), x, y + px * 7.4 + f * 1.35);
    }
    spots.push({ id: a.id, x, y, r: Math.max(20, px * 6) });
  });
  ctx.textAlign = 'left';
  return spots;
}

function drawCard(ctx, env, s, a, c, compact, t, now) {
  const { x, y, w: cw, h: ch } = c;
  const seed = hash(a.id), st = a.state;
  const age = now - (a.since || now);
  const needs = st === 'needs', failed = st === 'failed', done = st === 'done', working = st === 'working';
  const dim = done && age > 120 ? 0.55 : 1;
  const pad = ch * 0.12, R = Math.min(ch * 0.16, 10);
  const pulse = needs ? needsPulse(t, seed) : 0;
  ctx.save();
  ctx.globalAlpha = dim;
  // the card
  roundRect(ctx, x, y, cw, ch, R);
  ctx.fillStyle = needs ? AMBER : failed ? 'rgba(251, 113, 133, 0.12)' : 'rgba(255, 255, 255, 0.07)';
  ctx.fill();
  if (needs) {
    const o = ch * 0.035;
    roundRect(ctx, x - o, y - o, cw + o * 2, ch + o * 2, R + o);
    ctx.strokeStyle = `rgba(255, 176, 32, ${(0.25 + 0.75 * pulse).toFixed(3)})`;
    ctx.lineWidth = Math.max(1.5, ch * 0.03); ctx.stroke();
  } else {
    roundRect(ctx, x, y, cw, ch, R);
    ctx.strokeStyle = failed ? 'rgba(251, 113, 133, 0.9)' : done ? 'rgba(52, 211, 153, 0.5)' : 'rgba(255, 255, 255, 0.16)';
    ctx.lineWidth = Math.max(1, ch * 0.012); ctx.stroke();
  }
  // the bot
  const px = Math.max(2, Math.round(ch * 0.5 / 8 * (compact ? 1.05 : 1)));
  const bw = 8 * px, bx = x + pad * 1.3, by = y + (ch - bw) / 2 - ch * 0.04;
  let frame = 0, rot = 0, dy = 0;
  if (working) {
    frame = Math.floor(t / 0.28 + seed * 7) % 2;
    rot = Math.sin(t * Math.PI * 2 / 1.12 + seed * 5) * 0.09;
    dy = Math.sin(t * Math.PI * 2 / 1.0 + seed * 9) * px * 0.45;
  } else if (needs) {
    frame = Math.floor(t / 0.35 + seed) % 2;
    rot = Math.sin(t * Math.PI * 2 / 0.7) * 0.14;
  } else if (done) {
    frame = 1;
    if (age >= 0 && age < 1) dy = -Math.abs(Math.sin(age * Math.PI)) * px * 3;
  }
  ctx.save();
  ctx.translate(bx + bw / 2, by + bw / 2 + dy); ctx.rotate(rot);
  drawBot(ctx, a.provider, frame, -bw / 2, -bw / 2, px, failed ? [251, 113, 133] : needs ? [255, 249, 236] : null);
  ctx.restore();
  // the text
  const tx = bx + bw + pad * 1.3, right = x + cw - pad;
  const nameF = compact ? Math.max(11, ch * 0.3) : ch * 0.21, lineF = compact ? Math.max(10, ch * 0.24) : ch * 0.145;
  const reserve = working ? (compact ? 34 : ch * 0.65) : ch * 0.42;
  const mc = a.color, dr = nameF * 0.2;
  ctx.textBaseline = 'middle'; ctx.textAlign = 'left';
  ctx.fillStyle = needs ? 'rgba(26, 18, 5, 0.9)' : rgba(mc);
  ctx.beginPath(); ctx.arc(tx + dr, y + ch * 0.36, dr, 0, Math.PI * 2); ctx.fill();
  if (needs) { ctx.strokeStyle = INK; ctx.lineWidth = 1; ctx.stroke(); }
  ctx.font = `700 ${nameF}px ${SANS}`;
  ctx.fillStyle = needs ? INK : '#FFFFFF';
  ctx.fillText(fit(ctx, a.name || a.provider || '', right - reserve - (tx + dr * 3)), tx + dr * 3, y + ch * 0.36);
  ctx.font = `400 ${lineF}px ${SANS}`;
  ctx.fillStyle = needs ? INK : 'rgb(199, 209, 230)';
  const ms = machinesOf(env), where = ms.length > 1 && !compact ? ms[a.mi].label + '  ·  ' : '';
  ctx.fillText(fit(ctx, where + (a.line || ''), right - tx), tx, y + ch * 0.66);
  // the right edge: a running clock while it works, else the status badge
  if (working) {
    ctx.font = `600 ${Math.max(9, nameF * 0.62)}px ${SANS}`;
    ctx.fillStyle = 'rgb(179, 199, 230)'; ctx.textAlign = 'right';
    ctx.fillText(clock(age), right, y + ch * 0.36);
    ctx.textAlign = 'left';
  } else {
    const br = Math.min(ch * 0.15, compact ? 8 : 40) * (1 + 0.2 * pulse);
    drawBadge(ctx, st, right - br - ch * 0.02, y + ch * 0.36, br);
  }
  // the hairline along the bottom
  const trH = Math.max(2, ch * 0.022), ty = y + ch - pad * 0.85 - trH / 2, tw = cw - pad * 2, tx0 = x + pad;
  ctx.fillStyle = needs ? 'rgba(26, 18, 5, 0.3)' : 'rgba(255, 255, 255, 0.3)';
  ctx.fillRect(tx0, ty, tw, trH);
  if (working) {
    const sw = tw * 0.22, k = ((t / 1.8 + seed) % 1), sx = tx0 + (tw - sw) * (0.5 - 0.5 * Math.cos(k * Math.PI * 2 * 0.5 * 2)) ;
    const g = ctx.createLinearGradient(sx, 0, sx + sw, 0);
    g.addColorStop(0, rgba(WORK, 0)); g.addColorStop(0.5, rgba(WORK, 0.95)); g.addColorStop(1, rgba(WORK, 0));
    ctx.fillStyle = g; ctx.fillRect(sx, ty, sw, trH);
  } else if (done) {
    ctx.fillStyle = 'rgba(52, 211, 153, 0.7)'; ctx.fillRect(tx0, ty, tw, trH);
  } else if (failed) {
    ctx.fillStyle = 'rgba(251, 113, 133, 0.8)'; ctx.fillRect(tx0, ty, tw * 0.35, trH);
  }
  ctx.restore();
  return { id: a.id, x: x + cw / 2, y: y + ch / 2, r: Math.max(20, ch * 0.5) };
}
