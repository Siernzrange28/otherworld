// The life in the pond, checked without a screen: node --test tests/
import test from 'node:test';
import assert from 'node:assert/strict';
import { Life, Exam, GENES, GENE, BODY, TICK, randomGenome, cross, distance, traitsOf, nameOf, trial } from '../web/life.js';
import { genes, timesBetter } from './ponds.mjs';

const minutes = (life, n) => { for (let i = 0; i < n * 60 / TICK; i++) life.tick(); return life; };
const middle = list => [...list].sort((a, b) => a - b)[list.length >> 1];
const dice = new Life({ start: 0, seed: 11 }).r;

test('a child gets every gene from one parent or the other, or a new mutation', () => {
  const mother = randomGenome(1), father = randomGenome(2);
  let fromMother = 0, fromFather = 0, fresh = 0;
  for (let k = 0; k < 40; k++) {
    const child = cross(mother, father, dice);
    child.g.forEach((v, i) => {
      assert.ok(v >= -1 && v <= 1, `gene ${i} stays in range`);
      if (child.from[i] === 0) { assert.equal(v, mother[i]); fromMother++; }
      else if (child.from[i] === 1) { assert.equal(v, father[i]); fromFather++; }
      else fresh++;
    });
  }
  const all = 40 * GENES;
  assert.ok(fromMother > all * 0.35 && fromFather > all * 0.35, 'both parents count');
  assert.ok(fresh > all * 0.005 && fresh < all * 0.2, `mutations are few: ${fresh} of ${all}`);
});

test('the same genes make the same body and the same name', () => {
  const g = randomGenome(7);
  assert.deepEqual(traitsOf(g), traitsOf([...g]));
  assert.equal(nameOf(g), nameOf([...g]));
  assert.equal(distance(g, g), 0);
  assert.ok(distance(g, randomGenome(8)) > 0);
});

test('no creature is ever amber or rose: those colours belong to your agents', () => {
  for (let k = 0; k < 3000; k++) {
    const g = randomGenome(k), t = traitsOf(g);
    for (const hue of [t.hue, t.hue2]) assert.ok(hue >= 78 && hue <= 328, `hue ${hue}`);
  }
  assert.ok(GENE.hue < BODY);
});

test('a pond that is saved goes on where it stopped', () => {
  const before = minutes(new Life({ seed: 3 }), 2), kept = JSON.parse(JSON.stringify(before.save())), after = Life.load(kept);
  assert.equal(after.all.length, before.all.length);
  assert.equal(after.births, before.births);
  after.all.forEach((c, i) => assert.ok(distance(c.g, before.all[i].g) < 0.01, 'the genes survive (they are kept as bytes)'));
  minutes(after, 1);
  for (const junk of [null, {}, { v: 99 }, 'pond', { v: 1, all: 'none' }]) assert.ok(!Life.load(junk), 'junk is refused, so a new pond starts');
});

test('it learns: a creature stops eating what made it sick, and does not when learning is off', () => {
  const badBites = learning => {
    const first = [0, 0], later = [0, 0];
    for (const seed of [21, 22]) {
      const pond = new Life({ seed, learning });
      pond.onBite = (c, kind, good) => {
        if (pond.time < 120) return;
        const count = c.bites <= 2 ? first : c.bites > 5 ? later : null;
        if (count) { count[1]++; if (!good) count[0]++; }
      };
      minutes(pond, 7);
    }
    return { first: first[0] / first[1], later: later[0] / later[1] };
  };
  const on = badBites(true), off = badBites(false);
  assert.ok(on.later < on.first * 0.7, `bad bites fall with practice: ${on.first.toFixed(2)} to ${on.later.toFixed(2)}`);
  assert.ok(on.later < off.later, `and stay below those of a pond that cannot learn: ${on.later.toFixed(2)} against ${off.later.toFixed(2)}`);
});

test('an exam is the same for everybody: as many swimmers, the same food, and nobody else in the water', () => {
  const few = new Exam([randomGenome(1), randomGenome(2)], { seconds: 5 }), many = new Exam(Array.from({ length: 40 }, (_, i) => randomGenome(i)), { seconds: 5 });
  const at = exam => exam.pond.food.map(f => [f.x, f.y, f.kind]), places = exam => exam.pond.all.map(c => [c.x, c.y]);
  assert.deepEqual(at(few), at(many));
  assert.deepEqual(places(few), places(many));
  for (const exam of [few, many]) { exam.step(Infinity); assert.equal(exam.pond.all.length, 16); assert.equal(exam.pond.food.length, 90); }
  const alone = new Exam([randomGenome(3)], { seconds: 5, size: 1 });
  alone.step(Infinity);
  assert.equal(alone.pond.all.length, 1);
  assert.equal(trial([randomGenome(5)], { seconds: 5 }), trial([randomGenome(5)], { seconds: 5 }), 'and the same again gives the same');
});

test('the egg of an agent has the looks of the agent and the brain of whoever is near', () => {
  const pond = minutes(new Life({ seed: 5, exams: false }), 1), g = randomGenome(99), near = pond.all.find(c => c.age > 16);
  const child = pond.egg(g, near.x, near.y, 'Docs');
  assert.equal(child.b, near.id);
  assert.equal(child.g[GENE.hue], g[GENE.hue]);
  const same = child.g.slice(BODY).filter((v, i) => v === near.g[BODY + i]).length;
  assert.ok(same > (GENES - BODY) * 0.8, `${same} of ${GENES - BODY} brain genes are the parent's`);
});

test('it evolves: after some generations newborns find far more food than the first ones, by their genes alone', () => {
  const gains = [1, 2, 3].map(seed => {
    const pond = new Life({ seed, exams: false }), first = genes(pond);
    let least = Infinity;
    for (let m = 0; m < 14; m++) { minutes(pond, 1); least = Math.min(least, pond.all.length); }
    assert.ok(least >= 7 && pond.all.length <= pond.cap, `the pond neither dies out nor overflows: ${least} to ${pond.all.length}`);
    return timesBetter(genes(pond), first, { seconds: 40 });
  });
  assert.ok(middle(gains) > 3, `times better: ${gains.map(g => g.toFixed(1)).join(', ')}`);
});

test('in the exam nobody eats the bad food, not even in the very first moment', () => {
  const exam = new Exam([1, 2, 3].map(randomGenome), { seed: 5 }), { all, food } = exam.pond, bad = food.filter(f => f.kind === 1);
  bad.forEach((f, i) => { const c = all[i % all.length]; f.x = c.x; f.y = c.y; });
  food.filter(f => f.kind === 0).forEach(f => { f.x = f.y = -500; });
  exam.step(5);
  assert.equal(exam.eaten, 0);
});

test('by lot, too, the last grown one may die of age at the moment it has a child', () => {
  const pond = new Life({ seed: 1, start: 1, base: 0, selection: false, strangers: false, exams: false }), last = pond.all[0];
  Object.assign(last, { age: last.life, energy: last.t.store, rest: 0, wait: 10 });
  pond.tick();
  assert.equal(pond.births, 1);
  assert.equal(pond.all.includes(last), false);
});
