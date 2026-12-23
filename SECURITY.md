# Security

Otherworld reads your chat files and can listen on your network. If you find a hole in it, please use "Report a
vulnerability" on the Security tab of this repository, not a public issue.

What it promises. `otherworld prove` ([src/prove](src/prove)) and `cargo test` check it with made-up agents:

- Out of the box it answers only its own computer. With the network on, only somebody with a secret gets in. Everybody
  else gets the empty page, the files of the worlds and `{"ok":true}`, and nothing about your agents. The one exception
  is `--public-read`, in the settings `"public_read": true`. It is off, and it lets anybody who reaches the port look.
  Websites still cannot: the hub then has to be called by its address or by a name of your own network.
- There are two secrets. Your other computers use the full one: it can look, send agents and open their links. A tablet or
  phone gets the second one, in its address, and the browser there remembers it. It can look and do nothing else.
- Text from prompts and replies is not shown and not sent, unless you turn that on. Each computer decides it for what it
  sends. What you write into a feed of your own is shown, up to 200 characters.
- The titles of your chats are shown, because they tell you which chat needs you. Claude Code and Codex make them up from
  what you asked, so they tell what a chat is about. A title that only repeats a prompt is not used. Of a very long chat
  only the start and the end are read, so a prompt in between can be missed. To be sure,
  `otherworld setup --yes --titles off` shows the project and a number instead.
- A tap can only open the link its agent came with, only of a known kind, and never through a shell.
- The command that brings a chat back holds the full path of its folder and goes from a helper to the hub. Only the hub's
  own screen and the holder of the full secret get it. A screen that can only look does not.
- Other websites cannot read it or press its buttons.

What you have to do yourself:

- **Keep it off the open internet.** The connection is plain HTTP. Use it at home or over Tailscale or WireGuard, not on a
  network you do not trust.
- **Add only worlds you trust.** A world is code that runs in the page, so it sees what the page sees.
- **Behind a proxy (nginx, a tunnel), pass on who is calling.** The hub cannot always tell the visitors of a proxy from its
  own screen, and they would get full access. So the proxy has to add `X-Forwarded-For` to every request. In nginx:
  `proxy_set_header X-Forwarded-For $remote_addr;`. Only that the header is there counts, so nobody gains anything by
  sending one. To pass on the `Host` header is not enough, because a visitor can write any name into it. Then ask for
  `/api/state` through the proxy, without a secret. The answer has to be 401 or 403.
