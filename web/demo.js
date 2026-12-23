// A made-up two minutes with three computers and nine agents, in the same shape as GET /api/state. It runs in the page, so
// it also works on a plain web host. Nobody's real work is in here.

const MIN = 60, LOOP = 128;
const HOSTS = [
  { id: 'studio-mac', label: 'Studio Mac', os: 'macos', cpu: 34, ram: [15.2, 32], temp: 58, gpu: 22 },
  { id: 'office-pc', label: 'Office PC', os: 'windows', cpu: 61, ram: [22.7, 64], temp: 66, gpu: 74 },
  { id: 'laptop', label: 'Laptop', os: 'linux', cpu: 18, ram: [7.9, 16], temp: 49, bat: 82 },
];
// [from second, state or activity, why]; an activity means working
const CAST = [
  { id: 'claude:checkout', h: 0, name: 'Checkout page', project: 'shop-web', p: 'claude', model: 'Sonnet', born: 52, runs: 164, tier: 3,
    s: [[0, 'edit'], [9, 'run'], [18, 'needs', 'question'], [44, 'edit'], [70, 'web'], [84, 'edit'], [104, 'run']] },
  { id: 'codex:auth', h: 0, name: 'Auth migration', project: 'web-api', p: 'codex', model: 'GPT', born: 140, runs: 421, tier: 4,
    s: [[0, 'read'], [14, 'edit'], [33, 'run'], [52, 'think'], [66, 'edit'], [92, 'run'], [112, 'read']] },
  { id: 'claude:docs', h: 2, name: 'Docs site', project: 'docs', p: 'claude', model: 'Sonnet', born: 33, runs: 58, tier: 2,
    s: [[0, 'web'], [12, 'edit'], [38, 'talk'], [50, 'done'], [108, 'read'], [118, 'web']] },
  { id: 'codex:tests', h: 1, name: 'Nightly tests', project: 'web-api', p: 'codex', model: 'GPT', born: 21, runs: 35, tier: 1,
    s: [[0, 'run'], [30, 'read'], [41, 'run'], [72, 'failed'], [100, 'run']] },
  { id: 'claude:search', h: 1, name: 'Search index', project: 'search', p: 'claude', model: 'Opus', born: 96, runs: 233, tier: 3,
    s: [[0, 'think'], [20, 'read'], [47, 'edit'], [64, 'run'], [88, 'think'], [101, 'edit']] },
  { id: 'gemini:notes', h: 2, name: 'Release notes', project: 'shop-web', p: 'gemini', model: 'Pro', born: 12, runs: 14, tier: 0,
    s: [[0, 'done'], [26, 'talk'], [40, 'edit'], [77, 'web'], [96, 'done']] },
  { id: 'claude:images', h: 1, name: 'Image pipeline', project: 'media', p: 'claude', model: 'Sonnet', born: 64, runs: 121, tier: 2,
    s: [[0, 'run'], [35, 'edit'], [58, 'run'], [80, 'needs', 'approval'], [106, 'run']] },
  { id: 'codex:import', h: 2, name: 'Data import', project: 'warehouse', p: 'codex', model: 'GPT', born: 44, runs: 77, tier: 2,
    s: [[0, 'edit'], [16, 'think'], [29, 'run'], [60, 'edit'], [90, 'read'], [110, 'run']] },
  { id: 'claude:landing', h: 0, name: 'Landing page', project: 'shop-web', p: 'claude', model: 'Haiku', born: 190, runs: 92, tier: 2, s: [[0, 'idle']] },
];
const LINE = { edit: 'Editing files', read: 'Reading files', run: 'Running a command', web: 'Looking things up', think: 'Thinking', talk: 'Writing a reply',
  done: 'Finished, your turn', failed: 'Stopped with an error', idle: 'Nothing to do' };
const WHY = { question: 'Asked you a question', approval: 'Wants your OK', plan: 'Has a plan for you' };
const ACT = ['edit', 'read', 'run', 'web', 'think', 'talk'];

export function demoState(sec) {
  const t = ((sec % LOOP) + LOOP) % LOOP, now = Date.now() / 1000, zero = now - t;
  const agents = CAST.map(c => {
    let k = 0;
    while (k < c.s.length - 1 && c.s[k + 1][0] <= t) k++;
    const [from, what, why] = c.s[k], working = ACT.includes(what), state = working ? 'working' : what;
    // when this state (not this activity) began
    let j = k;
    while (working && j > 0 && ACT.includes(c.s[j - 1][1])) j--;
    const began = j === 0 ? zero - 4 * MIN : zero + c.s[j][0];
    return { id: c.id, host_id: HOSTS[c.h].id, host_label: HOSTS[c.h].label, name: c.name, project: c.project, provider: c.p, model: c.model, state,
      why: why || null, activity: working ? what : what === 'needs' ? 'talk' : 'other', line: why ? WHY[why] : LINE[what], state_s: began,
      since_s: now - c.born * MIN, updated_s: zero + from, runs: c.runs + Math.floor(sec / 9), tier: c.tier, cost_usd: null, source: 'demo',
      open: { link: false, cmd: `cd ~/code/${c.project} && ${c.p === 'codex' ? 'codex resume' : c.p} ${c.id.split(':')[1]}` } };
  });
  const n = (h, s) => agents.filter(a => a.host_id === h && a.state === s).length;
  const machines = HOSTS.map((h, i) => ({ id: h.id, label: h.label, color_idx: i, status: 'ok', age_s: 1, err: '',
    metrics: { os: h.os, cpu_pct: Math.round(h.cpu + 14 * Math.sin(sec / 7 + i * 2)), ram_used_gb: h.ram[0] + 0.6 * Math.sin(sec / 19 + i), ram_total_gb: h.ram[1],
      temp_c: h.temp + Math.round(3 * Math.sin(sec / 23 + i)), gpu_util_pct: h.gpu ? Math.round(h.gpu + 9 * Math.sin(sec / 5)) : null, battery_pct: h.bat || null },
    waiting: n(h.id, 'needs'), working: n(h.id, 'working'), failed: n(h.id, 'failed'), done: n(h.id, 'done') }));
  return { version: 'demo', now_s: now, demo: true, hub: { id: 'studio-mac', label: 'Studio Mac' }, can_open: false, show_text: false, ui: {}, machines, agents, alerts: [] };
}
