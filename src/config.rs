use crate::agent::{set_own, Brand, Own};
use crate::input::Trigger;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub muted: bool,
    pub volume: f32,
    /// Width of the white edge, in pixels at 100% scaling.
    pub border: f32,
    /// Leave out to follow the Windows "Animation effects" setting.
    pub reduced_motion: Option<bool>,
    /// "antigravity", "claude", "codex", "grok", "muse", "opencode" or "off". Left out until you've picked one.
    pub agent: Option<Brand>,
    /// Wait for you to say what you want, instead of guessing.
    pub ask_first: bool,
    /// Run the commands it suggests without a press, except risky ones.
    pub run_freely: bool,
    /// You've been through the setup window.
    pub setup_done: bool,
    /// Hold it to cut.
    pub trigger: Trigger,
    /// Throws away the sticker you're holding or pointing at.
    pub bin: Trigger,
    /// Your own program or model, for example:
    /// [providers.grok]
    /// program = 'D:\tools\grok.exe'
    /// model = "grok-4.6"
    pub providers: BTreeMap<Brand, Own>,
}

impl Default for Config {
    fn default() -> Self {
        // The key under Esc: ` on US keyboards, ² on French ones.
        Config { muted: false, volume: 0.5, border: 7.0, reduced_motion: None, agent: None, ask_first: false, run_freely: false, setup_done: false, trigger: Trigger::Key(0x29), bin: Trigger::Key(1), providers: BTreeMap::new() }
    }
}

pub fn path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into());
    base.join("Peel").join("peel.toml")
}

impl Config {
    pub fn load() -> Config {
        let mut c: Config = match std::fs::read_to_string(path()) {
            Ok(s) => toml::from_str(&s).unwrap_or_else(|e| {
                eprintln!("peel: ignoring broken settings: {e}");
                Config::default()
            }),
            Err(_) => Config::default(),
        };
        c.volume = c.volume.clamp(0.0, 1.0);
        c.border = c.border.clamp(2.0, 16.0);
        set_own(&c.providers);
        c
    }

    pub fn own(&self, b: Brand) -> Own {
        self.providers.get(&b).cloned().unwrap_or_default()
    }

    pub fn change_own(&mut self, b: Brand, f: impl FnOnce(&mut Own)) {
        let mut own = self.own(b);
        f(&mut own);
        self.providers.remove(&b);
        if own != Own::default() {
            self.providers.insert(b, own);
        }
    }

    pub fn save(&self) {
        let p = path();
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        if let Err(e) = std::fs::write(&p, toml::to_string_pretty(self).unwrap()) {
            eprintln!("peel: couldn't save settings: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trips() {
        for trigger in [Trigger::Key(58), Trigger::Mouse(5)] {
            let c = Config { trigger, bin: Trigger::Mouse(4), reduced_motion: Some(true), agent: Some(Brand::Grok), ..Default::default() };
            assert_eq!(toml::from_str::<Config>(&toml::to_string_pretty(&c).unwrap()).unwrap(), c);
        }
        assert_eq!(toml::from_str::<Config>("muted = true").unwrap().border, 7.0);
    }

    #[test]
    fn keeps_your_program_and_model() {
        let mut c = Config::default();
        c.change_own(Brand::OpenCode, |o| o.model = Some("a/b:free".into()));
        c.change_own(Brand::Grok, |o| o.program = Some("D:\\my tools\\grok.exe".into()));
        let text = toml::to_string_pretty(&c).unwrap();
        assert!(text.contains("[providers.grok]"), "{text}");
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), c);
        // Back to how it was leaves nothing behind.
        c.change_own(Brand::OpenCode, |o| o.model = None);
        c.change_own(Brand::Grok, |o| o.program = None);
        assert_eq!(c, Config::default());
    }
}
