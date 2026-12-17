# hive-tui

A terminal client for the Hive. It lists every chat with its state and groups them by the blocks you set up in the app. The chats of a block sit side by side, each one live with its own message box, as in the app. You can write to any of them, answer their questions and stop their turns. Everything works from the keyboard.

It is a separate client: it does not change the Hive. It reads what the Hive already exposes on the machine where it runs.

## Run

```sh
cargo run --release
cargo run --release -- --list
```

`--list` prints the chats grouped by block and exits.

## Keys

`j/k` scroll the chat one line, and `ctrl+u/d` half a page. `h/l` move between
the chats of a block; past the first or the last one they go to the block beside.
`space n` and `space p` go to the next and previous block. The list has no cursor
of its own, it is for watching the chats, and a click picks one.

Like the app, a chat opened by another chat sits under it in the list (the
session's `by`). Sub chats the app marked settled fold into `› N settled`; a
click (or `space s`) opens them. `]` and `[` walk the sub chats of the chat in
focus, and the one picked opens as a pane beside its block. Chats that are in no
block and have no parent go to `outside blocks`.


| key | does |
| --- | --- |
| `j` / `k` | scroll the chat one line |
| `h` / `l` | other chat of the block; past the edge, the block beside |
| `space n` / `space p` | next / previous block |
| `space >` / `space <` | move the chat in focus to the next / previous block |
| click in the list, `ctrl+n` / `ctrl+p` | pick a chat / next or previous chat |
| `1`-`9` | jump to a block |
| `n` | next chat that needs you |
| `/` | find a chat |
| `i`, `enter` | write to the open chat (`enter` answers a pending question) |
| `a` | answer the pending question |

When a question is open, `j`/`k` move, `1`-`9` or `enter` pick one option, and `space` or `1`-`9` mark several when the question takes many (`[x]`). `o` writes your own answer to that question, and `ctrl+v` attaches a clipboard image to it. With more than one question, `h`/`l` go between them and a review step lists every answer before `enter` sends them. `i` writes a normal message instead, which drops the question and goes as the answer.
| `x` `x`, `ctrl+c` | stop the open chat's turn |
| `ctrl+d` / `ctrl+u`, wheel, `g` / `G` | scroll, top, follow the end |
| `l`, `tab` | from the list, go into the block |
| `h` / `l`, `tab` / `shift+tab` | move between the chats of the block |
| `z` | only this chat / the whole block |
| `\` | hide or show the list |
| `esc` | back to the list |
| `t` | show or fold tool calls |
| `m` | mid-turn messages: auto steer, queue or steer |
| `q` | the queue of the open chat |
| `U` | usage and limits of every login |
| `P` | providers: version, update, logins |
| `?` | all keys |
| `:` | command line |
| `:q`, `ZZ` | close (like vim: `:q!`, `:qa`, `:wq`, `:x`, `ZQ` too) |

In the message box: `enter` sends, `alt+enter` or `ctrl+j` adds a line, `ctrl+w` deletes a word, `tab` moves to the next chat of the block and keeps you writing, `esc` goes back. Each chat keeps its own draft.

A chat outside any block opens alone. When the block has more chats than fit the width (44 columns each), the panes follow the chat you are on.

## New chat

`:new` (or `space N`) opens a panel in the block you are on, like the app's
New chat. `tab` moves between provider, model, effort and the prompt; `j/k`
picks. `enter` opens the chat with `structured: true`, like the app does.
`ctrl+v` adds an image to the first message. `esc` drops the panel.

The chat goes to the block you are on; when that one already has `blockSize`
chats (from the Hive config, 4 by default), it goes to the next one with room,
or to a new block. The app keeps its blocks in its own storage, which the TUI
only reads, so the TUI keeps these places in `~/.hive/tui-places.json`. A
place drops off when the app puts that chat in a block or the chat closes.

## New line

`shift+enter` adds a line in the message box and in the new chat panel;
`alt+enter` and `ctrl+j` do too. The TUI asks the terminal for extended keys
(kitty keyboard flags and xterm `modifyOtherKeys` level 2). kitty alone sends
`shift+enter` apart from `enter`. Inside tmux, kitty talks to tmux in the old
way, so add this to `kitty.conf` (tmux needs `extended-keys on` and
`extended-keys-format csi-u`):

```
map shift+enter send_text all \x1b[13;2u
```

`HIVE_TUI_KEYLOG=<file>` writes every key the TUI gets, to see what a terminal
sends.

## Message box

`enter` sends, `shift+enter` adds a line, `ctrl+c` clears the text and the
images (on an empty box it stops the turn; a second `ctrl+c` within 0.6 s of a
clear does nothing), `ctrl+w` erases the last word, `ctrl+u/d` scroll the chat,
`ctrl+v` pastes an image, `esc` leaves.

## Selecting and copying

Drag with the mouse inside a pane: the selection stays in that pane, and the
text goes to the clipboard when you let go, and a toast says so for two seconds. In a chat, `v` starts a line
selection like vim: `j/k` (or `J/K`, `g/G`) extend it, `o` swaps the ends, `y`
or `enter` copies, `esc` leaves. The wheel scrolls the pane under the mouse,
and a click picks a chat or its message box.

The copy goes through `wl-copy`, `xclip` or `pbcopy`; without them (over ssh)
it goes through OSC 52, which kitty takes, and tmux passes on with
`set-clipboard on`. The terminal's own selection still works with `shift`
held while dragging.

## Stopping a turn

`ctrl+c` in the list, a chat or its message box stops the chosen chat's turn
at once when it is working, like in the app. `x x` and `:stop` do the same.

## Leader key

`space` in the list or in a chat opens a menu, like which-key in vim. Each key
runs one thing or opens a group; `backspace` goes up, `esc` leaves.

| Keys | Does |
| --- | --- |
| `spc spc` | find a chat |
| `spc :` / `spc n` | command line / new chat |
| `spc u` / `spc p` | usage and limits / providers |
| `spc q` / `spc x` | queue / close the chat (asks first) |
| `spc z` / `spc l` / `spc t` | zoom / list / tools |
| `spc j` | next chat that needs you |
| `spc b 1-9`, `spc b n`, `spc b p` | blocks |
| `spc c m`, `e`, `a`, `c`, `p`, `k` | model, effort, account, context, mcp, compact |
| `spc c i` / `spc c v` | write / write with the clipboard image |
| `spc m a`, `q`, `s` | mid-turn messages: auto steer, queue, steer |

The map lives in `src/leader.rs`.

In zoom (`z`), a side panel on the left shows the session (title, state, model,
branch, context), the pull requests opened by the chat or its sub chats, and the
sub chats in a tree. `tab` walks it: `enter` goes to a sub chat (the first row
then goes back to the parent) or to the chat that opened a PR, `o` opens the PR
on GitHub, `esc` returns to the chat. A click does the same as `enter`. The
panel hides below 80 columns.

## The command line

`:` outside the message box opens a command line at the bottom, as in vim. `tab` completes, `↑` brings back earlier commands.

| command | does |
| --- | --- |
| `:q` | closes the hive tui; `:q!`, `:qa`, `:wq`, `:x` and the keys `ZZ` / `ZQ` too. Nothing else closes it: `ctrl+c` only leaves what you are in |
| `:close` | closes the chat in focus after a `y`, like the app's close; `:close!` skips the question |
| `:new [prompt]` | opens the new chat panel (also `space N`) |
| `:move 2` · `next` · `prev` · `new` | moves the chat in focus to another block; only the hive tui sees it |
| `:block 2` | goes to a block |
| `:usage`, `:providers`, `:chats` | switch the screen |
| `:mode smart` / `queue` / `steer` | what a message does while a turn runs |
| `:model`, `:effort`, `:account`, `:compact`, `:fresh`, `:context`, `:mcp`, `:agents` | the same as the `/` commands, on the chat in focus |
| `:stop`, `:queue` | stop the turn, open the queue of the chat in focus |
| `:zoom`, `:list`, `:tools`, `:find <words>`, `:help` | the same as their keys |

## Commands in the message box

They work as in the app.

| type | does |
| --- | --- |
| `/model`, `/effort`, `/account` | without a value, a list to pick from; with one, switches at once (`/model sonnet`) |
| `/compact [focus]` | compacts the conversation |
| `/fresh` | starts a fresh conversation in the chat |
| `/context`, `/agents` | shows it in the chat |
| `/mcp` | opens a panel with every MCP server, its state and its tools. `enter` signs in to one that needs authorization (the login page opens in the browser; paste the url it lands on if it does not close by itself), `r` reconnects one, `ctrl+r` reads them again |
| `/config key=value` | changes a setting; `/config` alone lists them |
| `/<skill or command>` | goes to the chat, like any message |
| `!cmd` | runs in the chat's folder; the output stays in the chat |
| `!!cmd` | the same, but only this screen sees it |

Typing `/` lists the commands of that chat. `↑`/`↓` choose, `tab` or `enter` completes.

## Messages while a turn runs

A message sent while the chat is working follows the same mode as the app (`hive.followUp`, read from its localStorage):

- **auto steer** (the default): the message enters the queue, and the Hive router (`/api/route/steer`) reads the turn. If the message fits the turn, it goes in now; if it reads as a next step, it waits.
- **queue**: the message waits for the turn to end.
- **steer**: the message goes into the turn now.

`m` switches the mode on this screen. `ctrl+s` in the message box sends one message into the turn now, whatever the mode. The queue shows above the message box; `q` lets you steer a waiting message in (`s`), drop it (`d`) or take it back to edit (`e`).

## Usage, limits and providers

The bottom of the list always shows the tightest limit among the signed-in logins, colored by how close it is. It is read every 2 minutes.

- `U` shows every limit of every provider and login (5 hours, week, per model), with a bar and the time to reset. Below it come the conversations per period, active hours, tokens, the days in a line and what weighed on the last 24 hours. `r` counts again.
- `P` lists the providers with version, the newer version when there is one, whether each is ready and its logins. `u` twice updates the CLI of the selected one. `r` checks again.

## Images

Screenshots that tools take and images sent with a message show inside the chat.
At start the TUI asks the terminal what it can draw:

| Terminal | Protocol |
| --- | --- |
| kitty, ghostty, wezterm | kitty (unicode placeholders, so images scroll with the text) |
| foot, xterm with sixel, konsole | sixel |
| iTerm2 | iterm2 |
| anything else | off: one line with the file name |

Click an image, or press `o` in a chat, to see it on the whole screen. In the
viewer `h/l` go to the other images of that chat, `y` copies the image to the
clipboard, `O` (or `enter`) opens it in the system viewer, and `esc`, `o` or a
click close it. Without graphics, `o` opens the image in the system viewer.

Inside tmux, turn on `set -g allow-passthrough on`; the TUI wraps the
escapes for tmux. Over ssh the image goes through the connection, so it works
but costs bandwidth. Each image is decoded once, scaled to at most 1600 px and
kept for the last 32 images. An image taller than the pane is shrunk to fit.

## Pasting images

In the message box, `ctrl+v` (or `alt+v`) takes the image from the clipboard
(`wl-paste` on Wayland, `xclip` on X11, `pngpaste` on macOS). Pasting the path
of an image file, or dropping the file on the terminal, attaches it too. Each
image goes to the Hive like the app does (`POST /api/attachment`) and leaves a
`[Image #N]` mark where it sits in the text. Erase the mark to drop the image;
`ctrl+c` drops the text and the images. Images wider than 2000 px are shrunk
before they go. Over ssh there is no clipboard, so paste the path instead.

## Where the data comes from

| what | source |
| --- | --- |
| chats and their state | `GET /api/hive` on `~/.hive/hive.sock` |
| limits, usage, providers | `/api/limits`, `/api/usage`, `/api/providers` and `POST /api/provider` on the same socket |
| blocks | `hive.blocks` in the app's localStorage (`~/.config/Hive/Local Storage/leveldb`), read from a copy |
| the conversation | `~/.hive/events/<chat>.ndjson`, followed as it grows |
| say, answer, stop, commands, `!` | the app's own chat socket, `/events` on `hive.sock`; a local chat falls back to `~/.hive/sock/<chat>.sock` |

Without the app's localStorage (a server, a pod over ssh), chats are grouped by state instead: needs you, working, resting.

## Environment

| variable | default |
| --- | --- |
| `HIVE_HOME` | `~/.hive` |
| `HIVE_STATE_DIR` | `HIVE_HOME` |
| `HIVE_SOCK` | `$HIVE_HOME/hive.sock` |
| `HIVE_LOCAL_STORAGE` | the Hive app's `Local Storage/leveldb` |
| `HIVE_TUI_KEYLOG` | off; a file path logs every key event |
| `HIVE_TUI_IMAGES` | detect; `off`, `kitty`, `sixel`, `iterm2` or `halfblocks` to force |

## Over ssh

Build once and copy the binary to the box that runs the Hive:

```sh
cargo build --release
scp target/release/hive-tui box:~/bin/
ssh -t box '~/bin/hive-tui'
```

For a box with an older glibc, build a static binary with `rustup target add x86_64-unknown-linux-musl` and `cargo build --release --target x86_64-unknown-linux-musl`.
