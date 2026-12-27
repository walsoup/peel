# Working on Peel

You need [Rust](https://rustup.rs) and the Windows SDK. `cargo run --release` builds and starts it.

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

## Releasing a version

1. Change `version` in `Cargo.toml` and run `cargo build`, so `Cargo.lock` follows.
2. Say what's new under a matching `## 0.0.3` heading at the top of `CHANGELOG.md`.
3. Push to `main`.

GitHub tests it, builds it, tags it and puts `peel.exe` in Releases. Pushes that
don't change the version are only tested. The settings window, the tray icon,
`peel --version` and the exe's Properties all show the version.
