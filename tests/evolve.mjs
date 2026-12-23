// Does the pond really evolve, and do its creatures really learn? The numbers in the README come from here:
//   node tests/evolve.mjs [minutes] [ponds]       (24 and 20; a minute or two on a laptop)
// Three kinds of pond. As it is. By lot: there are as many births and deaths as food allows, but a lottery decides who
// starves and whose genes are passed on. And with learning switched off. Then the creatures alive at the end sit the same
// exams as the first ones of their own pond, the same number of swimmers each time, judged by their genes alone.
import { fork } from 'node:child_process';
import { availableParallelism } from 'node:os';
import { fileURLToPath } from 'node:url';
import { Life, TICK } from '../web/life.js';
import { genes, timesBetter } from './ponds.mjs';

const [minutes = 24, ponds = 20] = process.argv.slice(2).map(Number);
const KINDS = { asItIs: {}, byLot: { selection: false }, noLearning: { learning: false } };

function one(kind, seed) {
  const pond = new Life({ seed, exams: false, ...KINDS[kind] }), first = genes(pond);
  const early = [0, 0], late = [0, 0];               // [bad bites, all bites]: a creature's first two, and those after its fifth
  let least = Infinity;
  pond.onBite = (c, food, good) => {
    if (pond.time < minutes * 30) return;            // the second half: the first ones are gone by then
    const count = c.bites <= 2 ? early : c.bites > 5 ? late : null;
    if (count) { count[1]++; if (!good) count[0]++; }
  };
  for (let i = 0; i < minutes * 60 / TICK; i++) {
    pond.tick();
    if (i % 38 === 0) pond.feed(pond.w * 0.3, pond.h * 0.5, 1, 60);   // about what one working agent gives
    least = Math.min(least, pond.all.length);
  }
  return { times: timesBetter(genes(pond), first), generation: Math.round(pond.meanGen()) + 1, early: early[0] / early[1], late: late[0] / late[1], least, alive: pond.all.length, kinds: pond.species.length };
}

if (process.send) {
  process.on('message', ([kind, seed]) => { process.send(one(kind, seed)); process.disconnect(); });
} else {
  const jobs = Object.keys(KINDS).flatMap(kind => Array.from({ length: ponds }, (_, i) => ({ kind, seed: i + 1 })));
  const queue = [...jobs], me = fileURLToPath(import.meta.url);
  const worker = async () => {
    for (let job; (job = queue.shift());) job.result = await new Promise((done, fail) => {
      const child = fork(me, [minutes, ponds].map(String));
      child.on('message', done); child.on('error', fail); child.send([job.kind, job.seed]);
    });
  };
  await Promise.all(Array.from({ length: Math.max(1, availableParallelism() - 1) }, worker));
  const of = kind => jobs.filter(j => j.kind === kind).map(j => j.result), pc = v => Math.round(v * 100) + ' %';
  const span = (list, show) => { const s = [...list].sort((a, b) => a - b); return `${show(s[0])} to ${show(s.at(-1))}, the middle one ${show(s[s.length >> 1])}`; };
  const x = v => v.toFixed(1), all = (kind, key, show) => span(of(kind).map(r => r[key]), show);
  console.log(`${ponds} ponds of each kind, ${minutes} minutes each\n`);
  console.log(`Times better at finding food than the first ones, by genes alone`);
  console.log(`  as it is            ${all('asItIs', 'times', x)}   (${of('asItIs').map(r => x(r.times)).join(', ')}; generation ${all('asItIs', 'generation', String)})`);
  console.log(`  by lot              ${all('byLot', 'times', x)}   (${of('byLot').map(r => x(r.times)).join(', ')}; generation ${all('byLot', 'generation', String)}, ${all('byLot', 'alive', String)} alive)`);
  console.log(`Bites that make it sick: a creature's first two, and those after its fifth`);
  console.log(`  as it is            ${all('asItIs', 'early', pc)}   then   ${all('asItIs', 'late', pc)}`);
  console.log(`  learning off        ${all('noLearning', 'early', pc)}   then   ${all('noLearning', 'late', pc)}`);
  console.log(`Alive: never fewer than ${Math.min(...of('asItIs').map(r => r.least))}, at the end ${all('asItIs', 'alive', String)}, of ${all('asItIs', 'kinds', String)} kinds`);
}
