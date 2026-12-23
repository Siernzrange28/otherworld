# Contributing

Ideas, bug reports and new worlds are welcome. For a bug, `otherworld status` and your system are enough to start
with. It names your computers, addresses and folders, so take out what others should not see. Please never paste your
`config.json`: it holds the secret of your screen.

## The easiest thing to add: a world

One JavaScript file, no build step. [docs/WORLDS.md](docs/WORLDS.md) explains it, and
[docs/examples/fireflies.js](docs/examples/fireflies.js) is a complete one in about forty lines. Put yours in your own
worlds folder first, live with it for a day, then open a pull request that adds it to `web/worlds/` and to
`web/worlds/index.js`.

## The rules that keep it useful

1. **Amber `#FFB020` means "an agent needs you", and nothing else.** No lamp, no window, no sunset.
2. **Never claim what is not known.** A computer that went silent is "offline", not "0 agents". An agent that is silent
   is not "72 % done".
3. **Private by default.** Text from prompts and replies stays out unless the person turned it on.
4. **No dependencies.** The program is Rust's standard library, the page is plain JavaScript.
5. **Light.** It runs all day next to real work.

## Working on it

```sh
cargo run -- serve --demo --web-dir web   # prints an address with the page from your folder: save, reload
cargo test                                # the program and setup, on macOS and Linux also install.sh from beginning to end
cargo run -- prove                        # a hub, helpers and made-up agents, over real connections
node --test tests/*.test.mjs              # what the page believes, and the life in the pond
```

`src/` has the program: `sources/` reads the agents, `server.rs` answers the page, `setup.rs`, `service.rs` and
`display.rs` put it on a computer. `web/` has the page: `screen.js` runs it, `state.js` decides what it believes,
`engine.js` is what every world gets, `life.js` is the life in the pond. [docs/API.md](docs/API.md) describes what goes over the wire.

Made-up names only in tests and pictures, please: no real people, computers or projects.
