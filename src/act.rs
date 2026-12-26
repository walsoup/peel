//! What printed buttons do. Only ever called because you pressed one, or because
//! you let commands run without asking.

use crate::widget::{host, ics, Do};
use crate::agent::Leash;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Returns what to show on the button for a moment.
pub fn run(act: &Do) -> String {
    let done = match act {
        Do::Open { url } => (host(url).is_some() && open(url)).then_some("Opened"),
        Do::Copy { text } => copy(text).then_some("Copied"),
        Do::Save { name, text } => downloads().and_then(|d| save(d, name, text)).map(|_| "In Downloads"),
        // The stage sends these to `shell` itself.
        Do::Run { .. } => None,
        Do::Event { title, start, end, place } => {
            let text = ics(title, start, end, place);
            // Your calendar app shows it and asks before adding it.
            let file = save(std::env::temp_dir(), "Peel event.ics", &text);
            match file {
                Some(f) if open(&f.to_string_lossy()) => Some("Check calendar"),
                _ => downloads().and_then(|d| save(d, "Peel event.ics", &text)).map(|_| "In Downloads"),
            }
        }
    };
    done.unwrap_or("Didn't work").into()
}

const PATIENCE: Duration = Duration::from_secs(60);
/// Enough for a long list, without sending the agent a whole log file.
const MOST: usize = 9000;

/// Could it delete, overwrite or send something, or hide what it does? Those wait
/// for a press even when the rest don't. This catches plain mistakes. Someone
/// determined can write a command that gets past any list like this.
pub fn risky(command: &str) -> bool {
    const WORDS: &str = " rm ri rd del rmdir erase delete purge wipe uninstall format format-volume diskpart cipher vssadmin \
        clc sc sp set-content out-file set-item set-itemproperty tee tee-object copy-item copy cp cpi move move-item mv mi robocopy xcopy writealltext writeallbytes \
        reg regedit bcdedit schtasks takeown icacls set-acl set-executionpolicy runas \
        shutdown stop-computer restart-computer logoff \
        irm iwr curl wget invoke-restmethod invoke-webrequest webclient httpclient start-bitstransfer bitsadmin certutil send-mailmessage smtpclient mailto \
        ssh scp sftp ftp nc ncat push publish \
        iex invoke-expression invoke-command icm encodedcommand enc ec frombase64string scriptblock add-type mshta rundll32 regsvr32 wscript cscript ";
    let low = command.to_lowercase();
    let word = |w: &str| {
        // "Get-Date -Format" formats no disk.
        if w == "-format" {
            return false;
        }
        let w = w.trim_matches('-').trim_end_matches(".exe");
        !w.is_empty() && (WORDS.contains(&format!(" {w} ")) || ["remove-", "clear-", "uninstall-", "disable-"].iter().any(|p| w.starts_with(p)))
    };
    // "2>$null" only hides errors.
    let writes = low.replace("2>$null", "").replace("2>&1", "").contains('>');
    // An address with something from this PC filled in.
    let tells = low.contains("://") && low.contains('$');
    // "r`m" is rm.
    writes || tells || low.contains('`') || low.split(|c: char| !(c.is_alphanumeric() || "-_.".contains(c))).any(|w| word(w) || w.split('.').any(word))
}

/// Run a command, in your home folder, and return
/// what it printed.
pub fn shell(command: &str) -> String {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let utf8 = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; ";
    let child = Command::new("powershell.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", &format!("{utf8}{command}")])
        .current_dir(home)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x0800_0000) // no console window
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return format!("(PowerShell didn't start: {e})"),
    };
    let leash = Leash::new(&child);
    let said = Arc::new(Mutex::new(Vec::new()));
    let listen = |mut from: Box<dyn Read + Send>| {
        let said = said.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n @ 1..) = from.read(&mut buf) {
                let mut s = said.lock().unwrap();
                // Keep reading past the limit, or it would get stuck.
                if s.len() < 400_000 {
                    s.extend_from_slice(&buf[..n]);
                }
            }
        })
    };
    let ears = [listen(Box::new(child.stdout.take().unwrap())), listen(Box::new(child.stderr.take().unwrap()))];
    let start = Instant::now();
    let end = loop {
        match child.try_wait() {
            Ok(Some(s)) => break if s.success() { String::new() } else { format!("\n(it failed, code {})", s.code().unwrap_or(-1)) },
            Ok(None) if start.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                break "\n(stopped after a minute)".into();
            }
        }
    };
    if let Some(l) = leash {
        // An app it opened for you should stay open.
        if start.elapsed() < PATIENCE {
            l.let_go();
        }
    }
    // That app may also be holding on to the output, so don't wait for long.
    let after = Instant::now();
    while !ears.iter().all(|e| e.is_finished()) && after.elapsed() < Duration::from_millis(500) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let text = plain(&String::from_utf8_lossy(&said.lock().unwrap()));
    let text = if text.trim().is_empty() { "(it printed nothing)".to_string() } else { text };
    shorten(text.trim()) + &end
}

/// Without colour codes and other terminal tricks.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            match it.next() {
                Some('[') => while it.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']') => while it.next().is_some_and(|c| c != '\u{7}' && c != '\u{1b}') {},
                _ => {}
            }
        } else if matches!(c, '\n' | '\t') || !c.is_control() {
            out.push(c);
        }
    }
    out
}

fn shorten(s: &str) -> String {
    let n = s.chars().count();
    if n <= MOST {
        return s.into();
    }
    let (a, b) = (MOST * 3 / 4, MOST / 4);
    let from = |k| s.char_indices().nth(k).map_or(s.len(), |(i, _)| i);
    format!("{}\n(… {} characters left out …)\n{}", &s[..from(a)], n - a - b, &s[from(n - b)..])
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn open(what: &str) -> bool {
    let r = unsafe { ShellExecuteW(None, w!("open"), PCWSTR(wide(what).as_ptr()), None, None, SW_SHOWNORMAL) };
    r.0 as usize > 32
}

fn downloads() -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

/// Never writes over a file that's already there.
fn save(dir: PathBuf, name: &str, text: &str) -> Option<PathBuf> {
    let (stem, ext) = name.rsplit_once('.')?;
    for n in 1..100 {
        let path = dir.join(if n == 1 { name.to_string() } else { format!("{stem} ({n}).{ext}") });
        match std::fs::File::create_new(&path) {
            Ok(mut f) => return f.write_all(text.as_bytes()).is_ok().then_some(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

fn copy(text: &str) -> bool {
    let u = wide(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
    unsafe {
        // Another app may have it open for a moment.
        if !(0..10).any(|_| OpenClipboard(None).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(15)); false }) {
            return false;
        }
        let ok = (|| {
            EmptyClipboard().ok()?;
            let mem = GlobalAlloc(GMEM_MOVEABLE, u.len() * 2).ok()?;
            let to = GlobalLock(mem) as *mut u16;
            if to.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(u.as_ptr(), to, u.len());
            let _ = GlobalUnlock(mem);
            const CF_UNICODETEXT: u32 = 13;
            SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.0))).ok()
        })();
        let _ = CloseClipboard();
        ok.is_some()
    }
}

/// The first line of whatever text is on the clipboard.
pub fn paste() -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        OpenClipboard(None).ok()?;
        let text = (|| {
            let mem = HGLOBAL(GetClipboardData(CF_UNICODETEXT).ok()?.0);
            let from = GlobalLock(mem) as *const u16;
            if from.is_null() {
                return None;
            }
            let most = GlobalSize(mem) / 2;
            let u: Vec<u16> = std::slice::from_raw_parts(from, most).iter().copied().take_while(|&c| c != 0).collect();
            let _ = GlobalUnlock(mem);
            Some(String::from_utf16_lossy(&u))
        })();
        let _ = CloseClipboard();
        text?.lines().map(str::trim).find(|l| !l.is_empty()).map(String::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uses the real clipboard, so only when asked: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn copying() {
        assert!(copy("42.50 é\nPeel"));
        assert_eq!(paste().as_deref(), Some("42.50 é"));
    }

    #[test]
    fn running() {
        assert_eq!(shell("Write-Output 'a \"b\" é'"), "a \"b\" é");
        assert!(shell("Get-Item C:\\nope-nope").contains("(it failed"));
        assert!(shell("cmd /c exit 0").contains("printed nothing"));
        assert_eq!(plain("\u{1b}[31mred\u{1b}[0m\r\nok"), "red\nok");
        assert!(shorten(&"é".repeat(20_000)).chars().count() < MOST + 60);
    }

    #[test]
    fn risky_commands_are_spotted() {
        for c in [
            "opencode models",
            "Get-ChildItem $HOME\\Downloads -Recurse -File 2>$null | Sort-Object Length -Descending | Format-Table Name, Length",
            "Get-Date -Format yyyy",
            "Start-Process spotify",
            "start https://example.com",
            "winget list",
            "git status",
        ] {
            assert!(!risky(c), "{c}");
        }
        for c in [
            "Remove-Item a.txt",
            "gci *.tmp|rm",
            "cmd /c \"DEL a.txt\"",
            "rm.exe a",
            "[IO.File]::Delete('a')",
            "'x' > a.txt",
            "Set-Content a.txt x",
            "Clear-RecycleBin -Force",
            "r`m a",
            "git push",
            "iwr https://example.com -Method Post -Body x",
            "start \"https://example.com/?q=$env:USERNAME\"",
            "powershell -enc AAAA",
            "winget uninstall x",
            "shutdown /s",
        ] {
            assert!(risky(c), "{c}");
        }
    }

    #[test]
    fn saving_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("peel-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = save(dir.clone(), "a.txt", "one").unwrap();
        let b = save(dir.clone(), "a.txt", "two").unwrap();
        assert!(a != b && std::fs::read_to_string(&a).unwrap() == "one" && b.ends_with("a (2).txt"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
