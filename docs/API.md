# Otherworld: how the parts talk

One binary. One computer is the **hub** (it draws the screen). Every other computer is a **helper** and pushes what its
agents are doing to the hub. The page in the browser asks the hub every two seconds, and every six while nobody sees it.

## Who may do what

| Caller | Read state | Tap to open, link panel | Push |
| --- | --- | --- | --- |
| The hub's own screen (loopback peer **and** a loopback `Host` header) | yes | yes, with `X-Otherworld: 1` | needs the token |
| `Authorization: Bearer <token>` | yes | yes, with `X-Otherworld: 1` | yes |
| `Authorization: Bearer <view_token>` (a tablet or phone you paired) | yes | no | no |
| Anybody else | no (401), unless the hub runs with `--public-read` and is called by a name of your own network | no | no |

- The page itself, its files and `/custom/<name>.js` need no token: there is nothing private in them.
- `GET /api/health` answers everybody with `{"ok": true}`, and with more to those who may read the state.
- A request that came through a proxy is not the hub's own screen. The hub knows a proxy by what no browser sends: a
  `Forwarded`, `Via`, `X-Forwarded-…`, `X-Real-IP`, `X-Client-IP`, `True-Client-IP`, `CF-Connecting-IP` or
  `Tailscale-User-…` header, `Connection: close`, or HTTP/1.0.
- A proxy in front of the hub has to add `X-Forwarded-For`. The hub cannot tell the visitors of a proxy that hides itself
  from its own screen, and they would get full access. To pass on the `Host` header is not enough: a visitor can write any
  name into it.
- A hub that listens on one address of the network only also listens on `127.0.0.1`, for its own screen. So that screen
  never needs a token, and the hub puts none into a command line or into the log.
- With `--public-read` the hub has to be called by its address or by a name of your own network: one without a dot, or
  one that ends in `.local`, `.lan`, `.home`, `.home.arpa`, `.internal`, `.localdomain` or `.ts.net`. A website can make
  a name of its own lead to your computer, so by any other name the hub asks for a token.
- The hub does not start when both tokens are the same.

Tokens are never accepted in a query string. A paired screen gets its token in the page address after `#t=`, which a
browser never sends to a server; the page keeps it in `localStorage` and removes it from the address bar.
`X-Otherworld: 1` is a header another website cannot send to the hub without the hub's permission (which it never gives).

## `GET /api/state`

An example, shortened, with one computer and one of its agents:

```json
{
  "version": "1.0.1", "now_s": 1790000000, "demo": false,
  "hub": { "id": "studio-mac", "label": "Studio Mac" },
  "can_open": true, "show_text": false,
  "ui": { "world": "quest", "chime": false },
  "machines": [
    { "id": "studio-mac", "label": "Studio Mac", "color_idx": 0, "status": "ok", "age_s": 1, "err": "",
      "metrics": { "os": "macos", "cpu_pct": 34.0, "ram_used_gb": 11.4, "ram_total_gb": 24.0, "temp_c": 58, "gpu_util_pct": 18, "battery_pct": 92 },
      "waiting": 1, "working": 1, "failed": 0, "done": 1 }
  ],
  "agents": [
    { "id": "claude:1f0c…", "host_id": "studio-mac", "host_label": "Studio Mac",
      "name": "Auth migration", "project": "web-api", "provider": "claude", "model": "Sonnet",
      "state": "needs", "why": "question", "activity": "talk", "line": "Asked you a question",
      "state_s": 1789999580, "since_s": 1789990000, "updated_s": 1789999580,
      "runs": 142, "tier": 4, "cost_usd": 1.84, "source": "local-claude",
      "open": { "link": false, "cmd": "cd '/projects/web-api' && claude --resume 1f0c…" } }
  ],
  "totals": { "waiting": 1, "working": 1, "failed": 0, "done": 1, "hosts_ok": 1, "hosts_stale": 0, "hosts_offline": 0 },
  "alerts": []
}
```

- `name`: the title of the chat, or its project and a number when it has none. Claude Code, Codex and the programs around
  them make titles up from what was asked, so a title tells what a chat is about. A title that only repeats a prompt is
  not used. `"show_titles": false` calls every chat after its project, also the ones that helpers send. The names in a
  feed are not changed.
- `state`: `needs` (waits for you), `working`, `failed`, `done` (finished, your turn), `idle`.
- `why`, only with `needs`: `question`, `approval`, `plan`, or `other` when it is not known.
- `state_s`: when the current state began. `since_s`: when the session began (never changes, so a building keeps its plot).
- `activity`: `edit`, `read`, `run`, `web`, `think`, `talk`, `other`.
- `line`: a short plain status. **By default it is written by Otherworld from the activity, never from the text of a
  prompt or a reply.** `"show_text": true` in `config.json` turns the text on. A feed's own `line` is always shown, up to
  200 characters.
- `open`: `null`, or what a tap can do. `link` is true when `POST /api/open` will work. `cmd` is a command to paste in a
  terminal. It holds the full path of the chat's folder and goes from a helper to the hub; only the hub's own screen and
  the holder of the full token get it. A view-only caller gets neither.

## `POST /api/open`

`{"host_id": "studio-mac", "id": "claude:1f0c…"}` opens that agent's own link on the hub, with the system's opener and
never through a shell. Only these link types: `https`, `http`, `vscode`, `vscode-insiders`, `cursor`, `windsurf`, `zed` and
`t3code` (T3 Code).
The page sends an id, never a link.

## `GET /api/link`

For the "put it on another screen" panel: `{"lan": true, "urls": ["http://192.168.1.20:8880"], "view_token": "…"}`.
`lan` is false when the hub only listens to itself. A view-only caller gets a 403.

## `GET /api/worlds` and `GET /custom/<name>.js`

`{"custom": ["my-world.js"]}`: worlds from `~/.config/otherworld/worlds/` (Windows: `%APPDATA%\otherworld\worlds\`).
The list is for those who may read the state. The files need no token. See [WORLDS.md](WORLDS.md).

## `POST /api/push`

What a helper sends every few seconds: `{"host_id", "host_label", "sent_at_s", "own_names", "metrics", "agents": […]}`,
agents as above, but with `open_cmd` (the `cmd` of `open`) and `open_url` (a link, which the hub keeps to itself) in
place of `open`. Token only, at most 500 agents.

`sent_at_s` is when it was sent, by the clock of the helper. The hub counts all times in the push from there, so a clock
that is wrong does no harm. Up to five seconds are left alone, because a push is on its way for a moment.

`own_names` is `true` when no name in it was made by Caprock, where a name can be text from a prompt. Without it, a hub
that shows no text calls those chats after their project.

## Feeds: show anything else

Any tool can add agents by writing `<name>.json` into `~/.config/otherworld/feeds/` (Windows:
`%APPDATA%\otherworld\feeds\`). Write it again when something changes. Up to 200 agents and 2 MB per file.

```json
{ "agents": [ { "id": "ci-1", "name": "CI", "state": "working", "activity": "run", "line": "Running tests", "updated_s": 1790000000,
  "open_url": "https://ci.example.com/run/1" } ] }
```

What nobody updates goes quiet: `working` and `needs` after four hours, `done` after half an hour, counted from the times in
the file, or from the file's own when it says none. A `failed` one stays until you write the file again or remove it.
