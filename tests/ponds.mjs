// How the tests and tests/evolve.mjs compare two groups of creatures: the same exams for both, the same number of swimmers.
import { trial } from '../web/life.js';

export const genes = pond => pond.all.filter(c => c.age > 0).map(c => c.g);

// how many times more food `now` finds than `first`, by its genes alone
export function timesBetter(now, first, { exams = [41, 42, 43], seconds = 60, size = 24 } = {}) {
  const meals = group => exams.reduce((sum, seed) => sum + trial(group, { seed, seconds, size }), 0);
  return meals(now) / meals(first);
}
