// What the page believes about agents and computers, checked without a page: node --test tests/state.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import { picture, news, forget } from '../web/state.js';
import { countOf } from '../web/engine.js';

const NOW = 1_800_000_000;
const machine = (id, more) => ({ id, label: id.toUpperCase(), color_idx: 0, status: 'ok', waiting: 0, working: 0, failed: 0, done: 0, metrics: { cpu_pct: 20 }, ...more });
const agent = (host_id, id, state, more) => ({ host_id, id, name: `${id} on ${host_id}`, state, state_s: NOW - 100, since_s: NOW - 900, activity: 'edit', ...more });
const answer = (machines, agents) => ({ now_s: NOW, machines, agents });

test('a computer that went silent raises no alarm, and its agents stay as last heard', () => {
  const st = answer([machine('desk'), machine('laptop', { color_idx: 1, status: 'stale', waiting: 1, working: 1 })],
    [agent('desk', 'a', 'working'), agent('laptop', 'b', 'needs'), agent('laptop', 'c', 'working')]);
  const p = picture(st, { at: NOW });
  assert.equal(p.waiting.length, 0);
  assert.deepEqual(p.agents.map(a => a.own), ['a']);
  assert.deepEqual(p.idle.map(a => [a.own, a.state, a.said, a.gone]), [['b', 'idle', 'needs', true], ['c', 'idle', 'working', true]]);
  const laptop = p.hosts.find(h => h.id === 'laptop');
  assert.deepEqual([laptop.status, laptop.waiting, laptop.working, laptop.waited], ['offline', 0, 0, 1]);
});

test('when the hub is gone nothing on the page is amber any more', () => {
  const st = answer([machine('desk', { waiting: 1 })], [agent('desk', 'a', 'needs'), agent('desk', 'b', 'failed')]);
  assert.equal(picture(st, { at: NOW }).waiting.length, 1);
  const p = picture(st, { at: NOW, lost: true });
  assert.equal(p.waiting.length + p.agents.length, 0);
  assert.ok(p.machines.every(m => m.status === 'offline'));
  assert.equal(p.all.find(a => a.own === 'a').said, 'needs', 'what was last heard is still known');
});

test('the same id on two computers is two agents', () => {
  const p = picture(answer([machine('desk'), machine('laptop', { color_idx: 1 })], [agent('desk', 'ci-1', 'needs'), agent('laptop', 'ci-1', 'done')]), { at: NOW });
  assert.equal(p.byId.size, 2);
  const [a, b] = p.all;
  assert.notEqual(a.id, b.id);
  assert.deepEqual([a.own, a.host_id, b.own, b.host_id], ['ci-1', 'desk', 'ci-1', 'laptop']);
  assert.equal(p.waiting.length, 1);
  const seen = new Map([[b.id, ['done', b.since]]]);
  assert.deepEqual(picture(answer([machine('desk'), machine('laptop', { color_idx: 1 })], [agent('desk', 'ci-1', 'done'), agent('laptop', 'ci-1', 'done')]), { at: NOW, seen }).agents.map(x => x.host_id), ['desk']);
});

test('news: a new question, a second one, an agent that starts with one; not the first look, not a silent computer', () => {
  const heard = new Map(), look = (agents, first) => news(heard, picture(answer([machine('desk')], agents), { at: NOW }).all, first).map(n => `${n.kind} ${n.agent.own}`);
  assert.deepEqual(look([agent('desk', 'a', 'needs'), agent('desk', 'b', 'working')], true), []);
  assert.deepEqual(look([agent('desk', 'a', 'needs'), agent('desk', 'b', 'needs')]), ['needs b']);
  assert.deepEqual(look([agent('desk', 'a', 'needs', { state_s: NOW - 98 }), agent('desk', 'b', 'needs')]), [], 'a clock that is two seconds off is no news');
  assert.deepEqual(look([agent('desk', 'a', 'needs', { state_s: NOW - 3 }), agent('desk', 'b', 'needs')]), ['needs a']);
  assert.deepEqual(look([agent('desk', 'a', 'working'), agent('desk', 'b', 'working'), agent('desk', 'c', 'needs')]), ['needs c']);
  assert.deepEqual(look([agent('desk', 'a', 'done'), agent('desk', 'b', 'failed'), agent('desk', 'c', 'needs')]), ['done a', 'failed b']);
  assert.deepEqual(news(new Map(), picture(answer([machine('desk')], [agent('desk', 'd', 'needs')]), { at: NOW }).all).map(n => n.kind), ['needs'], 'the first agent of an empty hub');
  const away = picture(answer([machine('desk', { status: 'stale' })], [agent('desk', 'a', 'needs')]), { at: NOW });
  assert.deepEqual(news(heard, away.all), []);
});

test('"Got it" lasts until the agent does something else, also when nobody was looking', () => {
  const st = since => answer([machine('desk')], [agent('desk', 'a', 'done', { state_s: since })]), id = 'desk/a';
  const seen = new Map([[id, ['done', NOW - 100]]]);
  let p = picture(st(NOW - 100), { at: NOW, seen });
  assert.equal(p.agents.length + p.idle.length, 0);
  assert.equal(forget(seen, p.all), false);
  p = picture(st(NOW - 10), { at: NOW, seen });
  assert.equal(p.agents.length, 1, 'it worked and finished again in the meantime');
  assert.equal(forget(seen, p.all), true);
  assert.equal(seen.size, 0);
});

test('times follow the clock of this screen, whatever the hub’s says', () => {
  const st = { ...answer([machine('desk')], [agent('desk', 'a', 'needs', { state_s: NOW - 60 })]) };
  assert.equal(picture(st, { at: NOW + 5000 }).waiting[0].since, NOW + 5000 - 60);
});

test('a number on the screen counts everybody, also those a world has no room for, and never a silent computer', () => {
  const many = [['needs', 3], ['failed', 1], ['working', 15], ['done', 2], ['idle', 4]].flatMap(([state, n]) => Array.from({ length: n }, (_, i) => agent('desk', `${state}-${i}`, state)));
  const p = picture(answer([machine('desk'), machine('laptop', { color_idx: 1, status: 'stale' })], [...many, agent('laptop', 'x', 'working'), agent('laptop', 'y', 'needs')]), { at: NOW });
  assert.deepEqual(p.count, { needs: 3, failed: 1, working: 15, done: 2, idle: 6 }, 'the two on the silent computer are only last heard');
  assert.equal(countOf({ count: p.count, agents: p.agents.slice(0, 12) }, 'working'), 15);
  assert.equal(countOf({ count: null, agents: [{ state: 'working' }, { state: 'done' }] }, 'working'), 1, 'a small picture of a world counts whom it shows');
});
