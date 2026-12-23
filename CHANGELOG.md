# Changelog

## 1.0.1

Small gaps, closed. None of them mattered in the usual setup.

- A hub that listens on one address of the network only put the secret of its own screen into the command line of the
  browser, where others with an account on that computer could read it, and sometimes into the log. Now that screen
  needs no secret.
- `status`, `open`, `link` and `setup` sent the full secret to whatever answers on the port of the hub on this computer,
  also when that was another program. The hub wants no secret from there, so now they send it none.
- With `--public-read`, a website you visit could have read the names of your agents by making a name of its own lead to
  your computer. Now the hub only answers without a secret when it is called by its address or by a name of your own
  network.
- A helper that shows text could send a hub that shows none the chat names of Caprock, which can come from a prompt. Now
  the hub calls those chats after their project.

## 1.0.0

The first release.

- Your Claude Code and Codex chats, from all your computers, as one living world on a spare screen. Other tools join through
  Caprock or a small JSON file.
- Amber means an agent needs you, and nothing else. A card says who, where and for how long.
- 28 worlds, among them a village, a space station, a reef, eleven city skylines, and a pond whose creatures have DNA,
  learn and evolve. Your own world is one JavaScript file.
- One command installs it on macOS, Linux or Windows, and a few questions set it up. `otherworld uninstall` stops it and
  takes it out of the login items and the Claude settings.
- Private by default: it answers only its own computer. It shows the titles of chats, and no text from prompts or replies.
