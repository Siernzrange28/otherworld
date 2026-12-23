// SPACE STATION: the same journey as the village, out among the stars. Home is an orbital station on a long truss with a hub per
// computer and a module for every agent (pod, module, ring segment, tower, spire); agents are ships. A working ship flies the
// lane out to the place of what it is doing (nav buoy, archive planet, shipyard, asteroid field, relay array, nebula oracle,
// cantina station) with a holo tag of the kind over it; a done one docks with a cargo crate and a green latch; a failed one
// sits scorched and still with a rose x; one that needs you hovers at the airlock under the amber beacon. Running lights, the
// weld, the oracle's crystal and the cantina's neon pulse with the music; a tap sends sparks.
import { Px, makeWorld, css, sc, mixc, arr2i, fnv, WINDOW, flagCanvas, sparkCanvas, stamp, BOT_COLOR, rng } from './journey.js';

const INK = 0x05070D;
const METAL = 0x8C96A8, METAL_L = 0xC8D0DC, METAL_D = 0x4E5668, GLASS = 0xBFE6F5, FLAME = 0xFFE2B0, ASH = 0x6B7280;

// ---------- ships: 26 x 18 art pixels, facing right ----------
function drawPod(c, pose, look) {
  const body = mixc(METAL, 0xB8C0CC, 0.4), shade = sc(METAL, 0.7), band = mixc(look.cape, ASH, 0.35);
  c.disc(9, 7, 4.6, body); c.rect(5, 9, 9, 2, shade); c.rect(5, 8, 9, 1, band);
  c.disc(10.5, 5.5, 1.6, GLASS); c.put(10, 5, 0xFFFFFF, 0.9); c.rect(4, 6, 2, 3, METAL_D); c.vline(8, 1, 2, METAL_L);
  switch (pose) {
    case 'walkA': case 'runA': c.put(3, 7, FLAME, 0.7); break;
    case 'walkB': case 'runB': c.put(3, 7, FLAME, 0.5); c.put(2, 7, FLAME, 0.35); break;
    case 'talkA': c.put(14, 6, 0xE5E7EB); break;
    case 'talkB': c.put(14, 6, 0xE5E7EB); c.put(15, 5, 0xE5E7EB, 0.6); break;
    case 'sit': c.rect(7, 11, 4, 1, METAL_D); break;
  }
}
function drawShip(c, pose, look) {
  const hull = look.tunic, hullShade = sc(look.tunic, 0.62), stripe = look.cape, shape = look.style % 3;
  const scorched = pose === 'limpA' || pose === 'limpB';
  if (shape === 0) {
    for (const [y, x0, len] of [[5, 8, 9], [4, 9, 7], [3, 10, 5], [2, 11, 3]]) c.rect(x0, y, len, 1, hullShade);
    for (const [y, x0, len] of [[12, 8, 9], [13, 9, 7], [14, 10, 5], [15, 11, 3]]) c.rect(x0, y, len, 1, hullShade);
  } else if (shape === 1) {
    c.rect(9, 4, 6, 2, hullShade); c.rect(9, 12, 6, 2, hullShade);
    c.rect(6, 2, 2, 4, hullShade); c.put(5, 2, hullShade); c.rect(6, 12, 2, 4, hullShade); c.put(5, 15, hullShade);
  } else { c.rect(9, 3, 5, 2, hullShade); c.rect(9, 13, 5, 2, hullShade); }
  if (shape === 2) { c.rect(5, 5, 15, 8, hull); c.rect(20, 6, 2, 6, sc(hull, 0.85)); c.rect(5, 11, 15, 2, hullShade); }
  else { c.rect(6, 6, 14, 6, hull); c.rect(20, 7, 2, 4, hull); c.rect(22, 8, 1, 2, sc(hull, 0.8)); c.rect(6, 11, 14, 1, hullShade); }
  c.rect(7, 9, 11, 2, stripe); c.rect(14, 6, 4, 2, GLASS); c.put(16, 6, 0xFFFFFF);
  c.rect(3, 7, 3, 4, METAL_D);
  const fl = { walkA: 2, carryA: 2, walkB: 3, carryB: 3, runA: 3, runB: 2, limpA: 1, limpB: 0 }[pose] ?? 1;
  if (fl > 0) { c.rect(3 - fl, 8, fl, 2, FLAME); c.put(3 - fl, 8, 0xFFFFFF); c.put(3 - fl, 9, 0xFFFFFF); }
  if (scorched) {
    c.rect(8, 6, 2, 2, 0x2A2A30); c.put(13, 10, 0x2A2A30); c.put(18, 7, 0x2A2A30);
    if (pose === 'limpB') { for (let y = 1; y <= 4; y++) for (let x = 4; x <= 16; x++) c.erase(x, y); c.rect(9, 5, 4, 1, hullShade); }
  }
  switch (pose) {
    case 'carryA': case 'carryB': c.rect(9, 13, 8, 3, 0x9AA3B5); c.hline(9, 13, 8, METAL_L); c.put(11, 14, METAL_D); c.put(14, 14, METAL_D); break;
    case 'rest': c.rect(9, 13, 8, 4, METAL); c.hline(9, 13, 8, METAL_L); c.rect(10, 15, 6, 1, 0x34D399); break;
    case 'hold': c.vline(17, 1, 5, METAL_L); c.put(17, 1, 0xFFFFFF); break;
    case 'workA': case 'workB': drawWork(c, look.work || 'other', pose === 'workA' ? 0 : 1); break;
  }
}
function drawWork(c, kind, f) {
  switch (kind) {
    case 'read': { const y = f === 0 ? 11 : 12; c.rect(19, y, 3, 1, 0xE0F2FE, 0.9); c.put(22, y + 1, 0xE0F2FE, 0.6); break; }
    case 'edit': c.rect(17, 11, 2, 1, METAL_L); c.put(19, 12, f === 0 ? 0xFFFFFF : FLAME); if (f === 0) { c.put(20, 13, 0xFFFFFF, 0.7); c.put(20, 11, 0xFFFFFF, 0.5); } break;
    case 'run': c.rect(23, 8, f === 0 ? 2 : 1, 2, 0xF9A8D4); break;
    case 'web': c.vline(13, 1, 5, METAL_L); c.put(13, 1, 0xFFFFFF); if (f === 0) { c.put(11, 1, 0xE0F2FE, 0.7); c.put(15, 1, 0xE0F2FE, 0.7); } break;
    case 'think': c.rect(14, 6, 4, 2, f === 0 ? 0xC4B5FD : 0xEDE7FF); break;
    case 'talk': c.put(19, 6, f === 0 ? 0x86EFAC : 0x2A3A30); break;
    default: c.put(19, 11, f === 0 ? 0xE5E7EB : 0x6B7280);
  }
}

// ---------- modules and arms ----------
const BPX = [[14, 12], [16, 16], [22, 20], [16, 30], [14, 40]];
function drawModule(c, tier, color, variant) {
  const ox = 1, oy = 1, hull = [METAL, 0x9AA0B4, 0x8A96A0, 0xA09AA8][variant % 4], light = mixc(hull, 0xFFFFFF, 0.35), dark = sc(hull, 0.6), trim = mixc(color, hull, 0.5);
  const win = (x, y) => c.put(x, y, WINDOW, 0.55);
  switch (tier) {
    case 0: c.rect(ox + 6, oy + 8, 2, 4, dark); c.disc(ox + 7, oy + 5, 5, hull); c.disc(ox + 6, oy + 4, 3, light); c.rect(ox + 3, oy + 6, 8, 1, trim); win(ox + 8, oy + 3); break;
    case 1:
      c.rect(ox + 1, oy + 3, 14, 10, hull); c.rect(ox + 1, oy + 3, 14, 2, light); c.rect(ox + 1, oy + 11, 14, 2, dark); c.rect(ox + 1, oy + 7, 14, 1, trim);
      win(ox + 4, oy + 9); win(ox + 8, oy + 9); win(ox + 12, oy + 9); c.rect(ox + 6, oy + 13, 4, 3, dark); c.vline(ox + 12, oy, 3, light); break;
    case 2:
      for (let k = 0; k < 22; k++) { const a = k / 21 * Math.PI; c.disc(ox + 11 + Math.cos(a) * 10, oy + 14 - Math.sin(a) * 12, 2.4, hull); }
      for (let k = 0; k < 11; k++) { const a = k / 10 * Math.PI; c.put(Math.trunc(ox + 11 + Math.cos(a) * 10), Math.trunc(oy + 13 - Math.sin(a) * 12), k % 2 === 0 ? WINDOW : trim, 0.6); }
      c.rect(ox + 9, oy + 10, 4, 10, dark); c.rect(ox + 7, oy + 16, 8, 2, trim); break;
    case 3:
      for (let k = 0; k < 3; k++) { const y = oy + 2 + k * 9; c.rect(ox + 2, y, 12, 8, hull); c.hline(ox + 2, y, 12, light); c.hline(ox + 2, y + 7, 12, dark); c.hline(ox + 2, y + 3, 12, trim); win(ox + 5, y + 5); win(ox + 10, y + 5); }
      c.vline(ox + 7, oy - 1, 3, light); c.put(ox + 7, oy - 1, 0xFFFFFF); break;
    default:
      c.rect(ox + 4, oy + 20, 6, 20, hull); c.vline(ox + 4, oy + 20, 20, light); c.vline(ox + 9, oy + 20, 20, dark);
      c.rect(ox + 5, oy + 6, 4, 14, hull); c.vline(ox + 5, oy + 6, 14, light); c.vline(ox + 6, oy + 0, 6, light);
      for (let y = oy + 8; y < oy + 38; y += 4) c.put(ox + 7, y, trim);
      c.rect(ox + 1, oy + 30, 12, 3, dark); c.hline(ox + 1, oy + 30, 12, trim); c.glow(ox + 6.5, oy + 0.5, 3, 0xFFFFFF, 0.6); c.put(ox + 6, oy, 0xFFFFFF);
  }
}
function drawArm(c, color) {
  c.rect(22, 6, 6, 34, METAL); c.vline(22, 6, 34, METAL_L); c.vline(27, 6, 34, METAL_D);
  c.disc(25, 8, 7, METAL_D); c.disc(25, 8, 5, 0x1A2236); c.disc(25, 8, 2, color);
  c.rect(8, 22, 34, 8, METAL); c.hline(8, 22, 34, METAL_L); c.hline(8, 29, 34, METAL_D);
  for (let k = 0; k < 4; k++) c.rect(10 + k * 8, 24, 4, 3, color);
  for (let y = 12; y < 38; y += 5) { c.put(24, y, color, 0.55); c.put(25, y, color, 0.55); }
  c.rect(4, 32, 42, 4, METAL_D); c.outline(INK);
}

// ---------- the places ----------
const PLACES = {
  other(c, cx, L) {
    c.vline(cx, 18, 26, METAL_D); c.disc(cx, 30, 5, METAL); c.disc(cx - 1, 29, 3, METAL_L); c.rect(cx - 8, 30, 16, 1, METAL_D); c.put(cx, 18, 0xFFFFFF);
    L(cx, 18, 18, 0xE0F2FE, 0.6, 'beat');
  },
  read(c, cx, L) {
    const px = cx, py = 22, r = 21;
    c.glow(px, py, r + 10, 0x7DB4FF, 0.25); c.disc(px, py, r, 0x2C4A8C);
    for (let band = 0; band < 6; band++) {
      const y = py - r + 6 + band * 6;
      for (let x = px - r; x <= px + r; x++) { const dx = x + 0.5 - px, dy = y + 0.5 - py; if (dx * dx + dy * dy < r * r) { c.put(x, y, band % 2 === 0 ? 0x4A6EB8 : 0x1E3466); c.put(x, y + 1, 0x38589C, 0.5); } }
    }
    c.disc(px - 6, py - 7, 7, 0x6E94DA, 0.35);
    for (let y = py - r; y <= py + r; y++) for (let x = px; x <= px + r; x += 1) {
      const dx = x + 0.5 - px, dy = y + 0.5 - py;
      if (dx * dx + dy * dy < r * r && dx > r * 0.35) c.put(x, y, 0x050A1F, Math.min(0.6, (dx - r * 0.35) / r * 1.4));
    }
    for (let k = 0; k < 120; k++) {
      const a = k / 120 * 2 * Math.PI, x = px + Math.cos(a) * (r + 14), y = py + Math.sin(a) * 4.5;
      if (!(Math.sin(a) > 0 || Math.abs(Math.cos(a)) > 0.62)) continue;
      c.put(Math.trunc(x), Math.trunc(y), k % 4 === 0 ? 0xE0F2FE : 0x9CC4F0, 0.9);
    }
    c.rect(cx + 30, 40, 12, 6, METAL); c.rect(cx + 32, 41, 8, 4, 0xE0E8F8); c.rect(cx + 42, 42, 6, 2, 0x1E3A6E);
    L(cx, 22, 44, 0x7DB4FF, 0.18, 'steady');
  },
  edit(c, cx, L) {
    const x0 = cx - 46;
    for (const tx of [x0, x0 + 88]) {
      c.rect(tx, 4, 4, 48, METAL_D);
      for (let y = 6; y < 52; y += 5) { c.put(tx + 1, y, METAL); c.put(tx + 2, y + 2, METAL); }
      c.put(tx + 1, 4, 0xFFFFFF);
    }
    c.rect(x0, 4, 92, 3, METAL_D); c.hline(x0, 4, 92, METAL);
    for (let x = x0 + 4; x < x0 + 88; x += 6) c.put(x, 5, METAL);
    c.rect(x0 + 10, 22, 70, 14, 0x2A3244);
    c.rect(x0 + 44, 20, 36, 18, METAL); c.rect(x0 + 44, 20, 36, 2, METAL_L); c.rect(x0 + 44, 35, 36, 3, METAL_D);
    c.rect(x0 + 80, 24, 6, 10, METAL); c.rect(x0 + 86, 27, 3, 4, METAL_L);
    for (let k = 0; k < 9; k++) c.vline(x0 + 10 + k * 4, 19, 20, sc(METAL_L, 0.85));
    for (let k = 0; k < 4; k++) c.put(x0 + 52 + k * 7, 27, WINDOW);
    c.hline(x0 + 44, 30, 36, 0x5E6678);
    c.rect(x0 + 24, 7, 2, 8, METAL); c.vline(x0 + 25, 15, 4, METAL_L); c.rect(x0 + 22, 18, 6, 2, METAL_D);
    c.rect(x0 + 41, 28, 2, 2, 0xFFFFFF);
    for (const [dx, dy] of [[3, -3], [5, -1], [2, 3], [-3, 2], [4, 4]]) c.put(x0 + 42 + dx, 29 + dy, 0xFFE8C0, 0.8);
    L(x0 + 42, 29, 18, 0xFFF2D8, 0.5, 'fire');
  },
  run(c, cx, L, r) {
    for (let i = 0; i < 26; i++) {
      const x = cx + (r() * 2 - 1) * 60, y = 4 + r() * 40, rr = 1.5 + r() * 4;
      c.disc(x, y, rr, 0x5E5A66); c.disc(x - rr * 0.3, y - rr * 0.3, rr * 0.6, 0x8A8494); c.put(x + rr * 0.3, y + rr * 0.2, 0x3A3644);
    }
    const bx = cx + 10, by = 24;
    c.disc(bx, by, 11, 0x5E5A66); c.disc(bx - 3, by - 3, 7, 0x7E7888); c.disc(bx + 4, by + 2, 2.5, 0x3A3644); c.disc(bx - 5, by + 4, 1.8, 0x3A3644);
    c.rect(bx - 3, by - 15, 6, 5, METAL); c.vline(bx, by - 18, 3, METAL_L); c.put(bx, by - 19, 0xF9A8D4);
    L(bx, by - 19, 12, 0xF9A8D4, 0.55, 'beat');
  },
  web(c, cx, L) {
    c.rect(cx - 2, 6, 4, 46, METAL_D);
    for (let y = 8; y < 52; y += 4) { c.put(cx - 1, y, METAL); c.put(cx + 1, y + 2, METAL); }
    c.rect(cx - 10, 48, 20, 4, METAL_D); c.hline(cx - 10, 48, 20, METAL);
    for (const [dx, dy, r] of [[-15, 13, 8], [15, 22, 9], [-13, 35, 7]]) {
      const x = cx + dx, y = dy, left = dx < 0;
      c.hline(Math.min(x, cx), y, Math.abs(dx), METAL_D);
      c.disc(x, y, r, METAL_L); c.disc(x + (left ? -2 : 2), y, r * 0.78, METAL); c.disc(x + (left ? -3 : 3), y, r * 0.45, 0x6E7688);
      c.put(Math.trunc(x + (left ? -r - 1 : r + 1)), y, 0xFFFFFF);
      for (let k = 1; k <= 3; k++) {
        const ax = x + (left ? -r - 1 - k * 5 : r + 1 + k * 5);
        for (let j = -(k + 1); j <= k + 1; j++) c.put(Math.trunc(ax), y + j, GLASS, 0.65 - 0.17 * k);
      }
    }
    c.glow(cx, 5, 5, 0xE0F2FE, 0.6); c.put(cx, 5, 0xFFFFFF);
    L(cx, 5, 18, 0xE0F2FE, 0.6, 'beat');
  },
  think(c, cx, L, r) {
    const rr = rng(0.31), x = cx, y = 26;
    c.glow(x, y, 50, 0x6D28D9, 0.4, 0.55);
    for (let i = 0; i < 38; i++) {
      const px = x + (rr() * 2 - 1) * 46, py = y + (rr() * 2 - 1) * 17, q = 3 + rr() * 5;
      c.disc(px, py, q, [0x8B5CF6, 0xC026D3, 0xDB2777, 0x6366F1][Math.floor(rr() * 4)], 0.18 + rr() * 0.22);
    }
    for (let i = 0; i < 40; i++) c.put(x + (rr() * 2 - 1) * 44, y + (rr() * 2 - 1) * 18, 0xF5D0FE, 0.4 + rr() * 0.5);
    c.glow(x, y, 12, 0xF5F3FF, 0.75);
    c.rect(cx - 2, y - 6, 4, 12, 0xEDE7FF); c.rect(cx - 1, y - 8, 2, 16, 0xFFFFFF); c.rect(cx - 5, y - 1, 10, 2, 0xEDE7FF);
    c.put(cx, y, 0x4C1D95); c.put(cx - 1, y, 0x4C1D95);
    L(cx, y, 36, 0xC4B5FD, 0.55, 'beat');
  },
  talk(c, cx, L) {
    const x = cx, y = 22;
    c.disc(x, y, 18, METAL); c.rect(cx - 30, y - 2, 60, 5, METAL); c.hline(cx - 30, y - 2, 60, METAL_L);
    c.disc(x, y - 6, 10, METAL_L); c.disc(x - 2, y - 8, 6, 0xE5EAF2);
    for (let k = 0; k < 8; k++) c.rect(cx - 26 + k * 7, y, 3, 2, WINDOW);
    c.rect(cx - 3, y + 12, 6, 14, METAL_D);
    c.rect(cx - 16, 4, 32, 7, 0x14081C); c.rect(cx - 14, 6, 12, 3, 0xF472B6); c.rect(cx + 2, 6, 12, 3, 0x86EFAC);
    L(cx, 7, 30, 0xF472B6, 0.5, 'beat');
  },
};
function drawAirlock(c, cx, L) {
  const x0 = cx - 22;
  c.rect(x0, 22, 44, 28, METAL); c.rect(x0, 22, 44, 2, METAL_L); c.rect(x0, 47, 44, 3, METAL_D);
  for (let k = 0; k < 5; k++) c.vline(x0 + 4 + k * 9, 24, 23, METAL_D, 0.55);
  c.disc(cx, 35, 8.5, METAL_D); c.disc(cx, 35, 7, 0x2A3040); c.disc(cx - 2, 33, 2.5, 0x3E4658);
  for (const [dx, dy] of [[-9, -9], [9, -9], [-9, 9], [9, 9]]) c.put(cx + dx, 35 + dy, 0xE5E7EB);
  c.rect(x0 + 44, 30, 8, 14, METAL); c.hline(x0 + 44, 30, 8, METAL_L);
  c.rect(cx - 8, 2, 54, 18, METAL_D); c.rect(cx - 7, 3, 52, 16, 0x0A1222); c.hline(cx - 7, 3, 52, 0x1E3050); c.vline(cx + 18, 20, 2, METAL_D);
  c.vline(x0 + 8, 10, 12, METAL_L); c.put(x0 + 8, 9, 0xE5E7EB);
  L(x0 + 8, 9, 10, 0xE0F2FE, 0.6, 'beat');
}
function drawSolar(c, x, y) {
  c.rect(x, y, 3, 18, METAL_D);
  for (let row = 0; row < 2; row++) {
    const px = x + 4, py = y + 1 + row * 9;
    c.rect(px, py, 22, 7, 0x1E3A6E);
    for (let gx = px; gx < px + 22; gx += 4) c.vline(gx, py, 7, 0x2E5A9E);
    c.hline(px, py + 3, 22, 0x2E5A9E); c.hline(px, py, 22, 0x6E9AD8);
  }
}

function buildScene(env, P, phase) {
  const { W, H } = P, rand = rng(0.58), lights = [];
  const sky = new Px(env, W, H), fg = new Px(env, W, H);
  sky.ditherGradient(0, 0, W, H, 0x02030A, 0x0B1030, 8);
  sky.glow(W * 0.3, H * 0.28, Math.max(60, W * 0.22), 0x4B2A8C, 0.24, 0.45);
  sky.glow(W * 0.72, H * 0.62, Math.max(70, W * 0.26), 0x1E5E6E, 0.2, 0.4);
  sky.glow(W * 0.5, H * 0.95, Math.max(80, W * 0.3), 0x2E2A6E, 0.16, 0.3);
  // three depths of stars (groups that twinkle), a far galaxy smudge and a small ringed moon
  const groups = [new Px(env, W, H), new Px(env, W, H), new Px(env, W, H)];
  const n = Math.round(W * H / 230);
  for (let i = 0; i < n; i++) {
    const x = Math.floor(rand() * W), y = Math.floor(rand() * H), d = rand(), g = groups[i % 3];
    if (d < 0.6) g.put(x, y, 0xAFC4FF, 0.15 + rand() * 0.3);
    else if (d < 0.93) g.put(x, y, 0xFFFFFF, 0.4 + rand() * 0.4);
    else {
      const tint = [0xFFFFFF, 0xBFD7FF, 0xFFE8D0][Math.floor(rand() * 3) % 3];
      g.put(x, y, tint);
      if (rand() < 0.5) for (const [dx, dy] of [[-1, 0], [1, 0], [0, -1], [0, 1]]) g.put(x + dx, y + dy, tint, 0.5);
    }
  }
  sky.glow(W * 0.57, H * 0.12, 22 + W / 50, 0xD8C8FF, 0.28, 0.35); sky.rect(W * 0.57 - 3, H * 0.12 - 1, 6, 2, 0xF0EAFF, 0.6);
  const mx = W * 0.18, my = Math.max(14, H * 0.12);
  sky.disc(mx, my, 5 + W / 220, 0x6E5A8C); sky.disc(mx - 1.5, my - 1, 3.6 + W / 300, 0x9C86B8); sky.hline(mx - 10 - W / 150, my + 2, 20 + W / 75, 0xC8B8E0, 0.6);
  // a gas giant in the corner and the limb of a planet along the bottom: a floor to stand the station over
  const gr = H * 0.2, gx = W * 0.93, gyy = H * 0.14;
  fg.glow(gx, gyy, gr * 1.5, 0x5B6BD8, 0.25);
  fg.disc(gx, gyy, gr, 0x2F3A86);
  for (let band = 0; band < 9; band++) {
    const by0 = gyy - gr + (band + 0.5) * gr * 2 / 9;
    for (let dy = 0; dy < gr * 0.16; dy++) {
      const yy = by0 + dy, ch = Math.sqrt(Math.max(0, gr * gr - (yy - gyy) * (yy - gyy)));
      if (ch > 1) fg.rect(gx - ch, yy, ch * 2, 1, band % 2 ? 0x5A64B8 : 0x7A5AB0, 0.35);
    }
  }
  fg.disc(gx + gr * 0.5, gyy + gr * 0.35, gr * 0.9, 0x050A1F, 0.3);
  for (let k = 0; k < 200; k++) { const a = k / 200 * Math.PI * 2, rx = gr * 1.7 * Math.cos(a), ry = gr * 0.32 * Math.sin(a); if (Math.sin(a) > 0 || Math.abs(Math.cos(a)) > 0.58) fg.put(gx + rx, gyy + ry - gr * 0.25, 0xB4C4F0, 0.55); }
  const R = W * 0.95, pcx = W * 0.4, ptop = H * 0.925, pcy = ptop + R;
  for (let x = 0; x < W; x++) {
    const dx = x - pcx, yt = pcy - Math.sqrt(Math.max(0, R * R - dx * dx));
    if (yt >= H) continue;
    fg.rect(x, yt, 1, H - yt, 0x0A1230);
    fg.rect(x, yt, 1, 2, 0x7DD3FC, 0.55); fg.rect(x, yt + 2, 1, 3, 0x2E5A9E, 0.6);
    fg.rect(x, yt + 6, 1, 2, 0x1E3A6E, 0.5);
    if ((x * 7) % 11 < 2) fg.put(x, yt + 10, 0x2E5A9E, 0.3);
  }
  // the station truss, the airlock, the east beacon, a solar wing
  const ty = P.yv - 14, x0 = P.gx + 16, x1 = P.vx1 + 16;
  fg.rect(x0, ty, x1 - x0, 1, METAL_L); fg.rect(x0, ty + 4, x1 - x0, 1, METAL);
  for (let x = x0, k = 0; x < x1; x += 4, k++) {
    fg.put(x + (k % 2 === 0 ? 0 : 3), ty + 1, METAL_D); fg.put(x + 1, ty + 2, METAL_D); fg.put(x + 2, ty + 2, METAL_D); fg.put(x + (k % 2 === 0 ? 3 : 0), ty + 3, METAL_D);
  }
  for (let x = x0 + 20; x < x1; x += 46) { fg.put(x, ty + 2, 0xFFFFFF, 0.45); lights.push({ x, y: ty + 2, r: 7, c: 0xE0F2FE, a: 0.45, kind: 'beat', night: false, ph: x * 0.3 }); }
  for (let x = x0; x < x1; x++) fg.put(x, ty + 6 + Math.trunc(1.5 + 1.5 * Math.sin(x / 40)), METAL_D, 0.3);
  drawSolar(fg, x1 - 26, ty - 16);
  stamp(env, fg, P.gx, P.yv, 120, (c, cx, L) => drawAirlock(c, cx, L), lights);
  fg.rect(x1 + 2, ty - 2, 4, 10, METAL); fg.disc(x1 + 4, ty - 4, 3, METAL_L); fg.put(x1 + 4, ty - 4, 0xE0F2FE);
  lights.push({ x: x1 + 4, y: ty - 4, r: 12, c: 0xE0F2FE, a: 0.6, kind: 'beat', night: false, ph: 2 });
  // the lane of faint guide lights out into the field, along the road
  const q = P.verts;
  for (let i = 1; i < q.length; i++) {
    const A = q[i - 1], B = q[i], len = Math.hypot(B.x - A.x, B.y - A.y);
    for (let d = 0; d < len; d += 12) { const f = d / len; fg.rect(A.x + (B.x - A.x) * f, A.y + (B.y - A.y) * f + 4, 2, 1, 0x7DD3FC, 0.4); }
  }
  // drifting debris and small rocks between the places
  const near = (px, py) => {
    if (py > P.yv - 60 && py < P.yv + 24 && px > P.gx - 40 && px < x1 + 40) return true;
    for (const k of Object.keys(P.kinds)) { const pl = P.kinds[k]; if (Math.abs(pl.x - px) < 70 && py > pl.y - 54 && py < pl.y + 10) return true; }
    return false;
  };
  for (let i = 0, nr = Math.round(W * H / 3500); i < nr; i++) {
    const x = rand() * W, y = rand() * H, r = 0.8 + rand() * 1.6;
    if (near(x, y)) continue;
    fg.disc(x, y, r, 0x4A4E5C); fg.put(x - 1, y - 1, 0x7A7E8C);
  }
  Object.entries(P.kinds).sort((A, B) => A[1].y - B[1].y).forEach(([kind, pl]) => stamp(env, fg, pl.x, pl.y, 120, (c, cx, L) => PLACES[kind](c, cx, L, rand), lights));
  return { bg: 0x02030A, sky, fg, lights, groups };
}

const skin = {
  id: 'space', name: 'Space station', accent: [125, 211, 252],
  fixedPhase: 'night',
  placeW: { other: 16, read: 82, edit: 90, run: 92, web: 66, think: 84, talk: 62 },
  fp: [14, 16, 22, 18, 18], hallFoot: 48, chimney: { x: 0, y: -39 }, bld: [-12, -14], chestDy: 6, smokePeriod: 9, lootSeconds: 45,
  actorSize: [26, 18], actorAnchor: [13, 9], lootPose: 'rest', sitPose: 'sit',
  laneDy: (role, idx) => -8 - (idx % 3) * 2.6,
  tally: P => ({ x: P.gx + 3, y: P.yv - 41 }),
  look(a, cape, idle, work) {
    const h = fnv(a.id), tunic = arr2i(BOT_COLOR[a.provider] || BOT_COLOR.other);
    const L = { tunic, cape, idle, work, style: (h >>> 8) % 5 };
    L.key = `${tunic}|${cape}|${idle ? 1 : 0}|${work || '-'}|${L.style % 3}`;
    return L;
  },
  actor(env, pose, look) {
    const c = new Px(env, 26, 18);
    if (look.idle) { const pod = new Px(env, 18, 14); drawPod(pod, pose, look); c.blit(pod, 4, 2); } else drawShip(c, pose, look);
    c.outline(INK); return c.cv;
  },
  building(env, tier, color, variant, back) {
    const [w, h] = BPX[tier], c = new Px(env, w + 2, h + 2);
    drawModule(c, tier, color, variant); c.outline(INK);
    if (back) { c.g.globalCompositeOperation = 'source-atop'; c.g.fillStyle = css(0x050A1F); c.g.globalAlpha = 0.25; c.g.fillRect(0, 0, c.w, c.h); c.g.globalAlpha = 1; c.g.globalCompositeOperation = 'source-over'; }
    return c.cv;
  },
  hall(env, color) { const c = new Px(env, 50, 40); drawArm(c, color); return c.cv; },
  flag: (env, kind) => flagCanvas(env, kind, 0x0E1830, 0xBFE6F5),
  chest(env) {
    const c = new Px(env, 13, 10);
    c.rect(1, 1, 11, 8, 0x9AA3B5); c.rect(1, 1, 11, 1, 0xC8D0DC); c.rect(1, 8, 11, 1, 0x5E6678); c.rect(1, 1, 1, 8, 0xB5BDCB); c.rect(11, 1, 1, 8, 0x6E7688);
    for (let k = 0; k < 3; k++) c.vline(3 + k * 3, 3, 4, 0x6E7688);
    c.rect(9, 3, 2, 2, 0xE5E7EB); c.outline(INK); return c.cv;
  },
  signal(env) {
    // the beacon: an amber lamp on a short mast, with rays (only ever shown while an agent needs you)
    const c = new Px(env, 16, 16), am = 0xFFB020;
    c.glow(8, 7, 8, am, 0.4); c.disc(8, 7, 3.4, am); c.disc(7.4, 6.4, 1.3, mixc(am, 0xFFFFFF, 0.6));
    for (const [dx, dy] of [[0, -6], [0, 6], [-6, 0], [6, 0]]) c.put(8 + dx, 7 + dy, am, 0.9);
    c.rect(7, 11, 2, 4, 0x6E7688); return c.cv;
  },
  smoke(env) { const c = new Px(env, 10, 10); c.disc(5, 5, 3, 0xC8D8F0, 0.35); c.disc(3.5, 4, 2, 0xE0EAF8, 0.3); return c.cv; },
  spark: env => sparkCanvas(env, 0xE0F2FE),
  buildScene,
  skyFx(ctx, s, env, phase, scn) {
    const { u } = s, { t } = env, rest = env.rest || 0;
    scn.groups.forEach((g, i) => {
      ctx.globalAlpha = 0.35 + 0.65 * (0.5 + 0.5 * Math.sin(t * (0.7 + i * 0.45) / (1 + rest) + i * 2.3));
      ctx.drawImage(g.cv, 0, 0, g.w * u, g.h * u);
    });
    ctx.globalAlpha = 1;
    const P = s.plan, c = (t % 38) / 1.8;
    if (c < 1) {
      const x = P.W * u * (0.85 - 0.45 * c), y = P.H * u * (0.05 + 0.3 * c);
      const g = ctx.createLinearGradient(x, y, x + 60 * u, y - 18 * u);
      g.addColorStop(0, `rgba(224, 242, 254, ${(0.8 * (1 - c)).toFixed(2)})`); g.addColorStop(1, 'rgba(224, 242, 254, 0)');
      ctx.strokeStyle = g; ctx.lineWidth = Math.max(1, u); ctx.beginPath(); ctx.moveTo(x, y); ctx.lineTo(x + 60 * u, y - 18 * u); ctx.stroke();
    }
  },
  fgFx(ctx, s, env) {
    const { u, plan } = s, { t } = env, rest = env.rest || 0;
    // dust motes drifting across at three depths
    for (let i = 0; i < 40; i++) {
      const dpt = 1 + (i % 3), sp = (2 + dpt * 3) * (1 - 0.6 * rest);
      const x = (((i * 97.3) - t * sp) % (plan.W + 20) + plan.W + 20) % (plan.W + 20), y = (i * 53.1) % plan.H;
      ctx.fillStyle = `rgba(200, 220, 255, ${0.15 + 0.1 * dpt})`;
      ctx.fillRect(Math.round(x) * u, Math.round(y) * u, u, u);
    }
  },
};
export default makeWorld(skin);
export { skin };
