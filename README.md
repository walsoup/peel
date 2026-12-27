<div align="center">

<img src="docs/logo.svg" width="128" alt="">

# Peel

Hold a key, circle anything on your screen, and it peels off like a sticker.<br>
Then the AI you already have on your PC turns it into something you can use.

</div>

![Circling a line of a recipe, which peels off and becomes a 25 minute timer](docs/peel.gif)

**[Download peel.exe](https://github.com/walsoup/peel/releases/latest)** for Windows, and open it. There's nothing to install.
It isn't signed yet, so Windows may warn you the first time.

## What you get

Circle a cooking step and it's a timer. Circle a poster and it's a countdown. Circle
a table and it's a chart. Circle a menu you can't read and the translation goes underneath.

![Four stickers: a timer, a translated menu, a countdown to a concert and a bar chart](docs/stickers.png)

If it guessed wrong, click the sticker and say what you wanted. You can also ask it things:

- **"where can I get this"** searches the web and comes back with links.
- **"what models do I have"** finds a command that answers it, and runs it when you press Run.
- **"can I freeze it"** answers on the note. Scroll up to read back what you've both said.

Photos and art just stay stickers.

## How to use it

Hold the key under Esc, circle something with the left button, and let go. On a
touchpad, tap, then touch and drag.

| To | Do this |
| :-- | :-- |
| Ask for something else | click the sticker and type |
| See its other ideas | scroll down over it |
| Read the conversation again | scroll up over it |
| Make it smaller or bigger | hold Ctrl and scroll, or pinch |
| Move it, or throw it | drag it, and let go while moving to throw |
| Put a timer on a cutout | drop it there |
| Get rid of it | press Esc while pointing at it, or right click it |

Peel lives in the tray. Click its icon to change the keys, the white edge, the sound
and which AI it uses. Stickers don't survive a restart yet.

## Which AI

Peel has no account or subscription of its own. It uses one of these, if you have it
installed and signed in, with whichever of its models you like:

Antigravity, Claude Code, Codex, Grok, Muse Code, OpenCode

Codex and Muse Code haven't been tried with a working account yet. With no AI at all,
you still get the stickers.

## What it sees and what it can do

**It sees what you circle, and a bit around it.** Each circle sends that one picture to
the AI you picked, so don't circle next to things you wouldn't send it.

**It can't do things by itself.** It runs with its tools taken away, and only fills in
the sticker. Links, copying, saving and calendar events wait for you to press a button.

**Commands need you.** It can only suggest one after you've typed something. You see all
of it, and it runs when you press Run. There's a setting to skip that press, off at
first. Risky-looking commands still wait then, but that check can miss things.

The [details](docs/safety.md) cover web searches, what each AI could still do, and what
hasn't been checked.

---

[What's new](CHANGELOG.md) · [Build it yourself](CONTRIBUTING.md) · [MIT license](LICENSE)

The logos of the AI programs come from [lobe-icons](https://github.com/lobehub/lobe-icons) ([MIT](docs/lobe-icons-LICENSE)).
