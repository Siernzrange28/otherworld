// A QR code from a short text (byte mode, error level L, up to 271 bytes): qr(text) -> { size, at(x, y) }. No library.

const SPEC = [null, [7, [19]], [10, [34]], [15, [55]], [20, [80]], [26, [108]], [18, [68, 68]], [20, [78, 78]], [24, [97, 97]], [30, [116, 116]], [18, [68, 68, 69, 69]]];
const ALIGN = [null, [], [6, 18], [6, 22], [6, 26], [6, 30], [6, 34], [6, 22, 38], [6, 24, 42], [6, 26, 46], [6, 28, 50]];
const EXP = new Uint8Array(512), LOG = new Uint8Array(256);
for (let i = 0, x = 1; i < 255; i++) { EXP[i] = EXP[i + 255] = x; LOG[x] = i; x = x << 1 ^ (x & 128 ? 0x11D : 0); }
const mul = (a, b) => (a && b ? EXP[LOG[a] + LOG[b]] : 0);

function ecc(data, n) {
  let g = [1];
  for (let i = 0; i < n; i++) { const q = new Array(g.length + 1).fill(0); g.forEach((c, j) => { q[j] ^= c; q[j + 1] ^= mul(c, EXP[i]); }); g = q; }
  const r = new Uint8Array(data.length + n); r.set(data);
  for (let i = 0; i < data.length; i++) { const f = r[i]; if (f) for (let j = 1; j < g.length; j++) r[i + j] ^= mul(g[j], f); }
  return r.slice(data.length);
}
const bch = (v, poly, bits) => { let r = v << bits; for (let i = 31 - Math.clz32(r); r && i >= bits; i = 31 - Math.clz32(r)) r ^= poly << (i - bits); return v << bits | r; };
const MASK = [(x, y) => (x + y) % 2, (x, y) => y % 2, x => x % 3, (x, y) => (x + y) % 3, (x, y) => (Math.floor(y / 2) + Math.floor(x / 3)) % 2,
  (x, y) => x * y % 2 + x * y % 3, (x, y) => (x * y % 2 + x * y % 3) % 2, (x, y) => ((x + y) % 2 + x * y % 3) % 2];

export function qr(text) {
  const bytes = new TextEncoder().encode(text);
  let v = 1;
  const room = q => SPEC[q][1].reduce((a, b) => a + b, 0) - (q > 9 ? 3 : 2);
  while (v < 10 && room(v) < bytes.length) v++;
  if (room(v) < bytes.length) throw new Error('too long for a QR code');
  // the bits: byte mode, length, data, padding
  const [ne, blocks] = SPEC[v], total = blocks.reduce((a, b) => a + b, 0), bits = [];
  const push = (val, n) => { for (let i = n - 1; i >= 0; i--) bits.push(val >> i & 1); };
  push(4, 4); push(bytes.length, v > 9 ? 16 : 8); bytes.forEach(b => push(b, 8));
  push(0, Math.min(4, total * 8 - bits.length)); while (bits.length % 8) bits.push(0);
  const data = new Uint8Array(total).fill(0);
  for (let i = 0; i < bits.length; i++) data[i >> 3] |= bits[i] << (7 - i % 8);
  for (let i = bits.length / 8, k = 0; i < total; i++, k++) data[i] = k % 2 ? 17 : 236;
  const D = []; let o = 0;
  for (const n of blocks) { D.push(data.slice(o, o + n)); o += n; }
  const E = D.map(d => ecc(d, ne)), out = [];
  for (let i = 0; i < Math.max(...blocks); i++) for (const d of D) if (i < d.length) out.push(d[i]);
  for (let i = 0; i < ne; i++) for (const e of E) out.push(e[i]);

  const N = v * 4 + 17, m = Array.from({ length: N }, () => new Int8Array(N).fill(-1));          // -1 free, 0 light, 1 dark
  const set = (x, y, d) => { if (x >= 0 && y >= 0 && x < N && y < N) m[y][x] = d ? 1 : 0; };
  for (const [fx, fy] of [[0, 0], [N - 7, 0], [0, N - 7]]) for (let y = -1; y < 8; y++) for (let x = -1; x < 8; x++) {
    const r = Math.max(Math.abs(x - 3), Math.abs(y - 3)); set(fx + x, fy + y, r !== 2 && r < 4);
  }
  const al = ALIGN[v], last = al.length - 1;
  al.forEach((ax, i) => al.forEach((ay, j) => {
    if ((i === 0 && j === 0) || (i === 0 && j === last) || (i === last && j === 0)) return;
    for (let y = -2; y < 3; y++) for (let x = -2; x < 3; x++) set(ax + x, ay + y, Math.max(Math.abs(x), Math.abs(y)) !== 1);
  }));
  for (let i = 8; i < N - 8; i++) { if (m[6][i] < 0) set(i, 6, i % 2 === 0); if (m[i][6] < 0) set(6, i, i % 2 === 0); }
  const format = k => {
    const f = bch(1 << 3 | k, 0x537, 10) ^ 0x5412, b = i => f >> i & 1;
    for (let i = 0; i < 6; i++) set(8, i, b(i));
    set(8, 7, b(6)); set(8, 8, b(7)); set(7, 8, b(8));
    for (let i = 9; i < 15; i++) set(14 - i, 8, b(i));
    for (let i = 0; i < 8; i++) set(N - 1 - i, 8, b(i));
    for (let i = 8; i < 15; i++) set(8, N - 15 + i, b(i));
    set(8, N - 8, 1);
  };
  format(0);
  if (v > 6) { const f = bch(v, 0x1F25, 12); for (let i = 0; i < 18; i++) { const a = N - 11 + i % 3, b = Math.floor(i / 3); set(a, b, f >> i & 1); set(b, a, f >> i & 1); } }
  const fixed = m.map(r => r.map(c => (c < 0 ? 0 : 1)));
  let k = 0;
  for (let right = N - 1; right > 0; right -= 2) {
    if (right === 6) right = 5;
    for (let s = 0; s < N; s++) for (let j = 0; j < 2; j++) {
      const x = right - j, y = (right + 1 & 2) === 0 ? N - 1 - s : s;
      if (!fixed[y][x]) { m[y][x] = k < out.length * 8 ? out[k >> 3] >> (7 - (k & 7)) & 1 : 0; k++; }
    }
  }
  // the mask with the fewest long runs, blocks and lopsided areas
  const flip = q => { for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) if (!fixed[y][x] && MASK[q](x, y) === 0) m[y][x] ^= 1; };
  const score = () => {
    let p = 0, dark = 0;
    for (let a = 0; a < N; a++) for (const get of [b => m[a][b], b => m[b][a]]) {
      let run = 1, bitsRow = '';
      for (let b = 0; b < N; b++) { bitsRow += get(b); if (b && get(b) === get(b - 1)) { run++; if (run === 5) p += 3; else if (run > 5) p++; } else run = 1; }
      for (const pat of ['10111010000', '00001011101']) for (let i = bitsRow.indexOf(pat); i >= 0; i = bitsRow.indexOf(pat, i + 1)) p += 40;
    }
    for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
      dark += m[y][x];
      if (x && y && m[y][x] === m[y][x - 1] && m[y][x] === m[y - 1][x] && m[y][x] === m[y - 1][x - 1]) p += 3;
    }
    return p + Math.floor(Math.abs(dark * 20 - N * N * 10) / (N * N)) * 10;
  };
  let best = 0, low = 1e9;
  for (let q = 0; q < 8; q++) { flip(q); format(q); const s = score(); if (s < low) { low = s; best = q; } flip(q); }
  flip(best); format(best);
  return { size: N, at: (x, y) => m[y][x] === 1 };
}
