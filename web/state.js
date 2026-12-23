// What the page believes. The hub's answer goes in; the agents and computers that a world may show come out. (MIT License)
// Nothing in here touches the page, so tests/state.test.mjs can check it in plain Node.
//
// The one rule: amber means an agent needs you now. What a computer said before it went silent is not now. Its agents stay
// in the picture, asleep and without colour, and the words say what was last heard.
import { MACHINE_COLORS, clamp, hash } from './engine.js';

export const RANK = { needs: 4, failed: 3, working: 2, done: 1, idle: 0 };
const SAME = 5;                                      // seconds: two computers' clocks may tell the start of one wait this differently
const MAKER = { claude: 'Claude', codex: 'Codex', gemini: 'Gemini' };

function codeOf(label, taken) {
  const word = String(label).toUpperCase().replace(/[^\p{L}\p{N} -]/gu, ' ').trim().split(/[ -]+/)[0] || 'PC';
  let c = word.slice(0, 6), n = 2;
  while (taken.has(c)) c = word.slice(0, 5) + n++;
  taken.add(c);
  return c;
}

// st: the answer of api/state, or null while there is none. at: when it came (seconds). lost: the hub has gone silent since.
// seen: agent -> [state, since], what you said "Got it" to.
export function picture(st, { at = Date.now() / 1000, lost = false, seen = new Map() } = {}) {
  st = st || {};
  const skew = clamp(at - (st.now_s || at), -86400, 86400), taken = new Set(), given = st.agents || [];
  const ms = (st.machines || []).slice().sort((a, b) => a.color_idx - b.color_idx);
  const hosts = ms.map((m, i) => {
    const gone = lost || m.status !== 'ok';
    return { ...m, label: m.label || m.id, code: codeOf(m.label || m.id, taken), color: MACHINE_COLORS[(m.color_idx ?? i) % 6], load: gone ? null : (m.metrics && m.metrics.cpu_pct || 0) / 100,
      gone, status: gone ? 'offline' : 'ok', waited: gone ? m.waiting || 0 : 0, ...(gone ? { waiting: 0, working: 0, failed: 0, done: 0 } : {}) };
  });
  // a world has room for six computers: those with agents first
  const busy = hosts.length > 6 ? hosts.filter(m => given.some(a => a.host_id === m.id)).slice(0, 6) : hosts, machines = busy.length ? busy : hosts.slice(0, 1);
  const all = given.map(a => {
    let mi = machines.findIndex(m => m.id === a.host_id);
    if (mi < 0) mi = Math.floor(hash(a.host_id) * Math.max(1, machines.length));
    const host = hosts.find(h => h.id === a.host_id) || machines[mi], gone = lost || !host || host.gone, since = (a.state_s || st.now_s || at) + skew;
    // the same id may exist on two computers, so everything on the page goes by both
    const id = `${a.host_id}/${a.id}`, ok = seen.get(id), quiet = !!ok && ok[0] === a.state && Math.abs(ok[1] - since) <= SAME;
    return { id, own: a.id, host_id: a.host_id, host, name: a.name || a.project || MAKER[a.provider] || 'Agent', project: a.project || '', provider: a.provider || 'other', model: a.model || '',
      state: gone || quiet ? 'idle' : a.state, said: a.state, gone, quiet, why: a.why || '', activity: a.activity || 'other', line: a.line || '', since, born: a.since_s || 0,
      tier: clamp(a.tier | 0, 0, 4), open: a.open || null, mi, machine: machines[mi], color: host ? host.color : MACHINE_COLORS[0] };
  });
  const age = (a, b) => a.born - b.born || (a.id < b.id ? -1 : 1), count = { needs: 0, failed: 0, working: 0, done: 0, idle: 0 };
  for (const a of all) if (a.state in count) count[a.state]++;
  return { hosts, machines, all, lost, count,                          // count: everybody, also those a world has no room for
    agents: all.filter(a => a.state !== 'idle').sort((a, b) => RANK[b.state] - RANK[a.state] || b.since - a.since).slice(0, 12).sort(age),
    idle: all.filter(a => a.state === 'idle' && !a.quiet).sort((a, b) => b.since - a.since).slice(0, 6).sort(age),
    waiting: all.filter(a => a.state === 'needs').sort((a, b) => a.since - b.since),
    byId: new Map(all.map(a => [a.id, a])) };
}

// What happened between two answers. heard: agent -> [state, since] as last told; it is brought up to date here.
// Returns [{ kind: 'needs' | 'done' | 'failed', agent }]: nothing on the first look, because then everything is new. A
// second question is news too, even if nobody saw the work in between.
export function news(heard, all, first = false) {
  const out = [];
  for (const a of all) {
    const was = heard.get(a.id);
    if (a.gone) continue;
    heard.set(a.id, [a.said, a.since]);
    if (first || a.quiet) continue;
    const again = !was || was[0] !== a.said || a.since - was[1] > SAME;
    if (a.said === 'needs' && again) out.push({ kind: 'needs', agent: a });
    else if (was && was[0] !== a.said && (a.said === 'failed' || (a.said === 'done' && was[0] === 'working'))) out.push({ kind: a.said, agent: a });
  }
  if (heard.size > all.length + 400) for (const id of heard.keys()) if (!all.some(a => a.id === id)) heard.delete(id);
  return out;
}

// "Got it" lasts until the agent does something else. An agent that is away just now keeps its place on the list.
export function forget(seen, all) {
  let changed = false;
  for (const a of all) {
    const s = seen.get(a.id);
    if (s && !a.gone && !a.quiet) { seen.delete(a.id); changed = true; }
  }
  while (seen.size > 200) { seen.delete(seen.keys().next().value); changed = true; }
  return changed;
}
