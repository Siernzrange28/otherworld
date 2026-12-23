// VILLAGE: agents are adventurers on a journey. Home is the village behind the gate: a hall per computer and a building for every
// agent (a tent, cottage, house, hall or keep: it grows with the work the agent has done). A working agent walks the road out
// to the place of what it is doing (camp, library, forge, arena, watchtower, shrine, tavern) with a flag of the kind over its
// head; a done one comes home carrying a chest that waits at its door under a green check; a failed one is home, perfectly
// still, with a broken shield and a rose x; one that needs you waits at the gate holding up the amber scroll; one with
// nothing to do strolls. Day, dusk and night follow the sun; torches, hearths and the shrine crystal flare with the music; a
// tap sends sparks and the village hops.
import { Px, makeWorld, tint, css, sc, mixc, arr2i, fnv, WINDOW, flagCanvas, sparkCanvas, stamp, paintRoad, BOT_COLOR, rng, clamp } from './journey.js';

const INK = 0x14100E;
const HAIRS = [0x4A2E1E, 0x1E1A1C, 0xD8D1B7, 0x8C3B22, 0xE4DED0, 0x6C4B8E, 0x3F7F8C, 0xB9602B];
const SKINS = [[0xF0C494, 0xC99567], [0xF7DCC0, 0xD6A985], [0xD9A066, 0xB07A44], [0xA9713F, 0x855428], [0x7A4A2A, 0x5C3419], [0xC8A06A, 0x9E7C48]];
const PANTS = 0x3C3852, BOOTS = 0x3A2618, BELT = 0x5C3A1E, BUCKLE = 0xE6D088;
const STEEL = 0xD3D9E0, STEEL_D = 0x7D8794, WOOD = 0x8B5A2B, WOOD_D = 0x5E3B1C;

// ---------- the adventurer: 16 x 24 art pixels, facing right ----------
function drawHero(c, pose, look) {
  const idle = look.idle;
  const tone = x => idle ? sc(mixc(x, 0xA9AFBA, 0.22), 0.95) : x;
  const tunic = tone(look.tunic), tunicShade = tone(sc(look.tunic, 0.68));
  const cape = tone(look.cape), capeShade = tone(sc(look.cape, 0.62));
  const hair = HAIRS[look.hair % 8], sk = SKINS[look.skin % 6], skin = sk[0], skinShade = sk[1];
  const pants = tone(PANTS), boots = tone(BOOTS), belt = tone(BELT);
  const ox = 2, oy = 2;
  let drop = 0;
  if (pose === 'sit' || pose === 'rest') drop = 4;
  else if (pose === 'limpA' || pose === 'limpB') drop = 1;
  const working = pose === 'workA' || pose === 'workB';
  if (look.work === 'think' && working) drop = 3;
  const bob = (pose === 'walkB' || pose === 'runB' || pose === 'carryB') ? 1 : 0;
  const y0 = oy + drop + bob;
  const leg = (x, y, len) => { c.rect(ox + x, y, 2, len, pants); c.rect(ox + x, y + len, 3, 1, boots); };
  const legTop = y0 + 13;
  switch (pose) {
    case 'sit': case 'rest':
      c.rect(ox + 3, legTop, 6, 2, pants); c.rect(ox + 8, legTop + 1, 2, 2, pants); c.rect(ox + 9, legTop + 2, 3, 1, boots); break;
    case 'walkA': case 'carryA': case 'limpA':
      leg(3, legTop, 4); c.rect(ox + 7, legTop, 2, 3, pants); c.rect(ox + 8, legTop + 3, 3, 1, boots); break;
    case 'walkB': case 'carryB': case 'limpB':
      c.rect(ox + 3, legTop, 2, 3, pants); c.rect(ox + 2, legTop + 3, 3, 1, boots); leg(6, legTop, 4); break;
    case 'runA':
      c.rect(ox + 2, legTop, 2, 2, pants); c.rect(ox + 1, legTop + 2, 2, 2, pants); c.rect(ox + 0, legTop + 4, 3, 1, boots);
      c.rect(ox + 7, legTop, 2, 2, pants); c.rect(ox + 8, legTop + 2, 2, 1, pants); c.rect(ox + 9, legTop + 2, 3, 1, boots); break;
    case 'runB':
      leg(4, legTop, 3); c.rect(ox + 6, legTop, 2, 2, pants); c.rect(ox + 7, legTop + 1, 3, 1, boots); break;
    default:
      if (look.work === 'think' && working) { c.rect(ox + 3, legTop, 7, 2, pants); c.rect(ox + 2, legTop + 1, 2, 1, boots); }
      else { leg(3, legTop, 4); leg(6, legTop, 4); }
  }
  if (pose === 'runA' || pose === 'runB') {
    c.rect(ox + 1, y0 + 7, 2, 5, cape); c.rect(ox + 0, y0 + 8, 1, 3, capeShade); c.rect(ox - 1, y0 + 8, 2, 2, cape);
  } else {
    switch ((look.style + look.trim) % 3) {
      case 0: c.rect(ox + 0, y0 + 7, 3, 4, cape); c.rect(ox + 0, y0 + 8, 1, 3, capeShade); break;
      case 1: c.rect(ox + 0, y0 + 7, 3, 8, cape); c.rect(ox + 0, y0 + 8, 1, 7, capeShade); break;
      default: c.rect(ox - 1, y0 + 7, 4, 7, cape); c.rect(ox - 1, y0 + 8, 1, 6, capeShade); c.erase(ox + 0, y0 + 12); c.erase(ox + 0, y0 + 13);
    }
  }
  c.rect(ox + 3, y0 + 7, 6, 6, tunic); c.rect(ox + 3, y0 + 7, 1, 6, tunicShade);
  c.rect(ox + 3, y0 + 10, 6, 1, belt); c.put(ox + 6, y0 + 10, tone(BUCKLE)); c.rect(ox + 3, y0 + 12, 6, 1, tunicShade);
  const lightT = (((look.tunic >> 16) & 255) + ((look.tunic >> 8) & 255) + (look.tunic & 255)) / 765 > 0.55;
  const trimC = lightT ? tone(PANTS) : tone(mixc(look.tunic, 0xFFFFFF, 0.6));
  switch (look.trim % 4) {
    case 1: c.rect(ox + 4, y0 + 7, 1, 5, trimC); break;
    case 2: c.rect(ox + 4, y0 + 8, 2, 2, trimC); break;
    case 3: c.rect(ox + 3, y0 + 7, 2, 1, trimC); c.rect(ox + 4, y0 + 8, 2, 1, trimC); c.rect(ox + 5, y0 + 9, 2, 1, trimC); break;
  }
  c.rect(ox + 3, y0 + 1, 6, 6, skin);
  const st = look.style % 5;
  if (st === 2) c.rect(ox + 3, y0 + 0, 6, 1, hair, 0.55);
  else if (st === 4) {
    c.rect(ox + 3, y0 + 0, 6, 2, hair); c.rect(ox + 2, y0 + 1, 2, 3, hair);
    c.put(ox + 3, y0 - 1, hair); c.put(ox + 5, y0 - 1, hair); c.put(ox + 7, y0 - 1, hair);
  } else {
    c.rect(ox + 3, y0 + 0, 6, 2, hair); c.rect(ox + 2, y0 + 1, 2, 4, hair); c.rect(ox + 4, y0 - 1, 4, 1, hair);
    if (st === 1) c.rect(ox + 1, y0 + 2, 2, 6, hair);
    if (st === 3) { c.rect(ox + 0, y0 + 0, 3, 3, hair); c.put(ox + 1, y0 - 1, hair); }
  }
  c.put(ox + 7, y0 + 3, INK); c.put(ox + 9, y0 + 4, skin); c.rect(ox + 4, y0 + 6, 4, 1, skinShade);
  switch (look.hat) {
    case 1: c.rect(ox + 3, y0 + 0, 6, 2, tunicShade); c.rect(ox + 2, y0 + 1, 2, 5, tunicShade); c.rect(ox + 4, y0 - 1, 4, 1, tunicShade); break;
    case 2:
      c.rect(ox + 4, y0 - 1, 4, 1, tone(STEEL)); c.rect(ox + 3, y0 + 0, 6, 1, tone(STEEL));
      c.rect(ox + 2, y0 + 1, 8, 1, tone(STEEL_D)); c.rect(ox + 2, y0 + 2, 1, 3, tone(STEEL_D));
      c.rect(ox + 7, y0 + 2, 2, 1, INK); c.put(ox + 5, y0 - 1, tunic); c.put(ox + 6, y0 - 1, tunic); break;
    case 3:
      c.rect(ox + 3, y0 + 0, 6, 1, tone(sc(cape, 0.8))); c.rect(ox + 4, y0 - 1, 4, 1, tone(sc(cape, 0.8)));
      c.rect(ox + 1, y0 + 1, 2, 1, tone(0xF2EAD3)); c.rect(ox + 1, y0 - 1, 1, 2, tone(0xF2EAD3)); break;
    case 4: {
      const metal = tone(0xB7C8DE);
      c.rect(ox + 3, y0 + 0, 6, 1, metal); c.rect(ox + 3, y0 - 1, 2, 1, metal); c.rect(ox + 7, y0 - 1, 2, 1, metal);
      c.erase(ox + 5, y0 - 1); c.erase(ox + 6, y0 - 1); c.put(ox + 6, y0 + 0, tunic); break;
    }
    case 5:
      c.rect(ox + 3, y0 + 1, 6, 1, cape); c.put(ox + 2, y0 + 2, cape); c.put(ox + 1, y0 + 3, capeShade);
      if (st === 4) { c.put(ox + 4, y0 - 1, hair); c.put(ox + 7, y0 - 1, hair); } break;
  }
  if (look.hat >= 3) {
    if (st === 1) c.rect(ox + 1, y0 + 3, 2, 5, hair);
    if (st === 3) c.rect(ox + 0, y0 + 1, 2, 2, hair);
  }
  const arm = tunic, hand = skin, handAt = (x, y) => c.put(ox + x, y0 + y, hand);
  switch (pose) {
    case 'stand': case 'walkA': case 'walkB': case 'sit': c.rect(ox + 6, y0 + 8, 2, 3, arm); handAt(7, 11); break;
    case 'runA': case 'runB': c.rect(ox + 7, y0 + 8, 2, 2, arm); handAt(9, 9); break;
    case 'talkA': c.rect(ox + 7, y0 + 7, 2, 2, arm); c.rect(ox + 9, y0 + 5, 1, 2, hand); break;
    case 'talkB': c.rect(ox + 7, y0 + 8, 2, 2, arm); handAt(9, 8); break;
    case 'rest': c.rect(ox + 6, y0 + 8, 2, 3, arm); handAt(8, 11); break;
    case 'hold': c.rect(ox + 7, y0 + 4, 2, 4, arm); c.rect(ox + 8, y0 + 2, 2, 2, hand); break;
    case 'carryA': case 'carryB':
      c.rect(ox + 7, y0 + 8, 3, 2, arm);
      c.rect(ox + 8, y0 + 8, 6, 5, WOOD); c.rect(ox + 8, y0 + 8, 6, 1, WOOD_D);
      c.rect(ox + 8, y0 + 10, 6, 1, 0xD9BC62); c.put(ox + 11, y0 + 11, 0xF2DA7E); break;
    case 'limpA': case 'limpB':
      c.rect(ox + 6, y0 + 8, 2, 3, arm);
      c.rect(ox + 8, y0 + 7, 4, 6, STEEL_D); c.rect(ox + 9, y0 + 8, 2, 4, sc(STEEL, 0.8));
      c.erase(ox + 10, y0 + 9); c.erase(ox + 9, y0 + 10); c.erase(ox + 10, y0 + 11);
      c.put(ox + 7, y0 + 6, 0x6D6A75); break;
    default: drawWork(c, look.work || 'other', pose === 'workA' ? 0 : 1, ox, y0, arm, hand);
  }
}
function drawWork(c, kind, f, ox, y0, arm, hand) {
  switch (kind) {
    case 'read':
      c.rect(ox + 7, y0 + 8, 2, 2, arm); c.rect(ox + 8, y0 + 7, 5, 4, 0x7A3B2A);
      c.rect(ox + 8, y0 + 7, 2, 3, 0xF2EAD3); c.rect(ox + 11, y0 + 7, 2, 3, 0xF2EAD3);
      if (f === 1) c.rect(ox + 10, y0 + 6, 2, 3, 0xFFFFFF);
      c.put(ox + 8, y0 + 8, 0x9AA3B5); c.put(ox + 12, y0 + 8, 0x9AA3B5); break;
    case 'edit':
      if (f === 0) { c.rect(ox + 7, y0 + 5, 2, 4, arm); c.put(ox + 8, y0 + 4, hand); c.rect(ox + 8, y0 + 0, 1, 5, WOOD); c.rect(ox + 7, y0 - 1, 4, 2, STEEL_D); }
      else { c.rect(ox + 7, y0 + 8, 3, 2, arm); c.put(ox + 10, y0 + 9, hand); c.rect(ox + 10, y0 + 9, 4, 1, WOOD); c.rect(ox + 13, y0 + 8, 2, 3, STEEL_D); }
      break;
    case 'run':
      if (f === 0) { c.rect(ox + 7, y0 + 6, 2, 3, arm); c.put(ox + 8, y0 + 5, hand); c.rect(ox + 9, y0 - 1, 1, 6, STEEL); c.rect(ox + 8, y0 + 4, 3, 1, 0xC9A04A); }
      else { c.rect(ox + 7, y0 + 8, 3, 2, arm); c.put(ox + 10, y0 + 8, hand); c.rect(ox + 11, y0 + 8, 4, 1, STEEL); c.rect(ox + 10, y0 + 7, 1, 3, 0xC9A04A); }
      break;
    case 'web': {
      const l = f === 0 ? 0 : 1;
      c.rect(ox + 7, y0 + 5 + l, 2, 3, arm); c.rect(ox + 8, y0 + 3 + l, 5, 2, 0xB0884A); c.rect(ox + 12, y0 + 2 + l, 2, 3, 0x6E5226); c.put(ox + 13, y0 + 3 + l, 0xBFE6F5);
      break;
    }
    case 'think':
      c.rect(ox + 7, y0 + 8, 2, 2, arm); c.rect(ox + 8, y0 + 6, 2, 3, hand); if (f === 1) c.rect(ox + 8, y0 + 5, 2, 1, hand); break;
    case 'talk':
      if (f === 0) { c.rect(ox + 7, y0 + 6, 2, 3, arm); c.rect(ox + 8, y0 + 4, 3, 3, 0xC9A04A); c.rect(ox + 8, y0 + 4, 3, 1, 0xFFF6DA); }
      else { c.rect(ox + 7, y0 + 8, 2, 2, arm); c.rect(ox + 9, y0 + 8, 3, 3, 0xC9A04A); c.rect(ox + 9, y0 + 8, 3, 1, 0xFFF6DA); }
      break;
    default: c.rect(ox + 7, y0 + 9, 3, 2, arm); c.put(ox + 10, y0 + 10 - f, hand);
  }
}

// ---------- buildings and halls ----------
const BPX = [[16, 13], [20, 18], [24, 24], [28, 30], [32, 38]];
function windowAt(c, t, x, y, w = 2, h = 2, L) {
  if (t.lit) { c.rect(x, y, w, h, WINDOW); if (L) L(x + w / 2, y + h / 2, Math.max(w, h) * 2.4 + 5, WINDOW, 0.22, 'steady', true); }
  else { c.rect(x, y, w, h, 0x2A3242); c.put(x, y, 0x6B88A8); }
}
function drawBuilding(c, tier, color, variant, t) {
  const ox = 1, oy = 1;
  const roofs = [[0xB5452E, 0x8A3222], [0x4F6378, 0x3A4A5C], [0xC9A24B, 0x9A8048], [0x3E7A4A, 0x2E5C38]];
  const roof = t.c(roofs[variant % 4][0]), roofD = t.c(roofs[variant % 4][1]);
  const plaster = t.c(variant % 2 === 0 ? 0xE8D8B8 : 0xDCCBAA), timber = t.c(0x6B4423);
  const stone = t.c(0x9AA0A8), stoneL = t.c(0xC2C7CC), stoneD = t.c(0x6E747C), banner = color;
  const win = (x, y, w, h) => windowAt(c, t, x, y, w, h);
  switch (tier) {
    case 0: {
      const canvas = t.c(mixc(color, 0xF2EAD3, 0.45)), shade = t.c(mixc(color, 0x6B5A44, 0.35));
      for (let k = 0; k < 10; k++) c.rect(ox + 7 - Math.trunc(k * 7 / 10), oy + 2 + k, 2 + Math.trunc(k * 14 / 10), 1, k % 3 === 0 ? shade : canvas);
      c.rect(ox + 6, oy + 7, 3, 5, t.c(0x3A2A1E)); c.vline(ox + 7, oy - 1, 3, timber); c.rect(ox + 8, oy - 1, 3, 2, banner); c.hline(ox, oy + 12, 16, t.c(0x6B4423));
      break;
    }
    case 1:
      c.rect(ox + 2, oy + 8, 16, 10, plaster); c.vline(ox + 2, oy + 8, 10, timber); c.vline(ox + 17, oy + 8, 10, timber); c.hline(ox + 2, oy + 8, 16, timber);
      for (let k = 0; k < 8; k++) c.rect(ox + 1 + k, oy + 7 - k, 18 - 2 * k, 1, k % 2 === 0 ? roof : roofD);
      c.rect(ox, oy + 7, 20, 1, roofD); c.rect(ox + 11, oy + 12, 4, 6, t.c(0x5E3B1C)); win(ox + 5, oy + 11, 3, 3);
      c.rect(ox + 14, oy + 1, 2, 4, stone); c.rect(ox + 3, oy + 16, 2, 2, banner); break;
    case 2:
      c.rect(ox + 2, oy + 9, 20, 15, plaster); c.rect(ox + 2, oy + 9, 20, 1, timber); c.rect(ox + 2, oy + 16, 20, 1, timber);
      c.vline(ox + 2, oy + 9, 15, timber); c.vline(ox + 21, oy + 9, 15, timber);
      for (let k = 0; k < 9; k++) c.rect(ox + k, oy + 8 - k, 24 - 2 * k, 1, k % 2 === 0 ? roof : roofD);
      c.rect(ox + 17, oy + 0, 3, 5, stone); win(ox + 5, oy + 11, 3, 3); win(ox + 15, oy + 11, 3, 3);
      c.put(ox + 4, oy + 11, banner); c.put(ox + 4, oy + 12, banner); c.put(ox + 18, oy + 11, banner); c.put(ox + 18, oy + 12, banner);
      win(ox + 5, oy + 18, 3, 3); c.rect(ox + 13, oy + 18, 5, 6, t.c(0x5E3B1C)); break;
    case 3:
      c.rect(ox + 2, oy + 18, 24, 12, stone); c.hline(ox + 2, oy + 18, 24, stoneL);
      for (let row = oy + 21; row < oy + 30; row += 3) c.hline(ox + 3, row, 22, stoneD, 0.5);
      c.rect(ox + 3, oy + 10, 22, 8, plaster);
      for (let k = 0; k < 5; k++) c.vline(ox + 3 + k * 5, oy + 10, 8, timber);
      for (let k = 0; k < 11; k++) c.rect(ox + k, oy + 9 - k, 28 - 2 * k, 1, k % 2 === 0 ? roof : roofD);
      win(ox + 6, oy + 12, 3, 4); win(ox + 19, oy + 12, 3, 4); win(ox + 6, oy + 22, 3, 3);
      c.rect(ox + 12, oy + 21, 6, 9, t.c(0x5E3B1C)); c.rect(ox + 13, oy + 20, 4, 1, t.c(0x5E3B1C));
      c.rect(ox + 13, oy + 3, 4, 7, banner); c.put(ox + 13, oy + 10, banner); c.put(ox + 16, oy + 10, banner); c.vline(ox + 13, oy + 3, 7, sc(banner, 0.7)); break;
    default:
      c.rect(ox + 4, oy + 12, 24, 26, stone); c.vline(ox + 4, oy + 12, 26, stoneL); c.vline(ox + 27, oy + 12, 26, stoneD);
      for (let row = oy + 15; row < oy + 38; row += 4) c.hline(ox + 5, row, 22, stoneD, 0.45);
      for (let k = 0; k < 4; k++) { c.rect(ox + 3 + k * 7, oy + 8, 5, 4, stone); c.hline(ox + 3 + k * 7, oy + 8, 5, stoneL); }
      c.rect(ox + 3, oy + 11, 26, 1, stoneD); win(ox + 9, oy + 16, 2, 4); win(ox + 21, oy + 16, 2, 4); win(ox + 15, oy + 22, 2, 4);
      c.rect(ox + 12, oy + 29, 8, 9, t.c(0x5E3B1C)); c.rect(ox + 13, oy + 28, 6, 1, t.c(0x5E3B1C));
      c.vline(ox + 16, oy - 1, 9, timber); c.rect(ox + 17, oy - 1, 8, 5, banner); c.rect(ox + 25, oy, 2, 3, banner); c.rect(ox + 17, oy + 3, 8, 1, sc(banner, 0.7));
  }
}
function drawHall(c, color, t) {
  c.rect(4, 22, 42, 17, t.c(0xB8A98A)); c.rect(4, 32, 42, 7, t.c(0x9AA0A8)); c.hline(4, 32, 42, t.c(0xC2C7CC));
  for (let k = 0; k < 4; k++) c.vline(5 + k * 13, 22, 10, t.c(0x6B4423));
  for (let k = 0; k < 16; k++) c.rect(2 + k, 21 - k, 46 - 2 * k, 1, t.c(k % 2 === 0 ? 0x5C4A6E : 0x4E3E60));
  c.rect(36, 2, 6, 12, t.c(0x8A8F96)); c.hline(36, 2, 6, t.c(0xB5BAC0));
  c.rect(21, 8, 9, 14, color); c.rect(21, 22, 4, 2, color); c.rect(26, 22, 4, 2, color); c.vline(21, 8, 14, sc(color, 0.7));
  c.rect(23, 11, 5, 5, mixc(color, 0xFFFFFF, 0.55)); c.hline(20, 7, 11, t.c(0x8B5A2B));
  c.rect(21, 30, 9, 9, t.c(0x5E3B1C)); c.vline(25, 30, 9, t.c(0x3E2614));
  windowAt(c, t, 9, 25, 4, 4); windowAt(c, t, 37, 25, 4, 4); windowAt(c, t, 10, 34, 3, 3); windowAt(c, t, 38, 34, 3, 3);
  c.outline(INK, 0.6);
}

// ---------- the places ----------
const torch = (c, t, x, y, L) => {
  c.rect(x, y, 1, 4, t.c(0x5E3B1C));
  if (t.lit) { c.rect(x - 1, y - 2, 3, 2, 0xFF7F45); c.put(x, y - 2, 0xFFC98A); c.put(x, y - 3, 0xFFF1C8); L(x, y - 1, 11, 0xFFA060, 0.5, 'fire', true); }
  else c.put(x, y - 1, 0xFF7F45);
};
const win = (c, t, x, y, w, h, L) => windowAt(c, t, x, y, w, h, L);
const PLACES = {
  other(c, cx, t, L) {
    c.vline(cx - 26, 30, 22, t.c(0x6B4423));
    c.rect(cx - 34, 31, 14, 4, t.c(0xA9743F)); c.rect(cx - 22, 37, 13, 4, t.c(0xA9743F)); c.put(cx - 34, 32, t.c(0x5E3B1C)); c.put(cx - 10, 38, t.c(0x5E3B1C));
    for (let k = 0; k < 12; k++) c.rect(cx + 6 + k, 50 - k, 25 - 2 * k, 1, t.c(k % 2 === 0 ? 0xD8C49A : 0xC9B080));
    c.rect(cx + 15, 44, 6, 6, t.c(0x5E4A30)); c.rect(cx - 6, 50, 12, 2, t.c(0x6E747C)); c.rect(cx - 4, 48, 2, 2, t.c(0x5E3B1C)); c.rect(cx + 2, 48, 2, 2, t.c(0x5E3B1C));
    c.rect(cx - 2, 45, 4, 4, 0xFF7A3C); c.rect(cx - 1, 43, 2, 3, 0xFFD27A); c.put(cx, 42, 0xFFF1C8);
    L(cx, 46, 20, 0xFF9A5A, 0.55, 'fire', false);
  },
  read(c, cx, t, L) {
    const stone = t.c(0xD8D2C4), shade = t.c(0xA8A194), roof = t.c(0x4F6378), roofL = t.c(0x6F86A0), x0 = cx - 36;
    c.rect(x0, 22, 72, 30, stone); c.rect(x0 - 2, 48, 76, 4, shade); c.hline(x0 - 2, 48, 76, stone);
    for (let k = 0; k < 10; k++) c.rect(x0 + k * 3 - 2, 21 - k, 76 - k * 6, 1, k === 0 ? roofL : roof);
    c.disc(cx, 12, 7, roof); c.rect(cx - 7, 12, 15, 1, roofL); c.vline(cx, 2, 4, t.c(0xB7C8DE));
    const books = [t.c(0x9B2C2C), t.c(0x2C5D9B), t.c(0x3E7A3A), t.c(0x7A5A2C), t.c(0x6A3A8A)];
    for (let k = 0; k < 6; k++) {
      const px = x0 + 4 + k * 12;
      c.rect(px, 24, 3, 24, t.c(0xF0EBDF)); c.vline(px + 2, 24, 24, shade);
      if (k < 5) {
        const wx = px + 5;
        if (t.lit) { c.rect(wx, 28, 5, 14, sc(WINDOW, 0.95)); L(wx + 2.5, 34, 12, WINDOW, 0.2, 'steady', true); } else c.rect(wx, 28, 5, 14, t.c(0x3A3040));
        for (let row = 0; row < 3; row++) for (let b = 0; b < 5; b++) c.vline(wx + b, 30 + row * 4, 3, books[(b + row) % 5]);
        c.hline(wx, 27, 5, stone);
      }
    }
    c.rect(cx - 4, 38, 8, 10, t.c(0x5E3B1C)); c.rect(cx - 3, 37, 6, 1, t.c(0x5E3B1C));
  },
  edit(c, cx, t, L) {
    const x0 = cx - 30, wood = t.c(0x7A4E26), dark = t.c(0x4E3218), stone = t.c(0x8A8F96);
    c.rect(x0, 28, 50, 24, wood);
    for (let k = 0; k < 5; k++) c.vline(x0 + 2 + k * 10, 28, 24, dark);
    c.hline(x0, 38, 50, dark);
    for (let k = 0; k < 9; k++) c.rect(x0 - 3 + k, 27 - k, 56 - 2 * k, 1, t.c(k % 2 === 0 ? 0x5A4A44 : 0x4E403A));
    c.rect(x0 + 36, 6, 9, 22, stone); c.hline(x0 + 36, 6, 9, t.c(0xB5BAC0));
    c.rect(x0 + 6, 40, 16, 12, 0x1A100C); c.rect(x0 + 8, 46, 12, 4, 0xE23A18); c.rect(x0 + 10, 44, 8, 2, 0xFFD9A0);   // red hot: with its own light on it, still not amber
    L(x0 + 14, 46, 26, 0xFF8A3C, 0.6, 'fire', false);
    c.rect(cx + 24, 46, 6, 6, t.c(0x6B4423)); c.rect(cx + 21, 42, 12, 4, t.c(0x3E434B)); c.rect(cx + 19, 42, 3, 2, t.c(0x3E434B)); c.hline(cx + 21, 42, 12, t.c(0x6E747C));
    win(c, t, x0 + 28, 32, 4, 3, L);
    for (let k = 0; k < 3; k++) c.vline(x0 + 26 + k * 3, 42, 9, t.c(0xC9D1DA));
    c.hline(x0 + 24, 44, 10, dark);
  },
  run(c, cx, t, L) {
    const stone = t.c(0xD9C9A8), shade = t.c(0xB3A27E), dark = t.c(0x7A6A4E), x0 = cx - 48;
    c.rect(x0, 20, 96, 32, stone); c.hline(x0, 20, 96, t.c(0xEDE2C8));
    for (let tier = 0; tier < 2; tier++) {
      const y = 23 + tier * 14;
      for (let k = 0; k < 10; k++) {
        const ax = x0 + 3 + k * 9;
        c.rect(ax, y + 2, 6, 10, tier === 1 && (k === 4 || k === 5) ? 0x241C1A : dark); c.rect(ax + 1, y + 1, 4, 1, dark);
        if (t.lit && tier === 0) c.rect(ax + 2, y + 5, 2, 3, WINDOW, 0.6);
      }
      c.hline(x0, y + 13, 96, shade);
    }
    [0x7C5CC4, 0x2F8F6A, 0x2C5D9B, 0x9B2C6A].forEach((color, k) => {
      const px = x0 + 8 + k * 26;
      c.vline(px, 8, 12, t.c(0x5E3B1C)); c.rect(px + 1, 8, 6, 4, t.c(color)); c.rect(px + 1, 12, 4, 1, t.c(color));
    });
    for (const dx of [-58, 54]) { c.vline(cx + dx, 42, 10, t.c(0x6B4423)); c.hline(cx + dx - 3, 45, 7, t.c(0x6B4423)); c.disc(cx + dx + 0.5, 40, 2.5, t.c(0xC9A47A)); }
    if (t.lit) L(cx, 30, 40, WINDOW, 0.12, 'steady', true);
  },
  web(c, cx, t, L) {
    const stone = t.c(0xA7ADB5), light = t.c(0xCDD2D8), dark = t.c(0x737A84);
    c.rect(cx - 8, 10, 16, 42, stone); c.vline(cx - 8, 10, 42, light); c.vline(cx + 7, 10, 42, dark);
    for (let row = 14; row < 52; row += 5) c.hline(cx - 7, row, 14, dark, 0.45);
    c.rect(cx - 12, 8, 24, 3, t.c(0x6B4423)); c.hline(cx - 12, 8, 24, t.c(0x8B5A2B));
    for (let k = 0; k < 8; k++) c.rect(cx - 11 + k, 7 - k, 22 - 2 * k, 1, t.c(0x8A3222));
    c.vline(cx, -1, 2, t.c(0xB7C8DE)); win(c, t, cx - 2, 18, 4, 5, L); win(c, t, cx - 2, 32, 4, 4, L);
    c.rect(cx - 3, 44, 6, 8, t.c(0x5E3B1C));
    c.rect(cx + 9, 5, 3, 3, t.lit ? 0xFF8A4C : t.c(0x5A5048));
    L(cx + 10, 6, 16, 0xFF8A4C, 0.5, 'fire', true);
  },
  think(c, cx, t, L) {
    const red = t.c(0xB5452E), dark = t.c(0x7A2A1A);
    c.rect(cx - 30, 22, 3, 30, red); c.rect(cx - 12, 22, 3, 30, red); c.rect(cx - 34, 20, 29, 3, red); c.rect(cx - 33, 25, 27, 2, dark); c.hline(cx - 34, 20, 29, t.c(0xD9654A));
    const x0 = cx - 4;
    c.rect(x0, 32, 34, 20, t.c(0xE8DCC8)); c.rect(x0 + 2, 34, 30, 18, t.c(0xD8CAB0));
    for (let k = 0; k < 8; k++) c.rect(x0 - 4 + k, 31 - k, 42 - 2 * k, 1, t.c(0x3E4E5E));
    c.rect(x0 - 5, 31, 44, 1, t.c(0x2E3A46)); c.rect(x0 + 13, 40, 8, 12, t.c(0x5E3B1C));
    const crystal = 0xC4B5FD;
    c.rect(x0 + 15, 10, 5, 8, crystal); c.rect(x0 + 16, 8, 3, 2, crystal); c.rect(x0 + 16, 18, 3, 2, crystal); c.vline(x0 + 16, 10, 7, 0xEDE7FF);
    L(x0 + 17, 14, 26, crystal, 0.6, 'beat', false);
    for (const lx of [cx - 22, x0 + 38]) { c.rect(lx, 44, 4, 8, t.c(0x9AA0A8)); c.rect(lx - 1, 42, 6, 2, t.c(0x7E848C)); if (t.lit) { c.rect(lx + 1, 45, 2, 2, WINDOW); L(lx + 2, 46, 8, WINDOW, 0.3, 'steady', true); } }
  },
  talk(c, cx, t, L) {
    const x0 = cx - 34, plaster = t.c(0xE8D8B8), timber = t.c(0x5E3B1C);
    c.rect(x0, 26, 68, 26, plaster);
    for (let k = 0; k < 7; k++) c.vline(x0 + k * 11, 26, 26, timber);
    c.hline(x0, 26, 68, timber); c.hline(x0, 38, 68, timber);
    for (let k = 0; k < 14; k++) c.rect(x0 - 4 + k, 25 - k, 76 - 2 * k, 1, t.c(k % 2 === 0 ? 0xC9A24B : 0xAE9150));
    c.rect(x0 + 50, 4, 7, 12, t.c(0x8A8F96));
    for (let k = 0; k < 5; k++) win(c, t, x0 + 4 + k * 11 + (k > 2 ? 2 : 0), 29, 4, 5, L);
    win(c, t, x0 + 4, 41, 5, 5, L); win(c, t, x0 + 56, 41, 5, 5, L);
    c.rect(cx - 5, 41, 10, 11, timber); c.rect(cx - 4, 42, 8, 10, t.c(0x7A4E26));
    c.hline(x0 + 64, 30, 10, timber); c.vline(x0 + 73, 30, 3, timber);
    c.rect(x0 + 69, 33, 9, 8, t.c(0x6B4423)); c.rect(x0 + 71, 35, 4, 4, t.c(0xD9BC62)); c.put(x0 + 75, 36, t.c(0xD9BC62));
    for (const bx of [x0 - 10, x0 - 4]) { c.rect(bx, 45, 6, 7, t.c(0x8B5A2B)); c.hline(bx, 47, 6, t.c(0x4E3218)); c.hline(bx, 50, 6, t.c(0x4E3218)); }
    torch(c, t, x0 + 66, 42, L);
  },
};
function drawGate(c, cx, t, L) {
  const stone = t.c(0x9AA0A8), light = t.c(0xC2C7CC), dark = t.c(0x6E747C), x0 = cx - 24;
  for (const tower of [x0, cx + 10]) {
    c.rect(tower, 16, 14, 36, stone); c.vline(tower, 16, 36, light); c.vline(tower + 13, 16, 36, dark);
    for (let k = 0; k < 3; k++) { c.rect(tower + k * 5, 13, 4, 3, stone); c.hline(tower + k * 5, 13, 4, light); }
    for (let row = 20; row < 52; row += 4) c.hline(tower + 1, row, 12, dark, 0.5);
    windowAt(c, t, tower + 5, 22, 3, 4, L);
  }
  c.rect(x0 + 14, 22, 20, 30, stone);
  const hole = t.lit ? 0x241C1A : t.c(0x3A2E2A);
  c.rect(x0 + 17, 30, 14, 22, hole); c.rect(x0 + 18, 28, 12, 2, hole);
  for (let px = x0 + 18; px < x0 + 31; px += 3) c.vline(px, 28, 4, t.c(0x5A5048));
  c.hline(x0 + 14, 22, 20, light);
  c.vline(x0 + 6, 4, 9, t.c(0x5E3B1C)); c.rect(x0 + 7, 4, 6, 4, t.c(0xE5E7EB)); c.rect(x0 + 13, 5, 2, 2, t.c(0xE5E7EB));
  torch(c, t, x0 + 15, 26, L); torch(c, t, x0 + 32, 26, L);
  c.rect(cx - 8, 2, 54, 17, t.c(0x6B4423)); c.rect(cx - 7, 3, 52, 15, t.c(0x3E2614)); c.hline(cx - 8, 2, 54, t.c(0x8B5A2B));
  c.vline(cx + 4, 19, 3, t.c(0x5E3B1C)); c.vline(cx + 36, 19, 3, t.c(0x5E3B1C));
}
function eastArch(c, cx, t, L) {
  const wood = t.c(0x8B5A2B), dark = t.c(0x5E3B1C);
  c.rect(cx - 10, 24, 3, 28, wood); c.rect(cx + 8, 24, 3, 28, wood); c.rect(cx - 12, 22, 25, 3, wood);
  c.hline(cx - 12, 22, 25, t.c(0xA9743F)); c.hline(cx - 12, 24, 25, dark);
  torch(c, t, cx - 9, 20, L); torch(c, t, cx + 9, 20, L);
}
function oak(c, t, x, base, r) {
  const h = 14 + Math.floor(r() * 6);
  c.rect(x, base - 6, 2, 6, t.c(0x6B4423));
  const cy = base - 6 - Math.floor(h / 3), rr = h / 2.4;
  c.disc(x + 1, cy, rr, t.c(0x2F7A3A)); c.disc(x - 1.5, cy + 1.5, rr * 0.7, t.c(0x2B6E35)); c.disc(x + 2.5, cy - 1.5, rr * 0.6, t.c(0x3E9446));
  c.put(x + 2, cy - 2, t.c(0x56AE52));
  if (t.phase === 'day' && r() < 0.3) { c.put(x - 1, cy + 1, 0xE14B4B); c.put(x + 3, cy, 0xE14B4B); }
}
function pine(c, t, x, base, height) {
  c.rect(x, base - 3, 2, 3, t.c(0x5A3A20));
  for (let k = 0; k < height; k++) { const half = Math.floor(k / height * 5) + 1; c.rect(x + 1 - half, base - 3 - height + k, half * 2, 1, t.c(k % 3 === 0 ? 0x2E6B3E : 0x24593A)); }
}
function bush(c, t, x, base) { c.disc(x, base - 2.5, 3, t.c(0x3E8A42)); c.disc(x + 3, base - 2, 2.4, t.c(0x347A3A)); c.put(x - 1, base - 4, t.c(0x5AAE52)); }

// ---------- the scene ----------
function buildScene(env, P, phase) {
  const t = tint(phase), { W, H, hy } = P, strip = P.layout === 'strip';
  const rand = rng(0.62), lights = [];
  const skyP = new Px(env, W, H), fg = new Px(env, W, H);
  // the sky: dithered, with stars by night, a sun by day, a moon by night
  const skyH = hy + 14;
  const [a, b, st] = phase === 'day' ? [0x4F97DE, 0xC4E7F7, 7] : phase === 'dusk' ? [0x2E3A78, 0xF4A26E, 8] : [0x050A1F, 0x1B2650, 6];
  skyP.ditherGradient(0, 0, W, skyH, a, b, st);
  skyP.rect(0, skyH, W, H - skyH, b);
  const clock = env.clock || { h: 21, m: 0 };
  const hrs = clock.h + clock.m / 60, f = clamp((hrs - 6) / 13);
  const stars = [];
  if (phase !== 'day') {
    const n = Math.round(W * hy / (phase === 'night' ? 200 : 900));
    for (let g = 0; g < 3; g++) stars.push(new Px(env, W, hy));
    for (let i = 0; i < n; i++) {
      const al = 0.35 + rand() * 0.65, x = Math.floor(rand() * W), y = Math.floor(1 + rand() * (hy - 3)), q = stars[i % 3];
      q.put(x, y, 0xFFFFFF, al * (phase === 'night' ? 1 : 0.6));
      if (al > 0.93) { for (const [dx, dy] of [[-1, 0], [1, 0], [0, -1], [0, 1]]) q.put(x + dx, y + dy, 0xBFD3FF, 0.5); }
    }
  }
  const sr = Math.max(3, Math.round(hy * 0.035));
  if (phase === 'day') {
    const x = W * (0.14 + 0.72 * f), y = hy * (0.78 - 0.6 * Math.sin(Math.PI * f));
    skyP.glow(x, y, sr * 5, 0xFFF7D6, 0.55); skyP.disc(x, y, sr, 0xFFF3B8); skyP.disc(x, y, sr * 0.7, 0xFFFDF0);
  } else if (phase === 'dusk') {
    const x = hrs < 12 ? W * 0.2 : W * 0.8, y = hy * 0.8;
    skyP.glow(x, y, sr * 6, 0xFF8A5C, 0.5); skyP.disc(x, y, sr * 1.2, 0xFFB08A);
  } else {
    const x = W * 0.78, y = hy * 0.22;
    skyP.glow(x, y, sr * 5, 0xDCE6FF, 0.25); skyP.disc(x, y, sr * 1.3, 0xF2F0E0); skyP.disc(x + sr * 0.5, y - sr * 0.4, sr * 1.1, mixc(0x050A1F, 0x1B2650, 0.2));
  }
  const clouds = [];
  if (phase !== 'night') {
    const cl = phase === 'day' ? 0xF7FBFF : 0xF9C3A6, sh = phase === 'day' ? 0xDCE8F2 : 0xC98A86;
    const nc = Math.max(3, Math.round(W / 190));
    for (let i = 0; i < nc; i++) {
      const len = Math.round((24 + rand() * 22) * Math.max(1, hy / 60)), hh = Math.max(4, Math.round(len * 0.14));
      const cp = new Px(env, len + 4, hh * 2 + 4);
      cp.rect(2, hh, len, hh, cl, 0.92); cp.rect(2 + len * 0.2, 0, len * 0.45, hh, cl, 0.92); cp.rect(5, hh * 2, len - 6, 1, sh, 0.92);
      clouds.push({ cv: cp.cv, x: rand() * W, y: hy * (0.12 + rand() * 0.4), v: 0.8 + rand() * 1.4 });
    }
  }
  // far mountains, then the forest hills
  const mh = Math.max(14, hy);
  let x = -20;
  fg.rect(0, hy - 3, W, 12, t.c(0x8DADC9));
  while (x < W + 40) {
    const ph = mh * (0.4 + rand() * 0.38), half = ph * (0.9 + rand() * 0.8), pk = hy - ph;
    for (let yy = Math.floor(pk); yy < hy; yy++) {
      const spread = (yy - pk) / ph * half;
      fg.rect(x - spread, yy, spread * 2 + 1, 1, t.c(0x8DADC9));
      if (yy < pk + Math.max(3, ph * 0.13)) fg.rect(x - spread, yy, spread * 2 + 1, 1, t.c(0xEEF3F8));
      else { fg.put(x + spread, yy, t.c(0x6F90AE)); fg.put(x + spread - 1, yy, t.c(0x7B9BB8)); }
    }
    x += half * (0.8 + rand() * 0.8);
  }
  const gy = hy + (strip ? 3 : 8), fk = Math.max(0.8, hy / 46);
  for (let xx = 0; xx < W; xx++) {
    const top = hy - 6 * fk + 4 * fk * Math.sin(xx / 37) + 3 * fk * Math.sin(xx / 13);
    fg.rect(xx, top, 1, gy - top + 2, t.c(0x4E8A4E));
  }
  for (let tx = 0; tx < W; tx += 4 + Math.floor(rand() * 5)) {
    const tall = (7 + rand() * 6) * fk, base = hy - 3 * fk + 4 * fk * Math.sin(tx / 37) + 3 * fk * Math.sin(tx / 13);
    const col = rand() < 0.5 ? t.c(0x2F6B3E) : t.c(0x376F38);
    for (let k = 0; k < tall; k++) { const half = Math.floor(k / tall * 3.5 * fk) + 1; fg.rect(tx - half, base - tall + k, half * 2 + 1, 1, col); }
    if (phase === 'night' && rand() < 0.05) fg.rect(tx, base - 1, 2, 1, WINDOW, 0.8);
  }
  // the meadow: dithered from hazy far to the near fields
  fg.ditherGradient(0, gy, W, H - gy, t.c(0x7DBE66), t.c(0x4A9040), 10);
  for (let i = 0, n = W * (H - gy) / 14; i < n; i++) {
    const px = Math.floor(rand() * W), py = gy + Math.floor(rand() * (H - gy));
    fg.put(px, py, t.c(rand() < 0.5 ? 0x4A9140 : 0x6CBF55));
  }
  if (phase === 'day') for (let i = 0, n = W * (H - gy) / 600; i < n; i++) fg.put(rand() * W, gy + 4 + rand() * (H - gy - 4), [0xF8F8F0, 0xF2A0C0, 0x8EC3EE][i % 3]);
  // the roads: the village street, the way out of the gate, the quest road
  const rim = t.c(0x8F6E46), face = t.c(0xB08A5A), speck = [t.c(0x9A774A), t.c(0xCDB28A)];
  const street = [{ x: P.gx - 70, y: P.yv + 4 }, { x: P.vx1 + 40, y: P.yv + 4 }];
  paintRoad(fg, street, 4.5, rim, face, speck, rand);
  const q = P.verts.map(v => ({ x: v.x, y: v.y + 1 }));
  paintRoad(fg, q, 4.5, rim, face, speck, rand);
  // the village wall behind the buildings, the gate and the arch
  const wx0 = P.gx + 24, wx1 = P.vx1 + 10, wy = P.yv - 11;
  fg.rect(wx0, wy, wx1 - wx0, 6, t.c(0x9AA0A8)); fg.hline(wx0, wy, wx1 - wx0, t.c(0xC2C7CC)); fg.hline(wx0, wy + 3, wx1 - wx0, t.c(0x7E848C));
  for (let bx = wx0, row = 0; bx < wx1; bx += 6, row++) fg.vline(bx, wy + 1 + (row % 2) * 2, 2, t.c(0x6E747C));
  for (let mx = wx0; mx < wx1; mx += 8) { fg.rect(mx, wy - 2, 4, 2, t.c(0x9AA0A8)); fg.hline(mx, wy - 2, 4, t.c(0xC2C7CC)); }
  // trees and fields: scattered where nothing stands
  const near = (px, py, pad) => {
    if (py > P.yv - 48 && py < P.yv + 34 && px > P.gx - 40 && px < P.vx1 + 34) return true;
    for (const k of Object.keys(P.kinds)) { const pl = P.kinds[k]; if (Math.abs(pl.x - px) < 50 + pad && py > pl.y - 60 && py < pl.y + 14) return true; }
    for (let i = 1; i < q.length; i++) {
      const A = q[i - 1], B = q[i], dx = B.x - A.x, dy = B.y - A.y, l2 = dx * dx + dy * dy || 1;
      const tt = clamp(((px - A.x) * dx + (py - A.y) * dy) / l2), ex = A.x + dx * tt - px, ey = A.y + dy * tt - py;
      if (ex * ex + ey * ey < (12 + pad) * (12 + pad)) return true;
    }
    return false;
  };
  const items = [];
  const nItems = Math.round(W * (H - gy) / (strip ? 700 : 1700));
  for (let i = 0; i < nItems; i++) {
    const px = Math.floor(rand() * W), py = Math.floor(gy + 8 + rand() * (H - gy - 8));
    if (near(px, py, 4)) continue;
    const r = rand();
    items.push({ x: px, y: py, k: r < 0.3 ? 'oak' : r < 0.55 ? 'pine' : r < 0.75 ? 'bush' : r < 0.9 ? 'rock' : 'fence' });
  }
  // trees behind the wall and in the west orchard
  if (!strip) for (let px = 12; px < W; px += 22 + Math.floor(rand() * 16)) { if (px > P.gx - 40 && px < P.vx1 + 20 && rand() < 0.8) continue; items.push({ x: px, y: P.yv - 14 - Math.floor(rand() * 26), k: rand() < 0.6 ? 'oak' : 'pine' }); }
  else for (let px = 10; px < P.gx - 30; px += 16) items.push({ x: px, y: P.yv - 6, k: 'oak' });
  items.sort((A, B) => A.y - B.y);
  for (const it of items) {
    switch (it.k) {
      case 'oak': oak(fg, t, it.x, it.y, rand); break;
      case 'pine': pine(fg, t, it.x, it.y, 12 + Math.floor(rand() * 8)); break;
      case 'bush': bush(fg, t, it.x, it.y); break;
      case 'rock': fg.rect(it.x, it.y - 2, 4, 2, t.c(0x8A8F96)); fg.hline(it.x, it.y - 2, 4, t.c(0xB5BAC0)); break;
      default: for (let k = 0; k < 4; k++) fg.vline(it.x + k * 5, it.y - 6, 6, t.c(0x8B5A2B)); fg.hline(it.x, it.y - 5, 16, t.c(0xA9743F)); fg.hline(it.x, it.y - 2, 16, t.c(0xA9743F));
    }
  }
  // a wheat field and the river under a bridge, along the quest road
  const roadY = xx => { for (let i = 1; i < q.length; i++) { const A = q[i - 1], B = q[i]; if ((xx - A.x) * (xx - B.x) <= 0 && Math.abs(B.x - A.x) > 1) return A.y + (B.y - A.y) * (xx - A.x) / (B.x - A.x); } return q[q.length - 1].y; };
  const ka = P.kinds, tallL = P.layout === 'tall';
  const rx = Math.round(tallL ? (ka.edit.x + ka.run.x) / 2 : (ka.run.x + ka.web.x) / 2), ry = roadY(rx);
  const riverTop = tallL ? P.yv + 40 : P.yv + 26;
  for (let yy = riverTop; yy < H; yy++) {
    const wv = 11 + Math.min(8, (yy - riverTop) / 30) + Math.sin(yy / 17) * 1.5, cxr = rx + Math.sin(yy / 23) * 2;
    if (Math.abs(yy - ry) < 5.5) continue;
    fg.rect(cxr - wv, yy, wv * 2, 1, t.c(0x3F7FC0));
    if ((yy * 7) % 9 < 2) fg.hline(cxr - wv + 3 + (yy * 13) % 12, yy, 3, t.c(0x8EC3EE), 0.7);
  }
  fg.rect(rx - 18, ry - 3, 36, 8, t.c(0x8B5A2B)); fg.hline(rx - 18, ry - 3, 36, t.c(0xA9743F)); fg.hline(rx - 18, ry + 4, 36, t.c(0x5E3B1C));
  for (let p = rx - 18; p <= rx + 16; p += 6) fg.vline(p, ry - 9, 6, t.c(0x5E3B1C));
  fg.hline(rx - 18, ry - 9, 36, t.c(0x6B4423));
  const wh = ka.read; if (wh) for (let fx = wh.x - 40; fx < wh.x + 44; fx += 2) { const hh = 4 + Math.floor(rand() * 3); fg.vline(fx, wh.y + 22 - hh, hh, t.c(rand() < 0.5 ? 0xD9BC62 : 0xC9A04A)); }
  // the gate and the east arch, the places (far ones first)
  stamp(env, fg, P.gx, P.yv, 120, (c, cx, L) => drawGate(c, cx, t, L), lights);
  stamp(env, fg, P.vx1 + 22, P.yv, 120, (c, cx, L) => eastArch(c, cx, t, L), lights);
  Object.entries(P.kinds).sort((A, B) => A[1].y - B[1].y).forEach(([kind, pl]) => stamp(env, fg, pl.x, pl.y, 120, (c, cx, L) => PLACES[kind](c, cx, t, L), lights));
  return { bg: 0x000000, sky: skyP, fg, lights, stars, clouds };
}

// ---------- the skin ----------
const HAT = { claude: [1, 3, 0], codex: [2, 5, 0], muse: [4, 3, 0], gemini: [5, 4, 0], grok: [1, 2, 0], other: [5, 0, 0] };
const skin = {
  id: 'quest', name: 'Village', accent: [167, 139, 250],
  placeW: { other: 70, read: 78, edit: 62, run: 98, web: 42, think: 74, talk: 80 },
  fp: [16, 20, 24, 28, 32], hallFoot: 48, chimney: { x: 13, y: -38 }, bld: [0, -4], chestDy: 0, smokePeriod: 7, lootSeconds: 45,
  actorSize: [16, 24], actorAnchor: [8, 22], lootPose: 'stand', sitPose: 'sit',
  laneDy: (role, idx) => role === 'quest' ? (idx % 2) * 0.5 : 0,
  tally: P => ({ x: P.gx + 3, y: P.yv - 41.5 }),
  look(a, cape, idle, work) {
    const h = fnv(a.id), ch = HAT[BOT_COLOR[a.provider] ? a.provider : 'other'];
    const tunic = arr2i(BOT_COLOR[a.provider] || BOT_COLOR.other);
    const L = { tunic, cape, hair: (h >>> 12) % 8, idle, work, skin: (h >>> 4) % 6, style: (h >>> 8) % 5, hat: ch[(h >>> 16) % 3], trim: (h >>> 20) % 4 };
    L.key = `${tunic}|${cape}|${L.hair}|${idle ? 1 : 0}|${work || '-'}|${L.skin}|${L.style}|${L.hat}|${L.trim}`;
    return L;
  },
  actor(env, pose, look) { const c = new Px(env, 16, 24); drawHero(c, pose, look); c.outline(INK); return c.cv; },
  building(env, tier, color, variant, back, phase) {
    const [w, h] = BPX[tier], c = new Px(env, w + 2, h + 2);
    drawBuilding(c, tier, color, variant, tint(phase)); c.outline(INK, 0.75);
    if (back) { c.g.globalCompositeOperation = 'source-atop'; c.g.fillStyle = css(0x1A2236); c.g.globalAlpha = phase === 'night' ? 0.12 : 0.16; c.g.fillRect(0, 0, c.w, c.h); c.g.globalAlpha = 1; c.g.globalCompositeOperation = 'source-over'; }
    return c.cv;
  },
  hall(env, color, phase) { const c = new Px(env, 50, 40); drawHall(c, color, tint(phase)); return c.cv; },
  flag: (env, kind) => flagCanvas(env, kind, 0x161A2A, 0xE8ECF4),
  chest(env) {
    const c = new Px(env, 13, 10);
    c.rect(1, 3, 11, 6, 0x8B5A2B); c.rect(1, 1, 11, 3, 0xA56A33); c.rect(2, 0, 9, 1, 0xA56A33); c.rect(1, 3, 11, 1, 0x5E3B1C);
    c.rect(1, 1, 1, 8, 0xCDB98A); c.rect(11, 1, 1, 8, 0xCDB98A); c.rect(5, 3, 3, 3, 0xE2CF8A); c.put(6, 4, 0x5E3B1C); c.rect(2, 8, 9, 1, 0x5E3B1C); c.put(3, 1, 0xFFE9A0);
    c.outline(INK); return c.cv;
  },
  signal(env) {
    // the scroll: amber parchment rolled at both ends with a dark "!" (amber, only ever shown while an agent needs you)
    const c = new Px(env, 16, 16), am = 0xFFB020;
    c.rect(4, 3, 8, 10, am); c.rect(3, 2, 10, 2, sc(am, 0.72)); c.rect(3, 12, 10, 2, sc(am, 0.72)); c.rect(4, 2, 8, 1, mixc(am, 0xFFFFFF, 0.35));
    c.rect(7, 5, 2, 4, 0x2A1A06); c.rect(7, 10, 2, 1, 0x2A1A06);
    for (let x = 3; x < 13; x++) { c.put(x, 1, INK); c.put(x, 14, INK); }
    for (let y = 2; y < 14; y++) { c.put(2, y, INK); c.put(13, y, INK); }
    return c.cv;
  },
  smoke(env) { const c = new Px(env, 10, 10); c.disc(5, 6, 3.2, 0xC9CED6, 0.55); c.disc(3.5, 4, 2.2, 0xDDE1E6, 0.5); c.disc(6.5, 3, 1.8, 0xE8EBEF, 0.45); return c.cv; },
  spark: env => sparkCanvas(env, 0xFFF3C4),
  buildScene,
  skyFx(ctx, s, env, phase, scn) {
    const { u } = s, { t } = env, rest = env.rest || 0;
    scn.stars.forEach((st, i) => {
      ctx.globalAlpha = 0.25 + 0.75 * (0.5 + 0.5 * Math.sin(t * (0.9 + i * 0.5) / (1 + rest) + i * 2.1));
      ctx.drawImage(st.cv, 0, 0, st.w * u, st.h * u);
    });
    ctx.globalAlpha = 1;
    for (const c of scn.clouds) {
      const span = s.plan.W + c.cv.width * 2, x = ((c.x + t * c.v * (1 - 0.6 * rest)) % span) - c.cv.width;
      ctx.drawImage(c.cv, Math.round(x) * u, Math.round(c.y) * u, c.cv.width * u, c.cv.height * u);
    }
    if (phase === 'night' && (t % 47) < 1.6) {
      const k = (t % 47) / 1.6, P = s.plan;
      ctx.strokeStyle = `rgba(255, 255, 255, ${(0.7 * (1 - k)).toFixed(2)})`; ctx.lineWidth = Math.max(1, u * 0.7);
      ctx.beginPath(); ctx.moveTo(P.W * u * (0.7 - 0.25 * k), P.hy * u * (0.12 + 0.25 * k)); ctx.lineTo(P.W * u * (0.7 - 0.25 * k) + 28 * u, P.hy * u * (0.12 + 0.25 * k) - 8 * u); ctx.stroke();
    }
  },
  fgFx(ctx, s, env, phase) {
    const { u, plan } = s, { t } = env, rest = env.rest || 0;
    if (plan.layout === 'strip') return;
    // by night fireflies drift in the meadow (pale green, never amber); by day a few birds cross the sky
    if (phase === 'night') {
      ctx.fillStyle = '#C4F59A';
      for (let i = 0; i < 18; i++) {
        const sx = (i * 137.5) % plan.W, sy = plan.hy + 20 + ((i * 71.3) % (plan.H - plan.hy - 30));
        const x = sx + Math.sin(t * 0.4 + i) * 9, y = sy + Math.cos(t * 0.5 + i * 1.3) * 5, a = 0.5 + 0.5 * Math.sin(t * 1.7 + i * 2);
        ctx.globalAlpha = a * (1 - 0.5 * rest); ctx.fillRect(Math.round(x) * u, Math.round(y) * u, u, u);
      }
      ctx.globalAlpha = 1;
    } else if (phase === 'day') {
      ctx.strokeStyle = '#33415C'; ctx.lineWidth = Math.max(1, u * 0.8);
      for (let i = 0; i < 4; i++) {
        const x = ((t * (7 + i * 2) * (1 - 0.6 * rest) + i * 300) % (plan.W + 60)) - 30, y = plan.hy * (0.3 + i * 0.1) + Math.sin(t + i) * 4, fl = Math.sin(t * 9 + i * 3) * 2;
        ctx.beginPath(); ctx.moveTo((x - 3) * u, (y + fl) * u); ctx.lineTo(x * u, y * u); ctx.lineTo((x + 3) * u, (y + fl) * u); ctx.stroke();
      }
    }
  },
};
export default makeWorld(skin);
export { skin };
