# Otherworld

Your AI coding agents, from all your computers, live on your other screen.
When one of them needs you, it turns amber.

![A pixel village at dusk. Every villager is a coding agent. One of them turns amber and walks to the gate, and a card says: Checkout page asked you a question.](docs/village.gif)

I run a lot of coding agents at once. One of them stops to ask me something, its tab slides out of sight, I answer late,
and by then I have forgotten what I was doing. So I gave them the screen I wasn't using.

## What it tells you

**Amber means an agent needs you. Nothing else is ever amber.** A card says which one, on which computer, and for how
long. Tap it to see more, and to copy the command that brings the chat back. When the chat has a link, there is a button
that opens it. A tablet or a phone can only look.

The others you can tell apart by what they do. A working one is busy, and in the village its place says with what: the
forge is editing, the library is reading, the arena is running commands. A finished one comes home with a green check. A
failed one is rose and stands still. One with nothing to do goes for a walk.

## Install

macOS and Linux:

```sh
curl -fsSL https://github.com/Siernzrange28/otherworld/releases/latest/download/install.sh | sh
```

Windows, in PowerShell:

```powershell
irm https://github.com/Siernzrange28/otherworld/releases/latest/download/install.ps1 | iex
```

It checks the download against the release's `SHA256SUMS`, puts the program in `~/.local/bin` (on Windows in
`%LOCALAPPDATA%\Programs\otherworld`), without `sudo`, and asks a few short questions. Then the world is on your spare
screen, and it comes back after a restart. No spare screen? Open the address it prints in a browser, usually
<http://127.0.0.1:8880>, or use a tablet or a phone. If your terminal does not find `otherworld`, the installer says
what to do.

It runs on macOS, on 64-bit Windows, and on Linux with an x86-64 or arm64 chip. To fill the spare screen it needs Chrome,
Edge, Brave, Chromium, Vivaldi or Firefox, and on Linux also `xrandr`.

Or let your agent do it. Paste this into Claude Code or Codex:

> Install Otherworld for me. Follow https://raw.githubusercontent.com/Siernzrange28/otherworld/main/INSTALL-FOR-AGENTS.md

Only want to look? `otherworld --demo` prints an address with made-up agents.

## More than one computer

`otherworld link` gives you one line to paste on the other computer. Its agents walk in a few seconds later, with a
house of their own. For a tablet or a phone, move the mouse, press "Another screen or computer" and scan the code. Both
need the network on. Setup asks you about that.

## 28 worlds

![Sixteen of the worlds: a space station, a reef, an office, a harbor, a kitchen, lanterns, a hive, birds on a wire, an aurora, a sunset drive, a DJ booth, a departure board, a metro map, Chicago, Tokyo and Paris.](docs/worlds.jpg)

Press `W` to choose. The eleven cities have their real skylines, simplified from OpenStreetMap, and the sky follows your
clock.
Press `S` on the computer that shows the world, and it moves to the music the microphone hears. Nothing of that is
recorded or sent.

### The living pond

![A dark pond with glowing creatures swimming between lily pads. A card shows one creature's DNA and its brain at work.](docs/pond.webp)

Nobody animated these creatures. Each one has 120 genes that make its body, its senses and a small brain. It learns what
is good to eat while it lives. One that finds enough food has children, with a mate when one is near, so the children get
genes from both, plus a few mutations. One that finds too little starves. No score picks the winners.

Your agents feed the pond. Work gives off food. An agent that waits for you gives none, so its corner goes hungry until
you answer. A finished one throws a feast and, if there is room, leaves an egg with its colours and the brain of a grown
creature nearby.

Does it really evolve? I let twenty ponds run for 24 minutes and then put the creatures through the same test as the first
ones of their pond: find food, by their genes alone, with nothing learned. They found 3 to 14 times as much, 8 times in the
middle. In twenty more ponds a lottery decided who starves and who has children. There it was 0.1 to 2.8 times, 1.2 in the
middle. Check it yourself: `node tests/evolve.mjs`, in a copy of the source.

### Your own

A world is one JavaScript file. [docs/WORLDS.md](docs/WORLDS.md) shows how, with a complete one in about forty lines. Or
tell your agent: "Read docs/WORLDS.md and make me a world where every agent is a train." It is code that runs in the page,
so only add one you trust.

## How it knows

- **Claude Code and Codex:** it reads the chat files they keep on your computer, the 40 newest of each, and changes nothing
  in them. No account, no key.
- **Exact alerts, if you want them:** setup can add a small hook to Claude Code, so a question shows up within seconds.
  Without it, a chat that waits for permission looks just like a slow command, so it turns amber a minute and a half late,
  and now and then not at all.
- **[Caprock](https://github.com/dspv/caprock):** if it runs on your computer, it is used too.
- **Anything else:** a small JSON file adds agents from any tool. See [docs/API.md](docs/API.md).

## Private by default

- It answers only your own computer until you turn the network on. After that, only somebody with the secret gets in.
- Chat titles and project names are shown, and a title tells what a chat is about. `otherworld setup --yes --titles off`
  hides them: a chat is then called after its project. Text from your prompts and replies is not shown, unless you set
  `"show_text": true` in `~/.config/otherworld/config.json` (Windows: `%APPDATA%\otherworld\config.json`) and run
  `otherworld restart`.
- It talks to your own computers and to nobody else: no telemetry, no update check.
- The connection is plain HTTP. Use it at home or over Tailscale, not on the open internet. If you put a proxy in front
  of it, read [SECURITY.md](SECURITY.md) first.

## Small

Rust's standard library and plain JavaScript, no packages from anybody else. On my Linux laptop the program uses under 5 MB
of memory and far less than 1 % of one processor core. The browser window with the world comes on top of that. It slows
down when nothing happens.

## Every day

| | |
| --- | --- |
| `otherworld open` | Put the world full screen on the spare screen |
| `otherworld status` | Is it running, where, and what does it see |
| `otherworld setup` | Change an answer |
| `otherworld uninstall` | Stop it, and take it out of the login items and the Claude settings. It says what is left |

On the page: `W` worlds, `L` all agents, `S` sound, `F` full screen. Or move the mouse, and the buttons appear.

## Build it yourself

With Rust 1.78 or newer: `cargo build --release`, or `./install.sh --from-source` on macOS and Linux.
`otherworld prove` runs the program on your computer with made-up agents and checks what it promises.
[CONTRIBUTING.md](CONTRIBUTING.md) has the rest.

## License

MIT, see [LICENSE](LICENSE). The skylines come from OpenStreetMap and keep its license, see [NOTICE](NOTICE).
