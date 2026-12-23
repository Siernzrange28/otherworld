// DEPARTURES: a black split-flap board. One row per agent: its computer, its name in warm off-white flaps and a status:
// BOARDING and what it is doing while it works, CALLING YOU in amber (pulsing, with an amber "!") when it needs you, ARRIVED
// in green, CANCELLED in rose. Letters change by flipping through the alphabet like real flaps; a failed row is still.
// Under each row the agent's own line in small type. The meter in the footer is the PA: it follows the music. On a strip:
// one flap card per agent. A tap flutters the flaps of the row it landed on.
import { needsPulse, hash, clamp, rgba, drawBadge, machinesOf, AMBER, ROSE, DONE } from '../engine.js';
import { SANS, MONO, ordered, spot, roundRect } from './kit.js';

const PAPER = [243, 233, 210], ASH = [107, 114, 128], DIM = [150, 150, 158];
const ALPHA = [...' ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-.:/+'];
const STEP = 0.045;
const NCODE = 7, NNAME = 16, NSTAT = 17, ROWS = 12;
const DOING = { edit: 'EDITING', read: 'READING', run: 'RUNNING', web: 'BROWSING', think: 'THINKING', talk: 'TALKING' };

function flapSeq(from, to, limit = 5) {
  const a = ALPHA.indexOf(from), b = ALPHA.indexOf(to), n = ALPHA.length;
  if (from === to || a < 0 || b < 0) return [to];
  const steps = (b - a + n) % n, out = [];
  for (let k = steps <= limit ? 1 : steps - limit + 1; k <= steps; k++) out.push(ALPHA[(a + k) % n]);
  return out;
}
const flapText = (s, n) => {
  const out = [];
  for (const ch of String(s).toUpperCase()) { out.push(ALPHA.includes(ch) ? ch : ch === '_' ? '-' : ' '); if (out.length === n) break; }
  while (out.length < n) out.push(' ');
  return out;
};
const mkCells = n => Array.from({ length: n }, () => ({ ch: ' ', tgt: ' ', seq: [], acc: 0, delay: 0 }));
function setTarget(cells, text, ripple = 0.022) {
  const t = flapText(text, cells.length);
  cells.forEach((c, i) => { if (c.tgt !== t[i]) { c.tgt = t[i]; c.delay = i * ripple; c.seq = []; } });
}
function stepCells(cells, dt) {
  for (const c of cells) {
    if (c.delay > 0) { c.delay -= dt; continue; }
    if (!c.seq.length && c.ch !== c.tgt) c.seq = flapSeq(c.ch, c.tgt);
    if (c.seq.length) { c.acc += dt; while (c.acc >= STEP && c.seq.length) { c.acc -= STEP; c.ch = c.seq.shift(); } } else c.acc = 0;
  }
}
const squash = c => (c.seq.length ? 1 - 0.78 * Math.sin(Math.PI * clamp(c.acc / STEP)) : 1);
function flutter(cells) {
  cells.forEach((c, i) => {
    const a = ALPHA.indexOf(c.ch), seq = [];
    for (let k = 1; k <= 5; k++) seq.push(ALPHA[(Math.max(0, a) + k * 3) % ALPHA.length]);
    seq.push(c.tgt);
    c.seq = seq; c.delay = i * 0.02; c.acc = 0;
  });
}

function statusOf(a) {
  switch (a.state) {
    case 'needs': return { word: 'CALLING YOU', color: AMBER, tone: 'needs' };
    case 'done': return { word: 'ARRIVED', color: DONE, tone: 'done' };
    case 'failed': return { word: 'CANCELLED', color: ROSE, tone: 'failed' };
    case 'idle': return { word: 'AT REST', color: rgba(DIM, 0.75), tone: 'idle' };
    default: return { word: 'BOARDING ' + (DOING[a.activity] || 'WORKING'), color: rgba(PAPER), tone: 'working' };
  }
}

function layout(env) {
  const { w, h } = env;
  const L = { mode: env.layout === 'strip' ? 'strip' : 'board' };
  if (L.mode === 'strip') return L;
  const { x0, x1 } = env, bw = x1 - x0;
  const pad = clamp(bw * 0.03, 14, 40);
  const cols = NCODE + 0.6 + NNAME + 0.6 + NSTAT + 1.8;
  const cw = (bw - 2 * pad) / cols;
  let rowH = Math.min(h * 0.77 / ROWS, cw * 2.9), headerH = clamp(rowH * 1.5, 60, 150);
  const y0 = Math.max(h * 0.015, (h - headerH - (ROWS + 0.85) * rowH) / 2), clear = env.y0 + rowH * 0.5 + 6 - y0;
  if (headerH < clear) { headerH = clear; rowH = Math.min(rowH, (h * 0.985 - y0 - headerH) / (ROWS + 0.85)); }     // no row under the call card
  const cellH = rowH * 0.6, footerH = rowH * 0.85, blockH = headerH + ROWS * rowH + footerH;
  Object.assign(L, { x0, x1, bw, pad, cw, rowH, cellH, headerH, footerH, blockH, y0 });
  L.cellW = cw * 0.92;
  L.xCode = x0 + pad; L.xName = L.xCode + (NCODE + 0.6) * cw; L.xStat = L.xName + (NNAME + 0.6) * cw;
  L.xBadge = L.xStat + (NSTAT + 0.9) * cw;
  L.rowTop = i => L.y0 + headerH + i * rowH;
  return L;
}

// one flap cell, cached per letter and colour at 2x
function cellSprite(env, st, ch, color) {
  const key = ch + '|' + color;
  let c = st.sprites.get(key);
  if (c) return c;
  const { cellW: w, cellH: h } = st.L, S = 2;
  c = env.makeCanvas(Math.ceil(w * S), Math.ceil(h * S));
  const g = c.getContext('2d');
  g.scale(S, S);
  g.fillStyle = '#17171b'; roundRect(g, 0, 0, w, h, w * 0.1); g.fill();
  g.fillStyle = 'rgba(255, 255, 255, 0.05)'; g.fillRect(w * 0.03, h * 0.03, w * 0.94, h * 0.47);
  if (ch !== ' ') {
    g.fillStyle = color; g.font = `bold ${(h * 0.72).toFixed(1)}px ${MONO}`; g.textAlign = 'center'; g.textBaseline = 'middle';
    g.fillText(ch, w / 2, h * 0.53);
  }
  g.fillStyle = 'rgba(0, 0, 0, 0.92)'; g.fillRect(0, h / 2 - h * 0.012, w, Math.max(1, h * 0.024));
  st.sprites.set(key, c);
  return c;
}
function drawCells(ctx, env, st, cells, x, y, color) {
  const { cw, cellW, cellH } = st.L;
  for (let i = 0; i < cells.length; i++) {
    const c = cells[i], s = squash(c);
    if (c.ch === ' ' && s === 1) continue;
    ctx.drawImage(cellSprite(env, st, c.ch, color), x + i * cw, y + cellH * (1 - s) / 2, cellW, cellH * s);
  }
}

function prerender(env, L) {
  const { w, h } = env;
  const c = env.makeCanvas(w, h), g = c.getContext('2d');
  const bg = g.createLinearGradient(0, 0, 0, h);
  bg.addColorStop(0, '#0b0b0e'); bg.addColorStop(1, '#040405');
  g.fillStyle = bg; g.fillRect(0, 0, w, h);
  if (L.mode === 'strip') return c;
  // faint ceiling ribs behind the board
  g.fillStyle = 'rgba(255, 255, 255, 0.018)';
  for (let x = 0; x < w; x += Math.max(60, w / 24)) g.fillRect(x, 0, 2, h);
  // the board plate
  g.fillStyle = '#0e0e11'; roundRect(g, L.x0, L.y0, L.bw, L.blockH, 14); g.fill();
  g.strokeStyle = '#26262c'; g.lineWidth = 2; roundRect(g, L.x0, L.y0, L.bw, L.blockH, 14); g.stroke();
  g.fillStyle = rgba(ASH, 0.85); g.fillRect(L.x0 + L.pad, L.y0 + L.headerH - 3, L.bw - 2 * L.pad, 2);
  // column labels
  g.fillStyle = rgba(ASH); g.font = `bold ${(L.rowH * 0.2).toFixed(1)}px ${SANS}`; g.textBaseline = 'alphabetic';
  const ly = L.y0 + L.headerH - 12;
  g.fillText('COMPUTER', L.xCode, ly); g.fillText('AGENT', L.xName, ly); g.fillText('STATUS', L.xStat, ly);
  // the title (static)
  const th = Math.min(L.headerH, 150);
  g.fillStyle = rgba(PAPER); g.font = `800 ${Math.min(th * 0.34, L.bw * 0.026).toFixed(1)}px ${SANS}`; g.textBaseline = 'middle';
  g.fillText('DEPARTURES', L.xCode, L.y0 + th * 0.36);
  // empty cards, row by row, and the rules between rows
  for (let r = 0; r < ROWS; r++) {
    const y = L.rowTop(r) + L.rowH * 0.04;
    for (const [x0, n] of [[L.xCode, NCODE], [L.xName, NNAME], [L.xStat, NSTAT]]) {
      for (let i = 0; i < n; i++) {
        const x = x0 + i * L.cw;
        g.fillStyle = '#17171b'; roundRect(g, x, y, L.cellW, L.cellH, L.cellW * 0.1); g.fill();
        g.fillStyle = 'rgba(255, 255, 255, 0.05)'; g.fillRect(x + L.cellW * 0.03, y + L.cellH * 0.03, L.cellW * 0.94, L.cellH * 0.47);
        g.fillStyle = 'rgba(0, 0, 0, 0.92)'; g.fillRect(x, y + L.cellH / 2 - 1, L.cellW, 2);
      }
    }
    g.fillStyle = 'rgba(255, 255, 255, 0.045)'; g.fillRect(L.x0 + L.pad, L.rowTop(r + 1) - 1, L.bw - 2 * L.pad, 1);
  }
  return c;
}

function truncate(ctx, text, maxW) {
  if (ctx.measureText(text).width <= maxW) return text;
  let s = text;
  while (s.length > 1 && ctx.measureText(s + '…').width > maxW) s = s.slice(0, -1);
  return s + '…';
}

export default {
  id: 'departures', name: 'Departures', names: true, accent: [241, 245, 249],

  init(env) {
    const L = layout(env);
    const st = { L, spots: [], sprites: new Map(), bg: prerender(env, L), rows: [], clock: mkCells(5), cards: new Map(), taps: [] };
    for (let i = 0; i < ROWS; i++) st.rows.push({ code: mkCells(NCODE), name: mkCells(NNAME), stat: mkCells(NSTAT), key: '', a: null });
    return st;
  },

  frame(ctx, st, env) {
    const { w, h, t, audio } = env, L = st.L, dt = env.dt || 0.05;
    ctx.drawImage(st.bg, 0, 0, w, h);
    st.spots = [];
    const list = ordered(env.agents);
    if (L.mode === 'strip') return strip(ctx, st, env, list);

    // header clock in flaps
    const ck = env.clock, hh = String(ck.h).padStart(2, '0'), mm = String(ck.m).padStart(2, '0');
    setTarget(st.clock, `${hh}:${mm}`, 0.05);
    stepCells(st.clock, dt);
    const cx = L.x1 - L.pad - 5 * L.cw, cy = L.y0 + L.headerH * 0.12;
    drawCells(ctx, env, st, st.clock, cx, cy, rgba(PAPER));

    // rows: the busy ones, then the idle ones, dim, while there is room
    const all = list.concat(env.idle || []);
    for (let r = 0; r < ROWS; r++) {
      const row = st.rows[r], a = all[r], off = a && a.state === 'idle', top = L.rowTop(r), y = top + L.rowH * 0.04;
      if (a) {
        const sx = statusOf(a), name = (a.name || 'AGENT'), m = machinesOf(env)[a.mi];
        const key = a.id + '|' + name + '|' + sx.word + '|' + m.label;
        if (row.key !== key) {
          const keepName = row.a && row.a.id === a.id;
          row.key = key; row.a = a;
          setTarget(row.code, m.label); setTarget(row.name, name); setTarget(row.stat, sx.word, keepName ? 0.03 : 0.022);
        }
      } else if (r === 0 && !list.length) {
        if (row.key !== 'empty') { row.key = 'empty'; row.a = null; setTarget(row.code, '---'); setTarget(row.name, 'NO DEPARTURES'); setTarget(row.stat, ''); }
      } else if (row.key !== '') { row.key = ''; row.a = null; setTarget(row.code, ''); setTarget(row.name, ''); setTarget(row.stat, ''); }
      for (const tap of env.taps) if (tap.y >= top && tap.y < top + L.rowH && tap.x >= L.x0 && tap.x <= L.x1) { flutter(row.code); flutter(row.name); flutter(row.stat); }
      stepCells(row.code, dt); stepCells(row.name, dt); stepCells(row.stat, dt);
      const needs = a && a.state === 'needs', p = needs ? needsPulse(t, hash(a.id)) : 0;
      if (needs) {
        ctx.fillStyle = `rgba(255, 176, 32, ${(0.07 + 0.09 * p).toFixed(3)})`; roundRect(ctx, L.x0 + L.pad * 0.5, top + 2, L.bw - L.pad, L.rowH - 4, 6); ctx.fill();
        ctx.strokeStyle = `rgba(255, 176, 32, ${(0.4 + 0.6 * p).toFixed(3)})`; ctx.lineWidth = 2; roundRect(ctx, L.x0 + L.pad * 0.5, top + 2, L.bw - L.pad, L.rowH - 4, 6); ctx.stroke();
      }
      const mc = a ? rgba(a.color, off ? 0.45 : 1) : rgba(ASH);
      drawCells(ctx, env, st, row.code, L.xCode, y, mc);
      drawCells(ctx, env, st, row.name, L.xName, y, a ? rgba(PAPER, off ? 0.42 : 1) : rgba(ASH));
      const sc = a ? statusOf(a).color : rgba(ASH);
      ctx.globalAlpha = needs ? 0.55 + 0.45 * p : 1;
      drawCells(ctx, env, st, row.stat, L.xStat, y, sc);
      ctx.globalAlpha = 1;
      if (a) {
        // the agent's own line, small, under the flaps
        ctx.font = `${(L.rowH * 0.19).toFixed(1)}px ${MONO}`; ctx.textBaseline = 'alphabetic'; ctx.textAlign = 'left';
        ctx.fillStyle = rgba(DIM, 0.8);
        if (!off) ctx.fillText(truncate(ctx, String(a.line || ''), L.xBadge - L.xName), L.xName, y + L.cellH + L.rowH * 0.27);
        const br = L.cellH * 0.34 * (needs ? 1 + 0.2 * p : 1);
        if (!off) drawBadge(ctx, a.state, L.xBadge + L.cw * 0.5, y + L.cellH / 2, br, a.color);
        st.spots.push(spot(a, L.xName + L.cw * 4, y + L.cellH / 2, L.rowH * 0.5));
      }
    }

    // footer: the count and the PA meter
    const fy = L.y0 + L.headerH + ROWS * L.rowH;
    ctx.fillStyle = rgba(ASH); ctx.font = `bold ${(L.rowH * 0.2).toFixed(1)}px ${SANS}`; ctx.textBaseline = 'middle'; ctx.textAlign = 'left';
    const live = list.filter(a => a.state === 'working' || a.state === 'needs').length;
    ctx.fillText(list.length ? `${list.length} ON THE BOARD  /  ${live} BOARDING` : 'ALL GATES CLEAR', L.xCode, fy + L.footerH * 0.5);
    const bars = 16, bwid = L.cw * 0.7, gap = L.cw * 0.4, bx = L.x1 - L.pad - bars * (bwid + gap) + gap;
    for (let i = 0; i < bars; i++) {
      const v = clamp((audio.bands[i] || 0) * 1.6 + audio.beat * 0.15 * (1 - i / bars));
      const bh = L.footerH * (0.12 + 0.62 * v);
      ctx.fillStyle = rgba(v > 0.6 ? PAPER : ASH, 0.35 + 0.55 * v);
      ctx.fillRect(bx + i * (bwid + gap), fy + L.footerH * 0.5 - bh / 2, bwid, bh);
    }
    // the rule above the footer brightens on a kick
    ctx.fillStyle = rgba(PAPER, 0.1 + 0.5 * audio.beat); ctx.fillRect(L.x0 + L.pad, fy, L.bw - 2 * L.pad, 1.5);
    if (env.rest > 0.01) { ctx.fillStyle = `rgba(0, 0, 0, ${(0.35 * env.rest).toFixed(3)})`; ctx.fillRect(0, 0, w, h); }
  },
};

// the strip: one compact flap card per agent (at least four cards)
function strip(ctx, st, env, list) {
  const { w, h, t } = env, dt = env.dt || 0.05;
  const n = Math.max(4, list.length), m = 6, gap = 5, cwid = (w - 2 * m - (n - 1) * gap) / n, ch = h - 10;
  const fs = clamp(cwid / 11, 9, 15);
  const seen = new Set();
  ctx.textBaseline = 'middle'; ctx.textAlign = 'left';
  for (let i = 0; i < n; i++) {
    const a = list[i], x = m + i * (cwid + gap), y = 5;
    ctx.fillStyle = '#17171b'; roundRect(ctx, x, y, cwid, ch, 3); ctx.fill();
    ctx.fillStyle = 'rgba(255, 255, 255, 0.05)'; ctx.fillRect(x + 1, y + 1, cwid - 2, ch / 2 - 1);
    ctx.fillStyle = 'rgba(0, 0, 0, 0.9)'; ctx.fillRect(x, y + ch / 2 - 0.5, cwid, 1);
    if (!a) {
      if (i === 0 && !list.length) { ctx.fillStyle = rgba(ASH); ctx.font = `bold ${fs}px ${MONO}`; ctx.fillText('NO DEPARTURES', x + 6, y + ch / 2); }
      continue;
    }
    seen.add(a.id);
    const sx = statusOf(a), key = (a.name || '') + sx.word;
    let card = st.cards.get(a.id);
    if (!card) st.cards.set(a.id, card = { key, flip: 0 });
    if (card.key !== key) { card.key = key; card.flip = 1; }
    card.flip = Math.max(0, card.flip - dt / 0.25);
    const p = a.state === 'needs' ? needsPulse(t, hash(a.id)) : 0;
    if (a.state === 'needs') {
      ctx.fillStyle = `rgba(255, 176, 32, ${(0.08 + 0.1 * p).toFixed(3)})`; roundRect(ctx, x, y, cwid, ch, 3); ctx.fill();
      ctx.strokeStyle = `rgba(255, 176, 32, ${(0.4 + 0.6 * p).toFixed(3)})`; ctx.lineWidth = 1.5; roundRect(ctx, x, y, cwid, ch, 3); ctx.stroke();
    }
    const fold = card.flip > 0 ? Math.abs(Math.cos(Math.PI * (1 - card.flip))) * 0.9 + 0.1 : 1;
    ctx.save(); ctx.translate(0, y + ch / 2); ctx.scale(1, fold); ctx.translate(0, -(y + ch / 2));
    const maxC = Math.max(4, Math.floor((cwid - 10) / (fs * 0.6)));
    ctx.font = `bold ${fs}px ${MONO}`;
    ctx.fillStyle = rgba(a.color);
    ctx.fillText(machinesOf(env)[a.mi].code, x + 5, y + ch * 0.3);
    ctx.fillStyle = rgba(PAPER);
    ctx.fillText(String(a.name || 'AGENT').toUpperCase().slice(0, Math.max(3, maxC - 5)), x + 5 + fs * 0.62 * 5, y + ch * 0.3);
    ctx.font = `bold ${fs * 0.85}px ${MONO}`;
    ctx.globalAlpha = a.state === 'needs' ? 0.55 + 0.45 * p : 1;
    ctx.fillStyle = sx.color; ctx.fillText((sx.word.length > maxC ? sx.word.replace('BOARDING ', '') : sx.word).slice(0, maxC), x + 5, y + ch * 0.72);
    ctx.restore();
    ctx.globalAlpha = 1;
    st.spots.push(spot(a, x + cwid / 2, y + ch / 2, Math.max(18, cwid / 2)));
  }
  for (const id of [...st.cards.keys()]) if (!seen.has(id)) st.cards.delete(id);
  if (env.rest > 0.01) { ctx.fillStyle = `rgba(0, 0, 0, ${(0.35 * env.rest).toFixed(3)})`; ctx.fillRect(0, 0, w, h); }
}
