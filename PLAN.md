# Plan

Hold a key, circle anything on screen, it peels off like a real sticker, and an
agent already on your PC turns it into something useful.

## Built, waiting on how it feels

1. **The peel.** The sticker is exactly the shape you drew, with no snapping. The
   line you draw is its white edge. No rainbow: this isn't Circle to Search.
   It should feel as instant as that though.
2. **The agent.** Antigravity (`agy acp`) and Grok (`grok agent stdio`) over the
   Agent Client Protocol. It sees a bigger square with your line on it. It
   guesses straight away, or asks first if you prefer, and you can steer it any
   time. On made-up pages Antigravity took 2 to 3.5 s and Grok 3 to 5 s.
3. **The stickers.** Timer, countdown, chart, note, plain cutout. Buttons for
   open, copy, save and add to calendar. Drop a timer on a cutout to merge them.
4. **Commands and lists.** Ask for something on your PC and the agent suggests a
   command. You read it and press Run, and what it prints becomes the next sticker.
5. **Web lookups.** When the picture can't answer you, a second agent searches with
   only your question and a few search words. On a made-up page the whole thing
   took about 25 s with Antigravity and 45 s with Grok.
6. **Six providers.** Antigravity, Claude Code, Codex, Grok, Muse Code, OpenCode.
   Codex and Muse have never answered here: no working account to try.

## Being redone

- The settings and setup window. Third design: neutral light or dark, tabs, and
  a providers tab with a list and details. Not approved yet. No green, status
  pills or dots. Screen readers can't read it yet.

## Later, maybe

- The agent writes a new sticker on the fly when nothing in the set fits.
- Autopilot: it acts without a press. Only your words can trigger that, never
  text on the screen. Always an undo. Sending, paying and permanent deletion
  always need a press.
- Live stickers, such as a price that keeps updating.

## Still to decide

- Holding still before letting go of the circle could mean "ask first" for that one sticker.
- The name.
