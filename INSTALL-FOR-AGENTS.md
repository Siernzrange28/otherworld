# Install Otherworld: instructions for an AI agent

You are setting this up for a person, on the computer you run on. One command does it. One command stops it again and takes
it out of the login items and the Claude settings (part 5 says what stays).

What it is: one small program. It reads the chats of the coding agents on this computer (it changes nothing in them) and
shows them as a living world on a spare screen. It runs in the background from each login on.

## 1. Ask the person first

Ask these in one message. Do not decide them yourself, because they change what others can see and what is in the person's
Claude settings.

1. Is this the computer with the spare screen? If another computer has it: is Otherworld running there already? Then this
   one only sends its agents, go to part 4. If there is no spare screen at all, install it here: the person opens the address
   in a browser.
2. Do they have agents on other computers, or want to look at it on a tablet or phone? Yes: `--network on`. The program then
   also listens on their own network, and only somebody with the secret code can look or send. No: `--network off`. Only
   this computer can open it.
3. If they use Claude Code: do they want an exact alert when Claude waits for them? Yes: `--hooks on`. It adds small hooks
   to `~/.claude/settings.json` and keeps a backup. No: `--hooks off`. It still sees most waiting chats, some of them later.
4. Is this fine: it starts at each login, opens the world on the spare screen if there is one, and shows the titles of their
   chats on every screen they connect? If not, add `--login off`, `--fullscreen off` or `--titles off`.

## 2. Install and set up

Give what the person answered. `Studio` is an example. Without `--name` it takes the name of the computer.

macOS and Linux. Download first, then run, so a download that fails does not look like success:

```sh
f=$(mktemp) && curl -fsSL -o "$f" https://github.com/Siernzrange28/otherworld/releases/latest/download/install.sh &&
  sh "$f" --yes --json --name "Studio" --network on --hooks on
```

Windows, in PowerShell:

```powershell
& ([scriptblock]::Create((irm https://github.com/Siernzrange28/otherworld/releases/latest/download/install.ps1))) --yes --json --name Studio --network on --hooks on
```

From a copy of the source, with Rust 1.78 or newer, on macOS or Linux:
`./install.sh --from-source --yes --json --name "Studio" --network on --hooks on`

Always give `--yes`. Without it setup asks a person, and stops with 2 when there is none.

When it worked, the last line is a JSON object like this (shortened):

```json
{"ok":true,"running":true,"role":"main","name":"Studio","address":"http://127.0.0.1:8880/","network":true,"starts_at_login":true,"opens_on_spare_screen":true,"hooks":true,"program":"…","did":["…"],"notes":["The world opens on HDMI-1 (1024 x 600)."],"next":"otherworld link","add_a_computer":"otherworld link","undo":"otherworld uninstall"}
```

- There is no JSON line: the download or the installation failed. The output says why.
- `ok` is false: read `error`. The settings are as they were, unless `error` says that this did not work. Correct the
  cause and run it again.
- Tell the person everything in `notes`. A taken port is there, with the port it uses now.
- `next`, `add_a_computer` and `undo` are complete commands for this computer: the next step, the code for another computer
  (part 4), and the way back.
- If the terminal does not find `otherworld` yet, use the path in `program`, in all commands below too.

| It ends with | It means |
| --- | --- |
| 0 | Done |
| 1 | It failed, and the output says why. The settings are as before, and after an update the version from before is back. If even that did not work, it says so |
| 2 | The program is installed, but nobody answered setup, so `ok` is false. Run `otherworld setup --yes --json` with the same options |

## 3. Check that it works

```sh
otherworld status --json
```

It ends with 0 when it is running and with 3 when it is not. Look at these:

| Key | It should be |
| --- | --- |
| `running` | `true` |
| `problem` | `null`. If not, it says in words what is wrong |
| `computers` | Every computer that sends, each with `"status":"ok"` |
| `hub` | `null` on the computer with the screen. On one that sends, `answers` and `sees_this_computer` are `true` |
| `starts_at_login` | `true`, unless you gave `--login off` |
| `spare_screen` | The screen it uses. `null` is fine when none is connected |
| `world_is_open` | `true` when its own browser window is open now. `false` is fine without a spare screen |

Then tell the person the address, and if there is a spare screen, that `otherworld open` puts the world on it. `open
--dry-run` shows the exact command and opens nothing. That command can hold a secret, so do not post it.

## 4. Add another computer, a tablet or a phone

On the computer with the spare screen (if that is not the one you run on, ask the person to do it and to give you the code):

```sh
otherworld link --json
```

- `code` is the join code for a computer. Whoever has it can look, send agents and open their links. `view_urls` are addresses
  for a tablet or phone, which can only look.
- Both are secrets, like a password. Give them to the person or to the other computer, and to nobody else: not in a file,
  an issue, a commit or a public chat.
- `ok` is false: read `error`, and `next` is the command that helps. Most often the network is off, and `next` turns it on:
  ask the person before you run it. On a computer that only sends, `next` belongs on the computer with the screen.
- `running` is false: start it first with `otherworld start`.
- When there are several `view_urls` and the first one does not open on the tablet, try the next.

On the other computer, install it with the code, and with `--hooks on` or `--hooks off` as the person answered there. It tries
the addresses in the code by itself.

macOS and Linux:

```sh
f=$(mktemp) && curl -fsSL -o "$f" https://github.com/Siernzrange28/otherworld/releases/latest/download/install.sh &&
  sh "$f" --yes --json --hooks on --join ck1.…
```

Windows, in PowerShell:

```powershell
& ([scriptblock]::Create((irm https://github.com/Siernzrange28/otherworld/releases/latest/download/install.ps1))) --yes --json --hooks on --join ck1.…
```

If it is installed there already: `otherworld setup --yes --json --join ck1.…`

Then check it with part 3. If it cannot reach the first computer, the error lists each address it tried, and why it did not
work. Usual causes: the two are not on the same network or on Tailscale, or a firewall blocks the port.

If a code or an address got into the wrong hands: `otherworld setup --yes --new-token` on the computer with the screen.
The old ones stop working, and every computer and tablet has to join again.

## 5. Change, update, undo

| To do | Run |
| --- | --- |
| Change one answer | `otherworld setup --yes` with only that option. The rest stays. `setup --help` lists them all |
| Use another screen | `otherworld displays`, then `otherworld setup --yes --fullscreen on --display 2` with the number or name it shows |
| Update | The install command again, with `--yes --json` and no other option. It keeps all answers |
| Stop, start | `otherworld stop`, `otherworld start` |
| Take it out again | `otherworld uninstall --yes`, or `--remove-settings` to remove the settings too |

`uninstall` stops it, takes it out of the login items and takes our hooks out of the Claude settings. These stay: the
program file (it says where), the backup of the Claude settings, any worlds and feeds the person made, and without
`--remove-settings` also our settings with the secret in them.

## Good to know

- Do not use `sudo`. It is for the person's own account.
- macOS may show a notice about a new background item. That is this program. On a computer that only sends it may also ask
  to find devices on the local network: the person has to allow that, you cannot.
- Windows may ask whether others can reach it. The person should allow private networks only.
- On a Linux server without a screen it stops when the person logs out, unless `loginctl enable-linger` was run. `notes`
  says so when it matters.
- The settings are in `~/.config/otherworld/config.json`, on Windows in `%APPDATA%\otherworld\config.json`. They hold
  the secret, so do not print the file.
- The titles of chats can tell what they are about. `--titles off` shows the project and a number instead. On the computer
  with the screen this counts for all computers. Set on a computer that sends, its titles are not sent at all.
- Text from prompts and replies is never shown, unless the person sets `"show_text": true` in that settings file and runs
  `otherworld restart`.
