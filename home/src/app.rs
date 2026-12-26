//! The home screen of the television: which apps there are, where they are, and what the remote does.

use serde::{Deserialize, Serialize};
use std::{
    any::Any,
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::OnceLock,
    time::Duration,
};
use tvkit::{Gfx, Press, Tex, after, cancel};

pub const HOLD: Duration = Duration::from_millis(520);
/// The television's own settings, as an app among the others.
pub const SETTINGS: &str = "settings";

/// What is told to the Java side.
#[derive(Debug, Serialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Order {
    Apps,
    /// The picture of an app, or of something it recommends.
    Picture { key: String, from: String },
    Launch { app: String },
    /// Something an app recommends.
    Start { link: String, app: String },
    Info { app: String },
    Remove { app: String },
    /// Ends it if it isn't needed.
    Close { app: String },
    /// A page of Android's settings, or something of the television itself (sleep, power …).
    System { what: String },
    Shelf,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    /// Made for televisions; the others were put here by the person.
    #[serde(default)]
    pub tv: bool,
    #[serde(default)]
    pub system: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Tip {
    pub app: String,
    pub title: String,
    #[serde(default)]
    pub sub: String,
    pub picture: String,
    pub link: String,
    #[serde(default)]
    pub progress: f32,
    /// Something begun, for the row of all apps.
    #[serde(default)]
    pub begun: bool,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Said {
    Apps { all: Vec<Entry> },
    Shelf { all: Vec<Tip>, allowed: bool },
    Clock { time: String, date: String },
    Net { kind: String },
    /// The Home button, once, twice, or held.
    Home { how: String },
    /// Whether the Home button is ours.
    Service { on: bool },
    NoPicture { key: String },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Kept {
    pub dock: Vec<String>,
    pub grid: Vec<String>,
    pub hidden: HashSet<String>,
    pub wallpaper: usize,
    pub moving: bool,
    pub large: bool,
    pub glass: bool,
    pub previews: bool,
    pub recent: Vec<String>,
    pub begun: bool,
}

impl Default for Kept {
    fn default() -> Self {
        Self { dock: vec![], grid: vec![], hidden: HashSet::new(), wallpaper: 0, moving: false, large: false, glass: true, previews: true, recent: vec![], begun: false }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum At {
    Status,
    Shelf(usize),
    /// Which one of all: first those of the dock, then the others.
    App(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Over {
    None,
    /// What can be done with an app.
    Menu(usize),
    Control(usize),
    Switcher(usize),
    Settings(usize),
}

pub enum Pic {
    Asked,
    Came(u32, u32, Vec<u8>),
    Here(Rc<Tex>),
    Missing,
}

#[derive(Clone, Copy, Default)]
pub struct Lean {
    pub x: f32,
    pub y: f32,
    pub new: bool,
}

pub struct Home {
    pub names: HashMap<String, Entry>,
    pub kept: Kept,
    pub at: At,
    pub over: Over,
    /// An app is being carried around.
    pub carried: bool,
    pub tips: Vec<Tip>,
    pub allowed: bool,
    pub service: bool,
    pub time: String,
    pub date: String,
    pub net: String,
    pub pics: HashMap<String, Pic>,
    pub lean: Lean,
    pub pushed: bool,
    pub note: String,
    pub land: Option<(usize, Tex)>,
    pub land_drawn: f64,
    /// An app was started: its picture grows over the screen.
    pub starting: Option<String>,
    holding: bool,
    held: bool,
    pub shown: bool,
    pub back: u32,
}

static TELL: OnceLock<Box<dyn Fn(String) + Send + Sync>> = OnceLock::new();
static FOLDER: OnceLock<PathBuf> = OnceLock::new();

pub fn install(folder: PathBuf, tell: impl Fn(String) + Send + Sync + 'static) {
    let _ = std::fs::create_dir_all(&folder);
    let _ = FOLDER.set(folder);
    let _ = TELL.set(Box::new(tell));
}

pub fn tell(order: &Order) {
    if let (Some(tell), Ok(words)) = (TELL.get(), serde_json::to_string(order)) {
        tell(words);
    }
}

pub fn said(words: &str) {
    if let Ok(said) = serde_json::from_str::<Said>(words) {
        tvkit::later(move |home: &mut Home| home.heard(said));
    }
}

pub fn picture(key: String, w: u32, h: u32, bytes: Vec<u8>) {
    tvkit::later(move |home: &mut Home| {
        home.pics.insert(key, Pic::Came(w, h, bytes));
    });
}

/// What can be done with an app, for its menu.
pub const MENU: [(&str, &str); 6] = [("Open", "open"), ("Move", "move"), ("", "dock"), ("Hide", "hidden"), ("App Info", "info"), ("Delete App", "bin")];

/// Control Center's tiles: name, sign, what.
pub const CONTROL: [(&str, &str, &str); 8] = [
    ("Sleep", "moon", "sleep"),
    ("Power", "power", "power"),
    ("Network", "wifi", "network"),
    ("Remotes", "blue", "remotes"),
    ("Picture & Sound", "screen", "display"),
    ("Open Apps", "switch", "switcher"),
    ("Home Screen", "grid", "home"),
    ("All Settings", "cog", "settings"),
];

impl tvkit::App for Home {
    fn key(&mut self, key: &str, press: Press) -> bool {
        match press {
            Press::Up => {
                if key == "ok" && std::mem::take(&mut self.holding) {
                    cancel("hold");
                    if !std::mem::take(&mut self.held) {
                        self.press("ok");
                    }
                }
            }
            // On an app OK acts when it is let go: held it opens the menu.
            Press::Down if key == "ok" && matches!(self.at, At::App(_)) && self.over == Over::None && !self.carried => {
                self.holding = true;
                self.held = false;
                after("hold", HOLD, |home: &mut Self| {
                    if home.holding && let At::App(_) = home.at {
                        home.held = true;
                        home.over = Over::Menu(0);
                    }
                });
            }
            Press::Again if matches!(key, "ok" | "back" | "menu") => {}
            _ => self.press(key),
        }
        true
    }

    fn frame(&mut self, g: &mut Gfx) {
        crate::draw::frame(self, g);
        self.lean.new = false;
        self.pushed = false;
    }

    fn any(&mut self) -> &mut dyn Any {
        self
    }

    fn rest(&self) -> Option<Duration> {
        // (A slow landscape needs few pictures a second.)
        (self.kept.moving && self.shown).then_some(Duration::from_millis(83))
    }

    fn shown(&mut self, shown: bool) {
        self.shown = shown;
        if shown {
            self.starting = None;
            cancel("start");
            tell(&Order::Shelf);
        }
    }
}

impl Home {
    pub fn new() -> Self {
        let kept = FOLDER.get().and_then(|folder| std::fs::read(folder.join("home.json")).ok()).and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        tell(&Order::Apps);
        tell(&Order::Shelf);
        Self {
            names: HashMap::new(),
            kept,
            at: At::App(0),
            over: Over::None,
            carried: false,
            tips: vec![],
            allowed: true,
            service: false,
            time: String::new(),
            date: String::new(),
            net: String::new(),
            pics: HashMap::new(),
            lean: Lean::default(),
            pushed: false,
            note: String::new(),
            land: None,
            land_drawn: -1000.,
            starting: None,
            holding: false,
            held: false,
            shown: true,
            back: 0,
        }
    }

    fn save(&self) {
        if let (Some(folder), Ok(bytes)) = (FOLDER.get(), serde_json::to_vec(&self.kept)) {
            let new = folder.join("home.new");
            if std::fs::write(&new, bytes).is_ok() {
                let _ = std::fs::rename(new, folder.join("home.json"));
            }
        }
    }

    pub fn say(&mut self, words: &str) {
        words.clone_into(&mut self.note);
        after("note", Duration::from_secs(4), |home: &mut Self| home.note.clear());
    }

    pub fn columns(&self) -> usize {
        if self.kept.large { 5 } else { 6 }
    }

    pub fn count(&self) -> usize {
        self.kept.dock.len() + self.kept.grid.len()
    }

    pub fn app(&self, place: usize) -> Option<&String> {
        let dock = self.kept.dock.len();
        if place < dock { self.kept.dock.get(place) } else { self.kept.grid.get(place - dock) }
    }

    pub fn name<'a>(&'a self, id: &'a str) -> &'a str {
        self.names.get(id).map_or(id, |entry| &entry.name)
    }

    /// What the app in the dock that is looked at has to show; with the first one, what was begun in all.
    pub fn shelf(&self) -> Vec<&Tip> {
        if !self.kept.previews {
            return vec![];
        }
        let place = match self.at {
            At::App(place) if place < self.kept.dock.len() => place,
            At::Shelf(_) | At::Status => self.back as usize,
            At::App(_) => return vec![],
        };
        let Some(app) = self.app(place) else { return vec![] };
        self.tips.iter().filter(|tip| tip.app == *app).take(20).collect()
    }

    fn heard(&mut self, said: Said) {
        match said {
            Said::Apps { all } => self.sort(all),
            Said::Shelf { all, allowed } => {
                self.tips = all;
                self.allowed = allowed;
                if let At::Shelf(place) = self.at {
                    let many = self.shelf().len();
                    self.at = if many == 0 { At::App(self.back as usize) } else { At::Shelf(place.min(many - 1)) };
                }
            }
            Said::Clock { time, date } => (self.time, self.date) = (time, date),
            Said::Net { kind } => self.net = kind,
            Said::Service { on } => self.service = on,
            Said::NoPicture { key } => {
                self.pics.insert(key, Pic::Missing);
            }
            Said::Home { how } => {
                self.carried = false;
                self.starting = None;
                match how.as_str() {
                    "twice" => self.open_switcher(),
                    "held" => self.over = if matches!(self.over, Over::Control(_)) { Over::None } else { Over::Control(0) },
                    _ if self.over != Over::None => self.over = Over::None,
                    _ => self.at = At::App(0),
                }
            }
        }
    }

    /// Everything keeps its place; new ones come last, those that are gone go.
    fn sort(&mut self, all: Vec<Entry>) {
        self.names = all.into_iter().map(|entry| (entry.id.clone(), entry)).collect();
        self.names.insert(SETTINGS.into(), Entry { id: SETTINGS.into(), name: "Settings".into(), tv: true, system: true });
        let kept = &mut self.kept;
        let names = &self.names;
        kept.dock.retain(|id| names.contains_key(id));
        kept.grid.retain(|id| names.contains_key(id));
        kept.recent.retain(|id| names.contains_key(id));
        let had: HashSet<String> = kept.dock.iter().chain(&kept.grid).chain(&kept.hidden).cloned().collect();
        let mut new: Vec<&Entry> = names.values().filter(|entry| !had.contains(&entry.id)).collect();
        new.sort_by_key(|entry| (rank(entry), entry.name.to_lowercase()));
        let columns = if kept.large { 5 } else { 6 };
        for entry in new {
            if !kept.begun && kept.dock.len() < columns && entry.id != SETTINGS {
                kept.dock.push(entry.id.clone());
            } else {
                kept.grid.push(entry.id.clone());
            }
        }
        kept.begun |= names.len() > 1;
        if let At::App(place) = self.at {
            self.at = At::App(place.min(self.count().saturating_sub(1)));
        }
        self.save();
    }

    // ------------------------------------------------------------ the remote

    fn press(&mut self, key: &str) {
        let (x, y) = match key {
            "left" => (-1., 0.),
            "right" => (1., 0.),
            "up" => (0., -1.),
            "down" => (0., 1.),
            _ => (0., 0.),
        };
        self.lean = Lean { x, y, new: x != 0. || y != 0. };
        self.pushed = key == "ok";
        match self.over.clone() {
            Over::Menu(at) => self.press_menu(key, at),
            Over::Control(at) => self.press_control(key, at),
            Over::Switcher(at) => self.press_switcher(key, at),
            Over::Settings(at) => self.press_settings(key, at),
            Over::None if key == "menu" => self.over = if matches!(self.at, At::App(_)) { Over::Menu(0) } else { Over::Control(0) },
            Over::None if self.carried => self.carry(key),
            Over::None => self.press_home(key),
        }
    }

    fn press_home(&mut self, key: &str) {
        let (dock, all, columns) = (self.kept.dock.len(), self.count(), self.columns());
        match (self.at, key) {
            (At::Status, "down" | "back") => self.at = if self.shelf().is_empty() { At::App(self.back as usize) } else { At::Shelf(0) },
            (At::Status, "ok") => self.over = Over::Control(0),
            (At::Shelf(place), "left") => self.at = At::Shelf(place.saturating_sub(1)),
            (At::Shelf(place), "right") => self.at = At::Shelf((place + 1).min(self.shelf().len().saturating_sub(1))),
            (At::Shelf(_), "up") => self.at = At::Status,
            (At::Shelf(_), "down" | "back") => self.at = At::App(self.back as usize),
            (At::Shelf(place), "ok") => {
                if let Some(tip) = self.shelf().get(place).map(|tip| (*tip).clone()) {
                    self.remember(&tip.app);
                    tell(&Order::Start { link: tip.link, app: tip.app });
                }
            }
            (At::App(place), "left") => {
                let first = if place < dock { 0 } else { dock + (place - dock) / columns * columns };
                self.at = At::App(place.saturating_sub(1).max(first));
            }
            (At::App(place), "right") => {
                let last = if place < dock { dock - 1 } else { (dock + (place - dock) / columns * columns + columns - 1).min(all - 1) };
                self.at = At::App((place + 1).min(last));
            }
            (At::App(place), "up") if place < dock => {
                self.back = place as u32;
                self.at = if self.shelf().is_empty() { At::Status } else { At::Shelf(0) };
            }
            (At::App(place), "up") if place < dock + columns => self.at = if dock > 0 { At::App((place - dock).min(dock - 1)) } else { At::Status },
            (At::App(place), "up") => self.at = At::App(place - columns),
            (At::App(place), "down") if place < dock => {
                if all > dock {
                    self.at = At::App((dock + place).min(all - 1));
                }
            }
            (At::App(place), "down") => {
                // Into a last row that is shorter, too.
                let below = place + columns;
                let last_row = (all - 1 - dock) / columns;
                if below < all {
                    self.at = At::App(below);
                } else if (place - dock) / columns < last_row {
                    self.at = At::App(all - 1);
                }
            }
            (At::App(place), "ok") => self.start(place),
            (At::App(_), "back") => self.at = At::App(0),
            _ => {}
        }
    }

    fn start(&mut self, place: usize) {
        let Some(app) = self.app(place).cloned() else { return };
        if app == SETTINGS {
            return tell(&Order::System { what: "settings".into() });
        }
        self.remember(&app);
        self.starting = Some(app.clone());
        // (If nothing came of it, the home screen comes back.)
        after("start", Duration::from_secs(4), |home: &mut Self| home.starting = None);
        tell(&Order::Launch { app });
    }

    fn remember(&mut self, app: &str) {
        self.kept.recent.retain(|other| other != app);
        self.kept.recent.insert(0, app.to_owned());
        self.kept.recent.truncate(12);
        self.pics.remove(&format!("screen:{app}"));
        self.save();
    }

    /// Carrying an app: it changes places with its neighbour.
    fn carry(&mut self, key: &str) {
        let At::App(place) = self.at else { return };
        let (dock, all, columns) = (self.kept.dock.len(), self.count(), self.columns());
        let swap = |home: &mut Self, a: usize, b: usize| {
            let dock = home.kept.dock.len();
            if a < dock {
                home.kept.dock.swap(a, b);
            } else {
                home.kept.grid.swap(a - dock, b - dock);
            }
            home.at = At::App(b);
        };
        match key {
            "left" if place > 0 && place != dock => swap(self, place, place - 1),
            "right" if place + 1 < all && place + 1 != dock => swap(self, place, place + 1),
            "down" if place < dock => {
                let app = self.kept.dock.remove(place);
                let to = place.min(self.kept.grid.len());
                self.kept.grid.insert(to, app);
                self.at = At::App(self.kept.dock.len() + to);
            }
            "down" => {
                let to = (place + columns).min(all - 1);
                let app = self.kept.grid.remove(place - dock);
                self.kept.grid.insert(to - dock, app);
                self.at = At::App(to);
            }
            "up" if place >= dock + columns => {
                let app = self.kept.grid.remove(place - dock);
                self.kept.grid.insert(place - dock - columns, app);
                self.at = At::App(place - columns);
            }
            "up" if place >= dock => {
                let app = self.kept.grid.remove(place - dock);
                let to = (place - dock).min(dock);
                self.kept.dock.insert(to, app);
                // The dock is full: its last one makes room.
                if self.kept.dock.len() > columns && let Some(last) = self.kept.dock.pop() {
                    self.kept.grid.insert(0, last);
                }
                self.at = At::App(to.min(self.kept.dock.len() - 1));
            }
            "ok" | "back" => {
                self.carried = false;
                self.save();
            }
            _ => {}
        }
    }

    pub fn in_dock(&self) -> bool {
        matches!(self.at, At::App(place) if place < self.kept.dock.len())
    }

    fn press_menu(&mut self, key: &str, at: usize) {
        let At::App(place) = self.at else { return self.over = Over::None };
        let Some(app) = self.app(place).cloned() else { return self.over = Over::None };
        let many = if app == SETTINGS { 4 } else { MENU.len() };
        match key {
            "up" => self.over = Over::Menu(at.saturating_sub(1)),
            "down" => self.over = Over::Menu((at + 1).min(many - 1)),
            "ok" => {
                self.over = Over::None;
                match at {
                    0 => self.start(place),
                    1 => self.carried = true,
                    2 => {
                        self.carried = true;
                        if self.in_dock() { self.carry("down") } else {
                            while !self.in_dock() {
                                self.carry("up");
                            }
                        }
                        self.carry("ok");
                    }
                    3 => {
                        self.kept.dock.retain(|other| *other != app);
                        self.kept.grid.retain(|other| *other != app);
                        self.kept.hidden.insert(app);
                        self.at = At::App(place.min(self.count().saturating_sub(1)));
                        self.save();
                        self.say("Hidden. Home Screen settings bring it back.");
                    }
                    4 => tell(&Order::Info { app }),
                    _ => tell(&Order::Remove { app }),
                }
            }
            _ => self.over = Over::None,
        }
    }

    fn press_control(&mut self, key: &str, at: usize) {
        let to = match key {
            "left" => at - at % 2,
            "right" => at | 1,
            "up" => if at >= 2 { at - 2 } else { at },
            "down" => if at + 2 < CONTROL.len() { at + 2 } else { at },
            "ok" => {
                self.over = Over::None;
                return match CONTROL[at].2 {
                    "switcher" => self.open_switcher(),
                    "home" => self.over = Over::Settings(0),
                    what => {
                        if matches!(what, "sleep" | "power") && !self.service {
                            self.say("Turn on the Home button first, in Home Screen settings");
                            return self.over = Over::Settings(0);
                        }
                        tell(&Order::System { what: what.to_owned() });
                    }
                };
            }
            _ => return self.over = Over::None,
        };
        self.over = Over::Control(to);
    }

    fn open_switcher(&mut self) {
        if self.kept.recent.is_empty() {
            self.over = Over::None;
            return self.say("No apps have been opened yet");
        }
        self.over = Over::Switcher(0);
    }

    fn press_switcher(&mut self, key: &str, at: usize) {
        match key {
            "left" => self.over = Over::Switcher(at.saturating_sub(1)),
            "right" => self.over = Over::Switcher((at + 1).min(self.kept.recent.len() - 1)),
            "up" => {
                let app = self.kept.recent.remove(at);
                tell(&Order::Close { app });
                self.save();
                self.over = if self.kept.recent.is_empty() { Over::None } else { Over::Switcher(at.min(self.kept.recent.len() - 1)) };
            }
            "ok" => {
                let app = self.kept.recent[at].clone();
                self.over = Over::None;
                self.remember(&app);
                tell(&Order::Launch { app });
            }
            _ => self.over = Over::None,
        }
    }

    pub fn settings(&self) -> Vec<(&'static str, String, &'static str)> {
        let on = |on: bool| if on { "On" } else { "Off" }.to_owned();
        let mut all = vec![
            ("Home Button", if self.service { "On".to_owned() } else { "Set Up".to_owned() }, "Makes the Home button open this home screen. Android asks once: choose Home in the list and turn it on."),
            ("Wallpaper", crate::draw::LANDS[self.kept.wallpaper % crate::draw::LANDS.len()].0.to_owned(), "Drawn by the TV itself. Nothing is downloaded."),
            ("Moving Wallpaper", on(self.kept.moving), "The landscape drifts slowly. It keeps the graphics chip a little busy."),
            ("Icon Size", if self.kept.large { "Large" } else { "Default" }.to_owned(), "Six icons in a row, or five large ones."),
            ("Liquid Glass", on(self.kept.glass), "Glass that bends what is behind it. Off: plain and lighter."),
            ("Previews from Apps", if !self.kept.previews { "Off".to_owned() } else if self.allowed { "On".to_owned() } else { "Allow".to_owned() }, "Films and series that the apps in the dock suggest, above the dock."),
        ];
        if !self.kept.hidden.is_empty() {
            all.push(("Show Hidden Apps", self.kept.hidden.len().to_string(), "Puts them back at the end."));
        }
        all
    }

    fn press_settings(&mut self, key: &str, at: usize) {
        let many = self.settings().len();
        match key {
            "up" => self.over = Over::Settings(at.saturating_sub(1)),
            "down" => self.over = Over::Settings((at + 1).min(many - 1)),
            "back" => self.over = Over::None,
            "ok" | "left" | "right" => {
                let lands = crate::draw::LANDS.len();
                match at {
                    0 if key == "ok" => tell(&Order::System { what: "access".into() }),
                    1 => self.kept.wallpaper = (self.kept.wallpaper % lands + if key == "left" { lands - 1 } else { 1 }) % lands,
                    2 => self.kept.moving = !self.kept.moving,
                    3 => {
                        self.kept.large = !self.kept.large;
                        while self.kept.dock.len() > self.columns() && let Some(last) = self.kept.dock.pop() {
                            self.kept.grid.insert(0, last);
                        }
                    }
                    4 => self.kept.glass = !self.kept.glass,
                    5 if self.kept.previews && !self.allowed => tell(&Order::System { what: "listings".into() }),
                    5 => self.kept.previews = !self.kept.previews,
                    6 => {
                        let mut back: Vec<String> = self.kept.hidden.drain().collect();
                        back.sort();
                        self.kept.grid.extend(back.into_iter().filter(|id| self.names.contains_key(id)));
                        self.over = Over::Settings(5);
                    }
                    _ => {}
                }
                self.save();
            }
            _ => {}
        }
    }
}

/// What people have a Shield for comes first, once: after that they sort it themselves.
fn rank(entry: &Entry) -> usize {
    const FIRST: [&str; 14] = ["skolebot.stremiotv", "youtube", "netflix", "smarttube", "stremio", "disney", "hbo", "max", "amazon", "plex", "spotify", "drtv", "tv2", "kodi"];
    let id = entry.id.to_lowercase();
    FIRST.iter().position(|word| id.contains(word)).unwrap_or(if entry.tv && !entry.system { 20 } else if entry.tv { 30 } else { 40 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tvkit::App;

    fn home(many: usize) -> Home {
        let mut home = Home::new();
        home.kept = Kept::default();
        home.sort((0..many).map(|i| Entry { id: format!("app{i:02}"), name: format!("App {i:02}"), tv: true, system: false }).collect());
        home
    }

    #[test]
    fn everything_has_one_place() {
        let mut home = home(20);
        assert_eq!(home.kept.dock.len(), 6);
        assert_eq!(home.count(), 21);
        // A person who presses anything at all.
        let mut seed = 7u32;
        for _ in 0..20_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let key = ["up", "down", "left", "right", "ok", "back", "menu", "down", "right"][(seed >> 16) as usize % 9];
            home.key(key, Press::Down);
            home.key(key, Press::Up);
            let mut all: Vec<&String> = home.kept.dock.iter().chain(&home.kept.grid).chain(&home.kept.hidden).collect();
            all.sort();
            all.dedup();
            assert_eq!(all.len(), 21);
            assert!(home.kept.dock.len() <= home.columns());
            if let At::App(place) = home.at {
                assert!(place < home.count().max(1), "{place} of {}", home.count());
            }
        }
    }

    #[test]
    fn new_and_gone() {
        let mut home = home(8);
        home.kept.grid.swap(0, 1);
        let before = home.kept.grid.clone();
        let mut all: Vec<Entry> = home.names.values().filter(|entry| entry.id != SETTINGS && entry.id != "app00").cloned().collect();
        all.push(Entry { id: "new".into(), name: "New".into(), tv: true, system: false });
        home.sort(all);
        assert_eq!(home.kept.dock.len(), 5);
        assert_eq!(home.kept.grid[..before.len()], before[..]);
        assert_eq!(home.kept.grid.last().unwrap(), "new");
    }
}
