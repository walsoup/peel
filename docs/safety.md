# What the agent sees and can do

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

Your settings are in `%APPDATA%\Peel\peel.toml`.
