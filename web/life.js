// Otherworld: the life in the pond. (MIT License)
//
// Real artificial life, small enough to run beside your work. Nobody tells a creature what to do:
//   DNA        120 genes. 28 build the body, the senses and the tastes it is born with; 92 are the wiring of its brain.
//   brain      10 senses, 6 inner cells, 2 muscles (turn, swim). It decides ten times a second.
//   learning   two kinds of food grow here and one of them is bad for you. Which one changes every few minutes, so no DNA
//              can know it: every bite rewires what a creature wants. What it learned dies with it, only DNA is passed on.
//   evolution  whoever finds enough food has children, with the nearest grown one of its kind: a mix of both parents' DNA,
//              with copying mistakes. If nobody is near for a while it goes ahead alone. Whoever finds too little starves.
//              No score is kept and nobody is picked: food decides.
//   species    two creatures too different from each other cannot have children, so lines drift apart.
// The world around it feeds the pond (feed) and may add a child of its own (egg). No page, no canvas: it also runs in
// plain Node, which is how tests/life.test.mjs and tests/evolve.mjs show that the creatures really get better, and that
// they do not in a pond where a lottery decides instead of food.

export const BODY = 28, IN = 10, HID = 6, OUT = 2;
export const WEIGHTS = IN * HID + HID * OUT + IN * OUT, GENES = BODY + WEIGHTS;
export const GENE = { size: 0, length: 1, front: 2, middle: 3, back: 4, finPairs: 5, fin: 6, finSweep: 7, tailKind: 8, tail: 9, eye: 10,
  eyes: 11, hue: 12, hue2: 13, light: 14, pattern: 15, marks: 16, whisker: 17, beat: 18, muscle: 19, sense: 20, noseAngle: 21,
  learn: 22, daring: 23, dots: 24, stars: 25, care: 26, mutate: 27 };
export const SENSES = ['always on', 'what it wants: left or right', 'what it wants: how much', 'what it avoids: left or right', 'what it avoids: how much', 'hunger',
  'edge: left or right', 'edge: ahead', 'others: left or right', 'own rhythm'];
export const TICK = 1 / 30;
const WMAX = 3, ADULT = 16, EGG = 3;
const clamp = (x, a, b) => (x < a ? a : x > b ? b : x);

// ---------- DNA ----------
function source(seed) {   // a small random source whose place can be saved
  let a = seed >>> 0 || 1, spare = null;
  const next = () => {
    a = (a + 0x6D2B79F5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const normal = () => {
    if (spare !== null) { const v = spare; spare = null; return v; }
    let u, v, s;
    do { u = next() * 2 - 1; v = next() * 2 - 1; s = u * u + v * v; } while (s >= 1 || s === 0);
    const m = Math.sqrt(-2 * Math.log(s) / s);
    spare = v * m; return u * m;
  };
  return { next, normal, place: () => a, seek(p) { a = p >>> 0; spare = null; } };
}
export function randomGenome(seed) {
  const r = source(seed), g = new Float32Array(GENES);
  for (let i = 0; i < BODY; i++) g[i] = r.next() * 2 - 1;
  for (let i = BODY; i < GENES; i++) g[i] = clamp(r.normal() * 0.25, -1, 1);
  return g;
}
// a child's DNA: runs of genes from one parent, then the other (as chromosomes cross), then copying mistakes.
// from[i] says where each gene came from: 0 first parent, 1 second parent, 2 a new mutation.
export function cross(a, b, r) {
  const g = new Float32Array(GENES), from = new Uint8Array(GENES);
  let side = r.next() < 0.5 ? 0 : 1;
  const u = (((b ? (a[GENE.mutate] + b[GENE.mutate]) / 2 : a[GENE.mutate]) + 1) / 2);
  const rate = 0.015 + 0.09 * u, reach = 0.08 + 0.22 * u;
  for (let i = 0; i < GENES; i++) {
    if (b && r.next() < 0.1) side ^= 1;
    g[i] = b && side ? b[i] : a[i]; from[i] = b && side ? 1 : 0;
    if (r.next() < rate) {
      g[i] = r.next() < 0.08 ? r.next() * 2 - 1 : clamp(g[i] + r.normal() * reach, -1, 1);
      from[i] = 2;
    }
  }
  return { g, from };
}
export function distance(a, b) {   // 0 the same .. about 0.6 strangers
  let body = 0, mind = 0;
  for (let i = 0; i < BODY; i++) body += Math.abs(a[i] - b[i]);
  for (let i = BODY; i < GENES; i++) mind += Math.abs(a[i] - b[i]);
  return 0.6 * body / BODY + 0.8 * mind / WEIGHTS;
}
// what the genes make: every part costs energy, so nothing is free
export function traitsOf(g) {
  const u = i => (g[i] + 1) / 2, G = GENE;
  const size = 0.72 + 0.85 * u(G.size), length = Math.round(5 + 7 * u(G.length)), long = length / 12;
  const fins = Math.round(4 * u(G.finPairs)), fin = fins ? u(G.fin) * (0.4 + 0.15 * fins) : 0, tail = u(G.tail);
  const girth = 0.5 + 0.35 * (u(G.front) + u(G.middle) + u(G.back)) / 1.5;
  const reach = 42 + 105 * u(G.sense), whisker = 7 + 17 * u(G.whisker);
  return {
    size, length, fins, fin, tail, girth, reach, whisker,
    nose: 0.3 + 0.85 * u(G.noseAngle), eye: u(G.eye), eyes: 1 + Math.round(2 * u(G.eyes)),
    speed: (40 + 62 * u(G.muscle)) * (0.72 + 0.5 * tail) * (0.82 + 0.35 * long) / (0.6 + 0.55 * girth) / Math.sqrt(size),
    turn: (1.5 + 3.4 * fin) / (0.7 + 0.5 * long) / Math.sqrt(size),
    mouth: 5 + 3.6 * size, store: 34 + 46 * size,
    keep: 0.18 * Math.pow(size, 0.75) * (1 + 0.3 * long) + 0.09 * fin + 0.06 * tail + 0.1 * (reach / 147) + 0.05 * (whisker / 24) + 0.03 * u(G.learn),
    move: 0.34 * size * (0.7 + 0.5 * girth),
    learn: 0.8 * u(G.learn), daring: u(G.daring), tastes: [g[G.dots], g[G.stars]], care: 0.24 + 0.3 * u(G.care),
    beat: 0.6 + 1.9 * u(G.beat), rhythm: 0.4 + 2.2 * u(G.beat),
    // never amber, never rose: those two colours belong to the agents
    hue: 78 + 250 * u(G.hue), hue2: clamp(78 + 250 * u(G.hue) + 70 * g[G.hue2], 78, 328), light: u(G.light), pattern: Math.floor(3.999 * u(G.pattern)), marks: u(G.marks),
  };
}
// a name anyone can read, made from what the genes built
export function nameOf(g) {
  const t = traitsOf(g);
  const coat = ['plain', 'striped', 'spotted', 'lit'][t.pattern];
  const part = t.fins === 0 ? 'finless' : t.fin > 0.5 ? 'broad-finned' : t.tail > 0.66 ? 'long-tailed' : t.whisker > 19 ? 'whiskered' : t.length > 10 ? 'slender' : t.size > 1.32 ? 'great' : 'small';
  const way = t.speed > 104 ? 'darter' : t.speed > 78 ? 'swimmer' : t.speed > 58 ? 'glider' : 'drifter';
  return `${coat} ${part} ${way}`;
}

// ---------- the pond ----------
export class Life {
  constructor({ w = 1000, h = 560, seed = 1, base = 3.4, cap = 64, start = 26, season = 300, learning = true, selection = true, exams = true, strangers = true } = {}) {
    this.w = w; this.h = h; this.base = base; this.cap = cap; this.learning = learning; this.selection = selection; this.strangers = strangers;
    this.season = season; this.good = 0; this.turns = season;                  // the kind that is good now, and until when
    this.r = source(seed); this.time = 0; this.count = 0; this.n = 0;
    this.all = []; this.food = []; this.gone = []; this.species = [];
    this.births = 0; this.deaths = 0; this.top = 0; this.owed = 0;
    this.exams = exams; this.exam = null; this.before = []; this.after = []; this.next = 0;
    for (let i = 0; i < start; i++) {
      const c = this.add(randomGenome(Math.floor(this.r.next() * 4294967295)), null, w * (0.08 + 0.84 * this.r.next()), h * (0.1 + 0.8 * this.r.next()), 0);
      c.age = this.r.next() * 14; c.energy = c.t.store * (0.45 + 0.3 * this.r.next());
    }
    this.firsts = start ? this.all.map(c => c.g) : null;
    for (let i = 0; i < 60; i++) this.scatter();
  }
  add(g, from, x, y, gen, { a = 0, b = 0, kin = '', near = 0 } = {}) {
    const t = traitsOf(g), r = this.r;
    const c = { id: ++this.n, g, from, t, x, y, dir: r.next() * Math.PI * 2, v: 0, age: from ? -EGG : 0, energy: t.store * 0.5, gen, a, b, kin,
      life: 85 + 75 * r.next(), rest: 0, kids: 0, eaten: 0, bad: 0, turn: 0, push: 0.5, lookX: 0, lookY: 0, bites: 0,
      taste: [t.tastes[0], t.tastes[1]], want0: 0, want1: 0, senses: new Float32Array(IN), cells: new Float32Array(HID), n1: 0, n2: 0,
      kind: 0, wait: 0, ate: 0, sick: 0, dead: '', end: 0 };   // all of it from the start: a creature that grows fields later is three times slower
    c.kind = this.kindOf(g, near);
    this.all.push(c);
    if (gen > this.top) this.top = gen;
    return c;
  }
  // the species: the parent's, or the nearest one that is close enough, or a new one
  kindOf(g, near) {
    const LIMIT = 0.25;
    const old = this.species.find(s => s.id === near);
    if (old && distance(old.g, g) < LIMIT) return old.id;
    let best = null, d = LIMIT;
    for (const s of this.species) { const k = distance(s.g, g); if (k < d) { d = k; best = s; } }
    if (best) return best.id;
    const s = { id: (this.kinds = (this.kinds || 0) + 1), g: g.slice(), born: this.time };
    this.species.push(s);
    return s.id;
  }
  scatter() {   // one crumb that grew by itself, of either kind: 0 dots, 1 stars
    const r = this.r;
    this.food.push({ x: 24 + (this.w - 48) * r.next(), y: 24 + (this.h - 48) * r.next(), kind: r.next() < 0.65 ? this.good : 1 - this.good, s: r.next(), at: this.time });
  }
  // food from outside: n crumbs around (x, y), always of the kind that is good now
  feed(x, y, n = 1, spread = 40) {
    const r = this.r;
    for (let i = 0; i < n && this.food.length < 220; i++) {
      this.food.push({ x: clamp(x + r.normal() * spread, 12, this.w - 12), y: clamp(y + r.normal() * spread, 12, this.h - 12), kind: this.good, s: r.next(), at: this.time });
    }
  }
  // a child from outside the pond, for example of an agent that finished its work: its DNA crossed with the nearest grown one
  egg(g, x, y, kin = '') {
    if (this.all.length >= this.cap + 6) return null;
    let mate = null, md = Infinity;
    for (const c of this.all) { const d = (c.x - x) ** 2 + (c.y - y) ** 2; if (c.age > ADULT && d < md) { md = d; mate = c; } }
    // the brain comes from the pond, the looks from the agent: an agent's DNA has no swimmer's brain of its own
    const own = g.slice();
    if (mate) own.set(mate.g.subarray(BODY), BODY);
    const { g: child, from } = cross(own, mate && mate.g, this.r);
    for (const i of [GENE.hue, GENE.hue2, GENE.pattern]) { child[i] = g[i]; from[i] = 0; }
    this.births++;
    return this.add(child, from, clamp(x, 14, this.w - 14), clamp(y, 14, this.h - 14), (mate ? mate.gen : 0) + 1, { b: mate ? mate.id : 0, kin, near: mate ? mate.kind : 0 });
  }
  resize(w, h) {
    if (Math.abs(w - this.w) < 1 && Math.abs(h - this.h) < 1) return;
    const kx = w / this.w, ky = h / this.h;
    for (const o of [...this.all, ...this.food, ...this.gone]) { o.x *= kx; o.y *= ky; }
    this.w = w; this.h = h;
  }

  think(c, dt) {
    const { t, senses: x, cells: h, taste } = c, g = c.g, r = this.r, food = this.food;
    // hunger makes anything look better, so a hungry creature tries even what it learned to avoid
    const hunger = 1 - c.energy / t.store, urge = Math.max(0, hunger - 0.45) * (0.4 + 1.4 * t.daring);
    c.want0 = clamp(taste[0] + urge, -1, 1); c.want1 = clamp(taste[1] + urge, -1, 1);
    // two noses, left and right of the mouth
    const ca = Math.cos(c.dir), sa = Math.sin(c.dir), cn = Math.cos(t.nose), sn = Math.sin(t.nose), k = t.whisker * t.size;
    const lx = c.x + (ca * cn + sa * sn) * k, ly = c.y + (sa * cn - ca * sn) * k, rx = c.x + (ca * cn - sa * sn) * k, ry = c.y + (sa * cn + ca * sn) * k;
    let gl = 0, gr = 0, bl = 0, br = 0, near = 1e9, nx = 0, ny = 0;
    const q = 6 / (t.reach * t.reach), far = t.reach * 2.6, far2 = far * far;
    for (let i = 0; i < food.length; i++) {
      const f = food[i], dx = f.x - c.x, dy = f.y - c.y, d2 = dx * dx + dy * dy;
      if (d2 > far2) continue;
      const a1 = f.x - lx, b1 = f.y - ly, a2 = f.x - rx, b2 = f.y - ry, want = f.kind ? c.want1 : c.want0;
      let L = 1 / (1 + (a1 * a1 + b1 * b1) * q), R = 1 / (1 + (a2 * a2 + b2 * b2) * q);
      L *= L * want; R *= R * want;
      if (want < 0) { bl -= L; br -= R; } else { gl += L; gr += R; if (d2 < near) { near = d2; nx = f.x; ny = f.y; } }
    }
    c.lookX = near < 1e9 ? nx : c.x + ca * 60; c.lookY = near < 1e9 ? ny : c.y + sa * 60;
    const good = gl + gr, bad = bl + br;
    x[0] = 1;
    x[1] = clamp(4 * (gr - gl) / (good + 0.02), -1, 1); x[2] = good / (good + 0.5);
    x[3] = clamp(4 * (br - bl) / (bad + 0.02), -1, 1) * Math.min(1, bad * 3); x[4] = bad / (bad + 0.5);
    x[5] = hunger;
    // the edges of the pond, felt from 70 units away
    const e1 = Math.max(0, 1 - c.x / 70), e2 = Math.max(0, 1 - (this.w - c.x) / 70), e3 = Math.max(0, 1 - c.y / 70), e4 = Math.max(0, 1 - (this.h - c.y) / 70);
    const ex = e1 - e2, ey = e3 - e4;
    x[6] = clamp(ca * ey - sa * ex, -1, 1); x[7] = Math.max(0, -(ca * ex + sa * ey));
    // the nearest other of its kind
    let od = 120 * 120, ox = 0, oy = 0;
    for (const o of this.all) {
      if (o === c || o.kind !== c.kind || o.age < 0) continue;
      const dx = o.x - c.x, dy = o.y - c.y, d2 = dx * dx + dy * dy;
      if (d2 < od) { od = d2; ox = dx; oy = dy; }
    }
    x[8] = od < 14400 ? clamp((ca * oy - sa * ox) / (Math.sqrt(od) + 1), -1, 1) * (1 - Math.sqrt(od) / 120) : 0;
    x[9] = Math.sin(c.age * t.rhythm * 2);

    let turn = 0, push = 0.6, p = BODY;
    for (let j = 0; j < HID; j++) {
      let sum = 0;
      for (let i = 0; i < IN; i++) sum += x[i] * g[p++];
      h[j] = Math.tanh(WMAX * sum);
    }
    for (let j = 0; j < HID; j++) { turn += WMAX * h[j] * g[p++]; push += WMAX * h[j] * g[p++]; }
    for (let i = 0; i < IN; i++) { turn += WMAX * x[i] * g[p++]; push += WMAX * x[i] * g[p++]; }
    // a little will of its own
    c.n1 = 0.8 * c.n1 + 0.09 * r.normal(); c.n2 = 0.8 * c.n2 + 0.09 * r.normal();
    c.turn = Math.tanh(turn + c.n1); c.push = 1 / (1 + Math.exp(-(push + c.n2)));
    // a taste fades back slowly to "might be worth a try"
    if (this.learning) for (let i = 0; i < 2; i++) taste[i] += (0.1 - taste[i]) * dt * (0.004 + 0.02 * t.daring);
  }

  tick(dt = TICK) {
    const r = this.r, w = this.w, h = this.h;
    this.time += dt; this.count++;
    // what grows by itself
    this.owed += this.base * dt * (w * h / 560000);
    while (this.owed > 1) { this.owed--; if (this.food.length < 190) this.scatter(); }
    if (this.count % 90 === 0) this.food = this.food.filter(f => this.time - f.at < 45);
    if (this.time > this.turns) { this.good = 1 - this.good; this.turned = this.time; this.turns = this.time + this.season * (0.75 + 0.5 * r.next()); }

    const all = this.all;
    // a big family shares its illnesses, a rare one has few: that is what keeps more than one kind alive
    if (this.count % 30 === 1 || !this.share) {
      const share = this.share = new Map();
      for (const c of all) share.set(c.kind, (share.get(c.kind) || 0) + 1);
      for (const [k, n] of share) share.set(k, 0.62 + 1.0 * n / Math.max(12, all.length));
    }
    const share = this.share;
    for (let n = 0; n < all.length; n++) {
      const c = all[n], t = c.t;
      c.age += dt;
      if (c.age < 0) continue;                       // still an egg
      if ((this.count + c.id) % 3 === 0) this.think(c, dt * 3);
      const young = Math.min(1, 0.45 + 0.55 * c.age / ADULT), v = t.speed * c.push * (0.8 + 0.2 * young);
      c.dir += c.turn * t.turn * dt; c.v += (v - c.v) * Math.min(1, 3 * dt);
      let vx = Math.cos(c.dir) * c.v, vy = Math.sin(c.dir) * c.v;
      // the water at the edge turns gently inwards
      vx += 46 * (Math.max(0, 1 - c.x / 26) - Math.max(0, 1 - (w - c.x) / 26)); vy += 46 * (Math.max(0, 1 - c.y / 26) - Math.max(0, 1 - (h - c.y) / 26));
      c.x = clamp(c.x + vx * dt, 6, w - 6); c.y = clamp(c.y + vy * dt, 6, h - 6);
      const speed = c.v / 70;
      c.energy -= dt * (t.keep + t.move * speed * speed) * (0.6 + 0.4 * young) * (share.get(c.kind) || 1);
      // eating
      const m = t.mouth * (0.7 + 0.3 * young), mx = c.x + Math.cos(c.dir) * 5 * t.size, my = c.y + Math.sin(c.dir) * 5 * t.size;
      for (let i = this.food.length - 1; i >= 0; i--) {
        const f = this.food[i], dx = f.x - mx, dy = f.y - my;
        if (dx * dx + dy * dy > m * m || (f.kind ? c.want1 : c.want0) < -0.05) continue;   // it leaves alone what it does not want
        this.food[i] = this.food[this.food.length - 1]; this.food.pop();
        const good = f.kind === this.good;
        c.bites++;
        if (good) { c.energy = Math.min(t.store, c.energy + 16); c.eaten++; c.ate = this.time; } else { c.energy -= 9; c.bad++; c.sick = this.time; }
        // learning: this kind was better, or worse, than it thought
        if (this.learning) c.taste[f.kind] += t.learn * ((good ? 1 : -1) - c.taste[f.kind]);
        if (this.onBite) this.onBite(c, f.kind, good);
      }
      c.rest -= dt;
      if (c.age > c.life) c.dead = 'age';
      else if (c.energy <= 0) { if (this.selection) c.dead = 'hunger'; else { (this.anyone() || c).dead = 'hunger'; c.energy = t.store * 0.5; } }
    }
    if (this.exams) this.examine();
    this.breed();
    if (this.all.some(c => c.dead)) {
      for (const c of this.all) if (c.dead) { this.deaths++; c.end = this.time; this.gone.push(c); if (c.dead === 'age' || r.next() < 0.5) this.feed(c.x, c.y, c.dead === 'age' ? 2 : 1, 8); }
      this.all = this.all.filter(c => !c.dead);
      this.species = this.species.filter(s => this.all.some(c => c.kind === s.id));
    }
    if (this.gone.length) this.gone = this.gone.filter(c => this.time - c.end < 2);
    // a pond that nearly died out gets a few strangers
    if (this.strangers && this.all.length < 7) this.add(randomGenome(Math.floor(r.next() * 4294967295)), null, w * r.next(), h * r.next(), 0);
  }

  // The control for the test (selection: false): as many births and deaths as food allows, but a lottery says whose they are.
  anyone(fits = () => true) {
    const list = this.all.filter(c => c.age >= 0 && !c.dead && fits(c));
    return list.length ? list[Math.floor(this.r.next() * list.length)] : null;
  }

  // the push of two bodies, and children
  breed() {
    const all = this.all, r = this.r, dt = TICK, born = [];
    for (let i = 0; i < all.length; i++) {
      const c = all[i];
      if (c.age < 0) continue;
      let mate = null, md = 130 * 130;
      const ready = c.age > ADULT && c.rest <= 0 && c.energy > c.t.store * 0.72;
      for (let j = 0; j < all.length; j++) {
        const o = all[j];
        if (o === c || o.age < 0) continue;
        const dx = o.x - c.x, dy = o.y - c.y, d2 = dx * dx + dy * dy, room = 7 * (c.t.size + o.t.size);
        if (d2 < room * room && d2 > 0.01) { const d = Math.sqrt(d2), k = 26 * dt * (1 - d / room) / d; c.x -= dx * k; c.y -= dy * k; }
        if (ready && d2 < md && o.kind === c.kind && o.age > ADULT && o.rest <= 0 && o.energy > o.t.store * 0.5) { md = d2; mate = o; }
      }
      if (!ready || all.length + born.length >= this.cap) { if (ready) c.wait = 0; continue; }
      c.wait += dt;
      if (!mate && c.wait < 6) continue;             // alone for a while: it goes ahead by itself, as small creatures do
      c.wait = 0; c.rest = 9;
      const give = c.t.store * c.t.care;
      c.energy -= give;
      let gift = give;
      if (mate) { const more = mate.t.store * mate.t.care * 0.7; mate.energy -= more; gift += more; mate.rest = 9; }
      // whose genes: the two that found the food, or in the control the two that a lottery picks
      const a = this.selection ? c : this.anyone(o => o.age > ADULT) || c, b = !mate || this.selection ? mate : this.anyone(o => o.age > ADULT && o.kind === a.kind && o !== a);
      const { g, from } = cross(a.g, b && b.g, r);
      a.kids++; if (b) b.kids++;
      born.push({ g, from, x: a.x - Math.cos(a.dir) * 12, y: a.y - Math.sin(a.dir) * 12, gen: Math.max(a.gen, b ? b.gen : 0) + 1, a: a.id, b: b ? b.id : 0, kin: a.kin || (b ? b.kin : ''), near: a.kind, gift });
    }
    for (const k of born) {
      const c = this.add(k.g, k.from, clamp(k.x, 10, this.w - 10), clamp(k.y, 10, this.h - 10), k.gen, k);
      c.energy = Math.min(c.t.store * 0.8, k.gift * 0.85); this.births++;
    }
  }
  // Do they get better? The first ones sit three exams, and from then on, once a minute, those alive now sit one of the same
  // three. One step per tick, so nobody notices.
  examine() {
    if (this.exam) {
      if (!this.exam.step()) return;
      (this.firsts ? this.before : this.after)[this.exam.seed] = this.exam.score;
      this.exam = null; this.next = this.firsts ? 0 : this.time + 60;
      if (this.before.length === 3) this.firsts = null;
    } else if (this.time >= this.next && (this.firsts || this.before.length === 3)) {
      const list = this.firsts || this.all.filter(c => c.age > 0).map(c => c.g);
      const seed = this.firsts ? this.before.length : this.sat = ((this.sat ?? -1) + 1) % 3;
      if (list.length) this.exam = new Exam(list, { seconds: 40, seed });
    }
  }
  // how many times better at finding food than the first ones, by their genes alone; 0 while nobody knows
  get better() {
    let now = 0, then = 0;
    this.after.forEach((v, i) => { now += v; then += this.before[i]; });
    return then > 0 ? now / then : 0;
  }
  meanGen() { let s = 0; for (const c of this.all) s += c.gen; return this.all.length ? s / this.all.length : 0; }

  // ---------- keeping it ----------
  save() {
    const pack = a => { let s = ''; for (const v of a) s += String.fromCharCode(Math.round((v + 1) * 127)); return btoa(s); };
    const R = v => Math.round(v * 10) / 10, C = v => Math.round(v * 100) / 100;
    const origin = f => { if (!f) return ''; let s = ''; for (let i = 0; i < GENES; i += 4) s += String.fromCharCode(f[i] | f[i + 1] << 2 | f[i + 2] << 4 | f[i + 3] << 6); return btoa(s); };
    return { v: 1, good: this.good, turns: R(this.turns), w: Math.round(this.w), h: Math.round(this.h), time: R(this.time), count: this.count, n: this.n, at: this.r.place(), births: this.births, deaths: this.deaths, top: this.top, kinds: this.kinds || 0,
      before: this.before, after: this.after, firsts: this.firsts ? this.firsts.slice(0, 16).map(pack) : null, species: this.species.map(s => [s.id, pack(s.g), R(s.born)]),
      all: this.all.map(c => [c.id, pack(c.g), R(c.x), R(c.y), R(c.dir), R(c.age), R(c.energy), c.gen, c.a, c.b, c.kin, R(c.life), c.kids, c.eaten, c.kind, origin(c.from), C(c.taste[0]), C(c.taste[1]), c.bites]) };
  }
  static load(o, options = {}) {
    if (!o || o.v !== 1 || !Array.isArray(o.all) || !o.all.length || !(o.w > 0) || !(o.h > 0)) return null;
    try {
      const open = s => { const raw = atob(s); if (raw.length !== GENES) throw new Error('not this DNA'); return Float32Array.from(raw, ch => clamp(ch.charCodeAt(0) / 127 - 1, -1, 1)); };
      const num = (v, d = 0) => (Number.isFinite(v) ? v : d);
      const p = new Life({ ...options, w: o.w, h: o.h, start: 0, seed: num(o.at, 1) });
      p.time = num(o.time); p.count = num(o.count); p.births = num(o.births); p.deaths = num(o.deaths); p.top = num(o.top); p.kinds = num(o.kinds); p.good = o.good === 1 ? 1 : 0; p.turns = num(o.turns, p.time + p.season);
      const scores = a => (Array.isArray(a) ? a.slice(0, 3).filter(v => v > 0 && Number.isFinite(v)) : []);
      p.before = scores(o.before); p.after = p.before.length === 3 ? scores(o.after) : [];
      p.firsts = p.before.length < 3 && Array.isArray(o.firsts) && o.firsts.length ? o.firsts.slice(0, 16).map(open) : null;
      p.species = (o.species || []).map(([id, g, born]) => ({ id: num(id), g: open(g), born: num(born) }));
      const origin = s => { if (!s) return null; const raw = atob(s), f = new Uint8Array(GENES); for (let i = 0; i < GENES; i++) f[i] = Math.min(2, raw.charCodeAt(i >> 2) >> (i % 4) * 2 & 3); return f; };
      for (const [id, g, x, y, dir, age, energy, gen, a, b, kin, life, kids, eaten, kind, from, dots, stars, bites] of o.all.slice(0, 90)) {
        const c = p.add(open(g), origin(from), clamp(num(x), 6, o.w - 6), clamp(num(y), 6, o.h - 6), num(gen), { a: num(a), b: num(b), kin: String(kin || '').slice(0, 60), near: num(kind) });
        c.id = num(id); c.dir = num(dir); c.age = num(age); c.energy = num(energy, 20); c.life = num(life, 120); c.kids = num(kids); c.eaten = num(eaten); c.bites = num(bites);
        if (Number.isFinite(dots) && Number.isFinite(stars)) c.taste = [clamp(dots, -1, 1), clamp(stars, -1, 1)];
      }
      p.n = Math.max(num(o.n), ...p.all.map(c => c.id)); p.r.seek(num(o.at, 1)); p.food.forEach(f => { f.at = p.time; });
      return p;
    } catch { return null; }
  }
}

// An exam: how good is this DNA at finding food? Every group sends the same number of swimmers into the same water, with
// the same food in the same places. A crumb that is eaten is replaced by the next one on the list, so there is always as
// much left for everybody. No learning, no children, no hunger, and every creature is told which food is good: this
// measures nothing but the body and the brain it was born with. The score: meals per swimmer. The card, the tests and the
// numbers in the README all use this.
const GOOD = 60, BAD = 30;
export class Exam {
  constructor(genomes, { seconds = 60, seed = 7, size = 16 } = {}) {
    const p = this.pond = new Life({ start: 0, base: 0, seed, season: 1e9, learning: false, exams: false, strangers: false });
    this.dice = source(seed + 1000); p.food = [];
    for (let i = 0; i < GOOD + BAD; i++) this.crumb(i < GOOD ? p.good : 1 - p.good);
    for (let i = 0; i < size; i++) {                 // a bigger group sends some of each corner, a smaller one some of them twice
      const c = p.add(genomes[Math.floor((i + 0.5) * genomes.length / size)], null, p.w * (0.1 + 0.8 * p.r.next()), p.h * (0.1 + 0.8 * p.r.next()), 0);
      c.age = ADULT; c.life = 1e9; c.taste = [1, -1]; c.want0 = 1; c.want1 = -1;   // it knows before its first bite, not after its first thought
    }
    p.breed = () => {};
    this.seed = seed; this.left = Math.round(seconds / TICK); this.eaten = 0;
  }
  crumb(kind) { const p = this.pond, d = this.dice; p.food.push({ x: 24 + (p.w - 48) * d.next(), y: 24 + (p.h - 48) * d.next(), kind, s: 0, at: 1e9 }); }
  step(n = 1) {                                      // true when it is over
    const p = this.pond;
    for (; n > 0 && this.left > 0; n--, this.left--) {
      for (const c of p.all) c.energy = c.t.store * 0.6;
      p.tick();
      while (p.food.length < GOOD + BAD) { this.crumb(p.good); this.eaten++; }
    }
    return this.left === 0;
  }
  get score() { return this.eaten / this.pond.all.length; }
}
export function trial(genomes, options) { const e = new Exam(genomes, options); e.step(Infinity); return e.score; }
