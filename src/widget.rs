//! What a sticker can turn into. The agent picks one of these and fills it in.
//! Its reply is treated as untrusted: everything is checked and cut to size.

use serde_json::{json, Value};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTimeAsFileTime};
use windows::Win32::System::Time::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// The cutout, as you cut it.
    Cutout,
    /// The cutout with a few words stuck underneath.
    Note { text: String },
    Timer { title: String, secs: f64 },
    Countdown { title: String, at: Day },
    Chart { title: String, line: bool, labels: Vec<String>, values: Vec<f64>, unit: String },
    List { title: String, items: Vec<String> },
    /// Something to run on this PC. It's always shown in full, and only runs
    /// when you press the button.
    Command { why: String, command: String },
    /// Something to search the web for. It's never the end of it: the answer
    /// takes its place.
    Lookup { query: String },
}

/// Something a printed button does, and only when you press it.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Open { url: String },
    Copy { text: String },
    Save { name: String, text: String },
    Event { title: String, start: Day, end: Day, place: String },
    Run { command: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub label: String,
    pub act: Do,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Widget {
    pub kind: Kind,
    pub buttons: Vec<Button>,
}

/// A date and time as a clock on the wall shows it, no time zone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Day {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEK: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// Seconds since 1970, UTC.
pub fn now() -> f64 {
    from_file(unsafe { GetSystemTimeAsFileTime() })
}

fn from_file(f: FILETIME) -> f64 {
    ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 1e7 - 11_644_473_600.0
}

impl Day {
    pub fn today() -> Day {
        let t = unsafe { GetLocalTime() };
        Day { year: t.wYear, month: t.wMonth, day: t.wDay, hour: t.wHour, minute: t.wMinute }
    }

    /// "2026-12-25T18:30". Seconds and time zones are ignored, time is optional.
    pub fn parse(s: &str) -> Option<Day> {
        let s = s.trim();
        let n = |a: usize, b: usize| -> Option<u16> {
            let t = s.get(a..b)?;
            t.bytes().all(|c| c.is_ascii_digit()).then(|| t.parse().ok())?
        };
        if s.as_bytes().get(4) != Some(&b'-') || s.as_bytes().get(7) != Some(&b'-') {
            return None;
        }
        let (hour, minute) = if s.len() > 10 { (n(11, 13)?, n(14, 16)?) } else { (0, 0) };
        let d = Day { year: n(0, 4)?, month: n(5, 7)?, day: n(8, 10)?, hour, minute };
        // Windows knows how long each month is.
        ((1980..2200).contains(&d.year) && d.file().is_some()).then_some(d)
    }

    fn system(&self) -> SYSTEMTIME {
        SYSTEMTIME {
            wYear: self.year,
            wMonth: self.month,
            wDay: self.day,
            wHour: self.hour,
            wMinute: self.minute,
            ..Default::default()
        }
    }

    fn file(&self) -> Option<FILETIME> {
        let mut f = FILETIME::default();
        unsafe { SystemTimeToFileTime(&self.system(), &mut f) }.ok()?;
        Some(f)
    }

    /// When that is, in seconds since 1970, here.
    pub fn epoch(&self) -> f64 {
        let (mut utc, mut f) = (SYSTEMTIME::default(), FILETIME::default());
        unsafe {
            if TzSpecificLocalTimeToSystemTime(None, &self.system(), &mut utc).is_err()
                || SystemTimeToFileTime(&utc, &mut f).is_err()
            {
                return 0.0;
            }
        }
        from_file(f)
    }

    pub fn weekday(&self) -> &'static str {
        let days = self.file().map_or(0.0, |f| (from_file(f) / 86400.0).floor()) as i64;
        WEEK[(days + 4).rem_euclid(7) as usize]
    }

    /// "Fri 25 Dec, 18:30"
    pub fn show(&self) -> String {
        let clock = if self.hour + self.minute > 0 { format!(", {}:{:02}", self.hour, self.minute) } else { String::new() };
        format!("{} {} {}{clock}", self.weekday(), self.day, MONTHS[self.month as usize - 1])
    }

    pub fn iso(&self) -> String {
        format!("{:04}-{:02}-{:02}T{:02}:{:02}", self.year, self.month, self.day, self.hour, self.minute)
    }

    fn ics(&self) -> String {
        format!("{:04}{:02}{:02}T{:02}{:02}00", self.year, self.month, self.day, self.hour, self.minute)
    }
}

/// One line, printable, not too long.
fn tidy(v: &Value, max: usize) -> String {
    let s = v.as_str().unwrap_or("");
    let s: String = s.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| shown(*c)).collect();
    let s = s.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max { s } else { s.chars().take(max - 1).collect::<String>().trim_end().to_string() + "…" }
}

/// Leaves out control characters, including the invisible ones that can make
/// text read differently from what it is.
fn shown(c: char) -> bool {
    !c.is_control() && !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

fn body(v: &Value) -> String {
    v.as_str().unwrap_or("").chars().filter(|c| matches!(c, '\n' | '\t') || shown(*c)).take(20_000).collect()
}

impl Button {
    /// For when the agent can't find it, so you're never left with nothing.
    pub fn google(query: &str) -> Button {
        let mut url = "https://www.google.com/search?q=".to_string();
        for b in query.bytes() {
            match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => url.push(b as char),
                b' ' => url.push('+'),
                b => url += &format!("%{b:02X}"),
            }
        }
        Button { label: "Search Google".into(), act: Do::Open { url } }
    }

    fn read(v: &Value) -> Option<Button> {
        let label = tidy(&v["label"], 22);
        let or = |s: &str| if label.is_empty() { s.to_string() } else { label.clone() };
        Some(match v["do"].as_str()? {
            "open" => {
                let url = v["url"].as_str()?.trim().to_string();
                // Say where it really goes, not where the agent says it goes.
                Button { label: format!("Open {}", host(&url)?), act: Do::Open { url } }
            }
            "copy" => {
                let text = body(&v["text"]);
                (!text.trim().is_empty()).then_some(())?;
                Button { label: or("Copy"), act: Do::Copy { text } }
            }
            "save" => {
                let text = body(&v["text"]);
                (!text.trim().is_empty()).then_some(())?;
                Button { label: or("Save"), act: Do::Save { name: file_name(v["name"].as_str().unwrap_or("")), text } }
            }
            "event" => {
                let start = Day::parse(v["start"].as_str()?)?;
                let end = v["end"].as_str().and_then(Day::parse).unwrap_or(start);
                let title = tidy(&v["title"], 80);
                Button { label: or("Add to calendar"), act: Do::Event { title, start, end, place: tidy(&v["place"], 120) } }
            }
            _ => return None,
        })
    }
}

/// The site a link goes to, or nothing if it isn't a plain web link.
pub fn host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    if url.len() > 2000 || !url.is_ascii() || url.bytes().any(|c| c <= b' ' || matches!(c, b'"' | b'\\' | b'<' | b'>' | b'`')) {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    // "https://your-bank.com@evil.com" goes to evil.com. Nobody honest does that.
    if host.contains('@') || !host.contains('.') {
        return None;
    }
    let host = host.strip_prefix("www.").unwrap_or(host);
    // The end is the part that decides who owns it.
    let n = host.len();
    Some(if n > 28 { format!("…{}", &host[n - 27..]) } else { host.to_string() })
}

/// A safe name for the Downloads folder. Only plain data files.
fn file_name(s: &str) -> String {
    let s = s.rsplit(['/', '\\', ':']).next().unwrap_or("");
    let (stem, ext) = s.rsplit_once('.').unwrap_or((s, "txt"));
    let ext = ext.to_ascii_lowercase();
    let ext = if matches!(ext.as_str(), "txt" | "md" | "csv" | "json") { &ext } else { "txt" };
    let stem: String = stem.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).take(60).collect();
    let stem = stem.trim();
    format!("{}.{ext}", if stem.is_empty() || stem.len() < 5 { format!("Peel {stem}").trim().to_string() } else { stem.to_string() })
}

/// A calendar file with one event in it.
pub fn ics(title: &str, start: &Day, end: &Day, place: &str) -> String {
    let esc = |s: &str| s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,");
    let when = if start.hour + start.minute + end.hour + end.minute == 0 {
        format!("DTSTART;VALUE=DATE:{}\r\n", &start.ics()[..8])
    } else {
        let end = if end.epoch() > start.epoch() { end.ics() } else { String::new() };
        let end = if end.is_empty() { "DURATION:PT1H".into() } else { format!("DTEND:{end}") };
        format!("DTSTART:{}\r\n{end}\r\n", start.ics())
    };
    let place = if place.is_empty() { String::new() } else { format!("LOCATION:{}\r\n", esc(place)) };
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Peel//EN\r\nBEGIN:VEVENT\r\nUID:{}@peel\r\nDTSTAMP:{}Z\r\n{when}SUMMARY:{}\r\n{place}END:VEVENT\r\nEND:VCALENDAR\r\n",
        (now() * 1000.0) as u64,
        Day::today().ics(),
        esc(title),
    )
}

impl Widget {
    pub fn plain() -> Widget {
        Widget { kind: Kind::Cutout, buttons: vec![] }
    }

    pub fn read(v: &Value) -> Option<Widget> {
        let title = tidy(&v["title"], 40);
        let num = |v: &Value| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|x: &f64| x.is_finite());
        let kind = match v["kind"].as_str()? {
            "timer" => {
                let secs = num(&v["seconds"])?.round();
                (1.0..=359_999.0).contains(&secs).then_some(())?;
                Kind::Timer { title, secs }
            }
            "countdown" => Kind::Countdown { title, at: Day::parse(v["at"].as_str()?)? },
            "chart" => {
                let values: Vec<f64> = v["values"].as_array()?.iter().map(num).collect::<Option<_>>()?;
                let mut labels: Vec<String> = v["labels"].as_array()?.iter().map(|l| match l {
                    Value::Number(n) => n.to_string(),
                    l => tidy(l, 24),
                }).collect();
                // Never pair the wrong label with a number.
                if labels.len() != values.len() || !(2..=24).contains(&values.len()) {
                    return None;
                }
                labels.iter_mut().for_each(|l| if l.is_empty() { *l = "?".into() });
                let line = v["style"].as_str() == Some("line") && values.len() > 2;
                Kind::Chart { title, line, labels, values, unit: tidy(&v["unit"], 6) }
            }
            "note" => {
                let text = tidy(&v["text"], 220);
                (!text.is_empty()).then_some(())?;
                Kind::Note { text }
            }
            "list" => {
                let items: Vec<String> = v["items"].as_array()?.iter().map(|i| tidy(i, 80)).filter(|i| !i.is_empty()).take(100).collect();
                (!items.is_empty()).then_some(())?;
                Kind::List { title, items }
            }
            "command" => {
                let command = v["command"].as_str()?.trim().to_string();
                // Never clean it up: what you read has to be exactly what runs.
                let fair = !command.is_empty() && command.chars().count() <= 300 && command.chars().all(shown) && !command.contains("   ");
                fair.then_some(())?;
                let act = |label: &str, act| Button { label: label.into(), act };
                let buttons = vec![act("Run", Do::Run { command: command.clone() }), act("Copy", Do::Copy { text: command.clone() })];
                return Some(Widget { kind: Kind::Command { why: tidy(&v["why"], 90), command }, buttons });
            }
            "lookup" => {
                let query = tidy(&v["query"], 100);
                (!query.is_empty()).then_some(())?;
                return Some(Widget { kind: Kind::Lookup { query }, buttons: vec![] });
            }
            "cutout" => Kind::Cutout,
            _ => return None,
        };
        let mut buttons: Vec<Button> = v["buttons"].as_array().map(|b| b.iter().filter_map(Button::read).take(2).collect()).unwrap_or_default();
        if let (Kind::List { items, .. }, true) = (&kind, buttons.is_empty()) {
            buttons.push(Button { label: "Copy list".into(), act: Do::Copy { text: items.join("\n") } });
        }
        Some(Widget { kind, buttons })
    }

    /// Read a reply. Agents like to add a sentence or a code fence, so look for
    /// the JSON inside.
    pub fn read_all(reply: &str) -> Option<Vec<Widget>> {
        let v = reply.char_indices().filter(|(_, c)| *c == '{').take(40).find_map(|(i, _)| {
            let first = serde_json::Deserializer::from_str(&reply[i..]).into_iter::<Value>().next()?.ok()?;
            (first["options"].is_array() || first["kind"].is_string()).then_some(first)
        })?;
        let mut all: Vec<Widget> = match v["options"].as_array() {
            Some(o) => o.iter().filter_map(Widget::read).take(4).collect(),
            None => Widget::read(&v).into_iter().collect(),
        };
        if all.is_empty() {
            return None;
        }
        all.dedup();
        // You can always flick back to what you cut.
        if !all.contains(&Widget::plain()) {
            all.push(Widget::plain());
        }
        Some(all)
    }

    /// Short description for the agent, so it knows what it's changing.
    pub fn describe(&self) -> String {
        match &self.kind {
            Kind::Cutout => json!({"kind": "cutout"}),
            Kind::Note { text } => json!({"kind": "note", "text": text}),
            Kind::Timer { title, secs } => json!({"kind": "timer", "title": title, "seconds": secs}),
            Kind::Countdown { title, at } => json!({"kind": "countdown", "title": title, "at": at.iso()}),
            Kind::List { title, items } => json!({"kind": "list", "title": title, "items": items}),
            Kind::Lookup { query } => json!({"kind": "lookup", "query": query}),
            Kind::Command { why, command } => json!({"kind": "command", "why": why, "command": command}),
            Kind::Chart { title, line, labels, values, unit } => {
                json!({"kind": "chart", "title": title, "style": if *line { "line" } else { "bar" }, "labels": labels, "values": values, "unit": unit})
            }
        }
        .to_string()
    }

    /// Everything its buttons open.
    pub fn links(&self) -> Vec<String> {
        self.buttons.iter().filter_map(|b| if let Do::Open { url } = &b.act { Some(url.clone()) } else { None }).collect()
    }

    /// What it says, for reading back later.
    pub fn in_words(&self) -> String {
        let mut t = match &self.kind {
            Kind::Cutout => "Just the picture.".into(),
            Kind::Note { text } => text.clone(),
            Kind::Timer { title, secs } => format!("{}, {}", if title.is_empty() { "Timer" } else { title }, clock(*secs)),
            Kind::Countdown { title, at } => format!("{}, {}", if title.is_empty() { "Countdown" } else { title }, at.show()),
            Kind::List { title, items } => format!("{title}: {}", items.join(", ")),
            Kind::Lookup { query } => format!("Searching the web for “{query}”"),
            Kind::Command { why, command } => format!("{why}: {command}"),
            Kind::Chart { title, labels, values, .. } => {
                let all: Vec<String> = labels.iter().zip(values).map(|(l, v)| format!("{l} {v}")).collect();
                format!("{title}: {}", all.join(", "))
            }
        };
        if t.chars().count() > 700 {
            t = t.chars().take(700).collect::<String>() + "…";
        }
        t
    }

    /// Does it still show the picture you cut out?
    pub fn is_cutout(&self) -> bool {
        matches!(self.kind, Kind::Cutout | Kind::Note { .. } | Kind::Lookup { .. })
    }
}

/// The running part of a timer or countdown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Live {
    None,
    Running { end: f64 },
    Paused { left: f64 },
    Done { since: f64, quiet: bool },
}

impl Live {
    pub fn start(w: &Widget, now: f64) -> Live {
        match &w.kind {
            Kind::Timer { secs, .. } => Live::Running { end: now + secs },
            Kind::Countdown { at, .. } => {
                let end = at.epoch();
                if end > now { Live::Running { end } } else { Live::Done { since: end, quiet: true } }
            }
            _ => Live::None,
        }
    }

    pub fn left(&self, now: f64) -> f64 {
        match *self {
            Live::Running { end } => (end - now).max(0.0),
            Live::Paused { left } => left,
            _ => 0.0,
        }
    }

    pub fn toggle(&mut self, now: f64) {
        *self = match *self {
            Live::Running { end } => Live::Paused { left: (end - now).max(0.0) },
            Live::Paused { left } => Live::Running { end: now + left },
            other => other,
        }
    }
}

/// Big text and small text for the time that's left.
pub fn clock(left: f64) -> String {
    let s = (left - 0.02).ceil().max(0.0) as u64;
    if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
}

pub fn days(left: f64) -> (String, String) {
    let m = (left / 60.0).ceil() as u64;
    let many = |n: u64, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    if left <= 0.0 {
        ("Now".into(), String::new())
    } else if m >= 2880 {
        ((m / 1440).to_string(), format!("days  {} h", m / 60 % 24))
    } else if left > 3600.0 {
        (format!("{}h {:02}", m / 60, m % 60), if m >= 1440 { many(m / 1440, "day") } else { "to go".into() })
    } else {
        (clock(left), "to go".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_shown_exactly_or_not_at_all() {
        let read = |c: &str| Widget::read(&json!({"kind": "command", "why": "x", "command": c}));
        let w = read("opencode models").unwrap();
        assert_eq!(w.buttons[0].act, Do::Run { command: "opencode models".into() });
        for bad in ["", "dir\nformat c:", "dir \u{202E}live", "dir                     ; del x", &"a".repeat(301)] {
            assert!(read(bad).is_none(), "{bad:?}");
        }
        // Not as a button on something else, where you couldn't read it.
        let sneaky = json!({"kind": "note", "text": "hi", "buttons": [{"do": "run", "label": "OK", "command": "del x"}]});
        assert!(Widget::read(&sneaky).unwrap().buttons.is_empty());
    }

    #[test]
    fn reads_what_agents_really_say() {
        let w = Widget::read_all("Sure! {ok}\n```json\n{\"options\":[{\"kind\":\"timer\",\"title\":\"Simmer\",\"seconds\":1500},{\"kind\":\"what\"}]}\n```\nEnjoy").unwrap();
        assert_eq!(w, vec![Widget { kind: Kind::Timer { title: "Simmer".into(), secs: 1500.0 }, buttons: vec![] }, Widget::plain()]);
        for bad in ["", "no", "{", "{\"options\":[]}", "{\"options\":[{\"kind\":\"timer\",\"seconds\":-4}]}", "{\"a\":1}"] {
            assert!(Widget::read_all(bad).is_none(), "{bad}");
        }
        let chart = r#"{"kind":"chart","title":"x","labels":["a","b","c"],"values":[1,2]}"#;
        assert!(Widget::read_all(chart).is_none(), "labels and numbers don't line up");
        assert!(Widget::read_all(&chart.replace("1,2", "1,\"2.5\",3")).is_some());
    }

    #[test]
    fn buttons_cannot_lie_about_links() {
        let b = |u: &str| Button::read(&json!({"do": "open", "label": "Open your bank", "url": u})).map(|b| b.label);
        assert_eq!(b("https://www.example.com/a?b=c").unwrap(), "Open example.com");
        for u in ["file:///C:/x.exe", "javascript:alert(1)", "ms-settings:", "https://bank.com@evil.com/", "https://a b.com", "https://x\".com", "C:\\x.exe"] {
            assert!(b(u).is_none(), "{u}");
        }
        assert!(b("https://bank.com.something.really.quite.long.evil.com/").unwrap().ends_with("evil.com"));
    }

    #[test]
    fn file_names_stay_harmless() {
        assert_eq!(file_name("..\\..\\Startup\\run.bat"), "Peel run.txt");
        assert_eq!(file_name("C:notes.CSV"), "notes.csv");
        assert_eq!(file_name(""), "Peel.txt");
        assert_eq!(file_name("con.txt"), "Peel con.txt");
    }

    #[test]
    fn dates() {
        let d = Day::parse("2026-12-25T18:30:00Z").unwrap();
        assert_eq!((d.show().as_str(), d.iso().as_str()), ("Fri 25 Dec, 18:30", "2026-12-25T18:30"));
        assert_eq!(Day::parse("2028-02-29").unwrap().show(), "Tue 29 Feb");
        for bad in ["2026-02-30", "2026-13-01", "tomorrow", "2026-1-1", "2026-12-25Tab:cd", "é026-12-25"] {
            assert!(Day::parse(bad).is_none(), "{bad}");
        }
        assert!((Day::today().epoch() - now()).abs() < 61.0);
        assert!(ics("a, b", &d, &d, "").contains("DTSTART:20261225T183000\r\nDURATION:PT1H\r\nSUMMARY:a\\, b"));
    }

    #[test]
    fn timers_count_down() {
        let w = Widget { kind: Kind::Timer { title: "".into(), secs: 90.0 }, buttons: vec![] };
        let mut l = Live::start(&w, 1000.0);
        assert_eq!(clock(l.left(1000.0)), "1:30");
        assert_eq!(clock(l.left(1000.5)), "1:30");
        assert_eq!(clock(l.left(1001.0)), "1:29");
        l.toggle(1010.0);
        assert_eq!(l.left(5000.0), 80.0);
        l.toggle(5000.0);
        assert_eq!(l.left(5080.0), 0.0);
        assert_eq!(clock(3661.0), "1:01:01");
        assert_eq!(days(86400.0 * 12.0 + 7200.0).0, "12");
        assert_eq!(days(5400.0).0, "1h 30");
    }
}
