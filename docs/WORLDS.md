# Make your own world

A world is one JavaScript file. Put it in the worlds folder and it shows up in the picker under "Yours":

| | |
| --- | --- |
| macOS, Linux | `~/.config/otherworld/worlds/` |
| Windows | `%APPDATA%\otherworld\worlds\` |

Names use letters, digits, `-` and `_`, begin with a letter or a digit, and end in `.js`. No build step, no packages: save
the file, open the picker again.

**Start from [`examples/fireflies.js`](examples/fireflies.js)**, a complete world in about forty lines. Or ask your coding
agent: "Read docs/WORLDS.md and make me a world where every agent is a train."

**A world is a program. Only use files you trust.** It runs inside the page and can do what the page can: read what your
agents are called, read the secret of a paired screen, ask the hub to open a chat, send you to another address. The page
starts it when you choose it, not before.

## What a world is

```js
export default {
  id: 'fireflies', name: 'Fireflies', accent: [190, 242, 100],
  init(env) { return { spots: [] }; },      // once, and again when the screen, the computers or an open list change it
  frame(ctx, state, env) { /* draw */ },    // every frame, on a 2D canvas
};
```

`ctx` is a normal canvas context. One unit is one CSS pixel on a normal monitor; a bigger monitor gets the same picture,
larger. `(0, 0)` is the top left.

Each frame, put where your agents stand in `state.spots = [{ id, x, y, r }]`. The page hangs the names there and opens the
agent when somebody taps near it. `state.signs = [{ id, x, y }]` does the same for a computer's name. No name covers what
you list in `state.free = [[x, y, w, h]]`. If your world writes the names itself, say `names: true`.

## What it gets: `env`

| | |
| --- | --- |
| `w`, `h`, `layout` | the size, and `'wide'`, `'tall'` or `'strip'` |
| `x0`, `x1`, `y0`, `y1` | keep the agents between `x0` and `x1` and above `y1`; put nothing you need to read above `y0` (the call card sits there) |
| `t`, `dt` | seconds since the start, and since the last frame |
| `agents` | at most 12, in a steady order: `{ id, name, state, activity, line, provider, since, tier, color, machine, mi }`; `id` is one of a kind across all computers |
| `agents[].state` | `'working'`, `'needs'`, `'failed'` or `'done'` |
| `agents[].activity` | `'edit'`, `'read'`, `'run'`, `'web'`, `'think'`, `'talk'` or `'other'` |
| `agents[].tier` | 0 to 4: how much it has done so far |
| `idle` | the same, at most 6: agents with nothing to do, and those of a computer that has gone silent |
| `count` | how many there are of each state, also those beyond the 12: `{ needs, working, failed, done, idle }`. It can be missing: `countOf(env, 'needs')` takes care of that |
| `machines` | at most 6, and none before the first computer is heard: `{ id, label, code, color, status, waiting, working, failed, done, load }`. `machinesOf(env)` always gives at least one |
| `audio` | `{ level, bass, mid, high, kick, beat, bands[16] }`, all 0 to 1, zeros while the sound is off; `kicks` counts them, `since` is the seconds since the last one |
| `taps` | taps on the world itself since the last frame, `[{ x, y }]` |
| `clock` | `{ h, m, s, ms, weekday, day, month, year }`, the time of this screen |
| `sun` | `{ height, day, glow }`: degrees above the horizon, daylight 0 to 1, and dawn or dusk 0 to 1 |
| `rest` | 0 awake, 1 resting: nothing has happened for a while, so slow down and dim a little |
| `makeCanvas(w, h)` | an offscreen canvas: draw once what does not move |

`import { … } from '/engine.js'` gives you what every built-in world uses: `needsPulse`, `hash`, `rng`, `rgba`,
`drawBadge`, `drawBot`, `drawAgent`, `machinesOf`, `countOf` and the colours. `/worlds/kit.js` has more: glows, stars, text that fits,
gliding, who stands where. `/life.js` is the life of the pond, without any drawing: `new Life({ w, h })`, `tick()`, `feed()`.

## The rules

1. **Amber `#FFB020` means one thing: an agent needs you.** Nothing else is ever amber: no lamp, no sun, no window.
2. **Working moves. Failed is rose and perfectly still. Done gets a green check.**
3. **An agent keeps its place.** Do not shuffle them when one comes or goes.
4. **Say nothing you do not know.** If you cannot tell what an agent is doing, show it working, not "72 % done".
5. **Original art only.** No logos, brands or characters.
6. **Stay light.** Draw what does not move once, on a canvas of its own. Aim for a few milliseconds a frame: this runs all
   day next to real work.

If your world throws an error, the page wipes it and starts it again a second later. After three times it takes another
world. The browser's console says what went wrong.

Try it without real agents: `otherworld --demo`.
