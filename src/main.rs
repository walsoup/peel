#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod act;
mod agent;
mod app;
mod audio;
mod bar;
mod catch;
mod config;
mod face;
mod film;
mod gfx;
mod input;
mod math;
mod pointer;
mod scene;
mod shape;
mod sim;
mod stage;
mod touchpad;
mod ui;
mod widget;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    // Built without a console window, so borrow the terminal we came from.
    unsafe {
        use windows::Win32::System::Console::*;
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = args.get(1).cloned().unwrap_or_else(|| "shots".into());
    match args.first().map(|s| s.as_str()) {
        Some("--film") => film::run(&dir),
        Some("--ui") => ui::pictures(&dir),
        Some("--ask") => {
            // With your own program and model, if you picked one.
            config::Config::load();
            film::ask(&dir, args.get(2).map(|s| s.as_str()))
        }
        Some("--version") => println!("peel {VERSION}"),
        Some("--rehearse") => run_app(Some(dir)),
        Some(_) => println!(
            "peel                  start it (lives in the tray)\n\
             peel --version        say which version this is\n\
             peel --film DIR       render the demo offscreen\n\
             peel --ask DIR grok   show your agent a made-up recipe and time it\n\
             peel --ui DIR         save every settings page as a picture\n\
             peel --rehearse DIR   act out one sticker on the real desktop"
        ),
        None => run_app(None),
    }
}

fn run_app(test: Option<String>) {
    if let Err(e) = app::run(test) {
        eprintln!("peel: {e}");
        std::process::exit(1);
    }
}
