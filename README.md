# Peel

Hold a key, circle anything on screen, and it peels off as a sticker. Then an AI
agent you already have turns it into something useful: circle "simmer for 25
minutes" and you get a timer. Windows only.

![Circling a line of a recipe, which peels off and becomes a 25 minute timer](docs/peel.gif)

Get `peel.exe` from [Releases](https://github.com/walsoup/peel/releases) and open it.
There's nothing to install. It isn't signed, so Windows may warn you first. Or build it
yourself with [Rust](https://rustup.rs): `cargo run --release`.

It lives in the tray. It uses an AI program you already have: Antigravity, Claude Code,
Codex, Grok, Muse Code or OpenCode. With none of them, you just get stickers.

Each one's page in the settings lets you pick its model, and its program if you
want a different copy than the one Peel found.

| Do this | And |
| :-- | :-- |
| Hold the key under Esc, circle something with the left button, let go | you get a sticker in exactly the shape you drew, and the agent starts on it |
| Click a sticker | type what you want instead, even while it's still thinking |
| Click it again | ask it something else. Up brings back your last message |
| Scroll over a sticker | up goes back through what you've both said, down flicks through its other ideas. The last one is always your plain cutout |
| Hold Ctrl and scroll (or pinch) over a sticker | make it smaller or bigger |
| Ask for something on your PC, like "list the models I have" | it shows you a command. Press Run and the answer comes back as a sticker |
| Ask something the picture can't answer, like "where can I get this" | it searches the web, and gives you an answer with links |
| Press a button on a sticker | open a link, copy, save to Downloads, or add to your calendar |
| Drag a sticker | it comes with you. Let go while moving to throw it |
| Drop a timer or countdown on a cutout | they become one |
| Press Esc while you hold a sticker or point at it | it rolls up and it's gone. You can pick another key. Right click and shaking it hard do the same |
| Press Esc while cutting | cancels the cut |

On a touchpad, tap and then touch and drag to cut, like you'd drag anything else.

A quick tap on the cut key still types it. The first start walks you through
picking an agent and a key. After that, click the tray icon (or start Peel again)
for settings. They're saved in `%APPDATA%\Peel\peel.toml`. Stickers don't survive
a restart yet.

## What the agent sees and can do

Each circle sends one picture to the agent you picked: a rough square around what you
circled, with your line drawn on it, so it can use what's just outside. Don't
circle next to things you wouldn't send it. The agent may keep its own history.

It can only answer. Text on a page can be written to trick an AI, so:

- It runs with its tools taken away, and Peel refuses anything it asks for.
  If a tool runs anyway, Peel stops the agent and drops the answer.
- Grok can still search posts on X, because that runs on its own servers.
  The rule above applies, but only once the search has happened.
- Muse Code hasn't been checked. The others were told to use every tool they
  have and couldn't, but we had no working Muse account to try that with.
- Searching the web is a separate agent that can only search. It gets your
  question and a few search words, never the picture. It only happens after
  you've typed something. Peel then opens each link itself, without your
  accounts, to leave out the ones that don't exist. Muse Code and OpenCode can't
  search from here, so you get a button that opens Google.
- It can only suggest a command after you've typed a request. You see the whole
  command, and it runs only when you press Run. It runs as you, with everything
  you can do, so read it first. What it prints, up to 9,000 characters, goes to the agent.
- "Run commands without asking" in the settings skips that press. It's off at
  first. It still needs a typed request, stops to ask after three commands in a
  row, and waits for Run on anything that looks like it deletes, overwrites or
  sends something. That check is a list of words, so it can miss things.
- It fills in a sticker, and Peel draws it. Buttons do nothing until you press
  them, and link buttons always show the real site.

## Releasing a version

1. Change `version` in `Cargo.toml` and run `cargo build`, so `Cargo.lock` follows.
2. Say what's new under a matching `## 0.0.2` heading at the top of `CHANGELOG.md`.
3. Push to `main`.

GitHub tests it, builds it, tags it and puts `peel.exe` in Releases. Pushes that
don't change the version are only tested. The settings window, the tray icon,
`peel --version` and the exe's Properties all show the version.

## Working on it

```
cargo test
target/release/peel --film shots             # renders the demo offscreen, stills and an mp4 (needs ffmpeg)
target/release/peel --rehearse shots         # acts out one sticker and the settings on the real desktop, about 20 s
target/release/peel --rehearse shots real    # the same with the real agent, on a made-up page
target/release/peel --ask shots grok         # asks the real agent about made-up pages
```

`--ui shots` saves every settings page as a picture, and `--ask shots grok models`
tries "list what models i have" from start to finish (`lookup` does the same for "where can i get this"). `PEEL_DEBUG=1` prints what the agent said.

`input.rs` decides what each key and click means, `sim.rs` is the physics,
`shape.rs` cuts out what you drew, `shader.hlsl` bends and lights the vinyl,
`agent.rs` talks to the agent, `widget.rs` checks its answer, `face.rs` draws it,
`act.rs` runs buttons, `bar.rs` is the text box, `ui.rs` and `ui_draw.rs` are the settings window,
`touchpad.rs` feels for taps, `pointer.rs` swaps the mouse pointer for our own copy while you drag, `stage.rs` ties them together and
`app.rs` is the Windows part.

The logos of the AI programs come from [lobe-icons](https://github.com/lobehub/lobe-icons) ([MIT](docs/lobe-icons-LICENSE)).
