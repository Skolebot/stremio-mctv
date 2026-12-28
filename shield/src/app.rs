//! What there is and what the remote does with it. How it looks is in `draw.rs`.

use crate::{
    core::{self, StremioField as Field},
    env,
    player::{self, Order, Said, Track},
    stream_badges, subs,
};
use serde::{Deserialize, Serialize};
use std::{
    any::Any,
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
use stremio_core::{
    constants::*,
    models::{catalogs_with_extra::CatalogsWithExtra, common::Loadable, player::Selected},
    runtime::msg::{Action, ActionLoad, ActionPlayer},
    types::{
        addon::{ResourcePath, ResourceRequest},
        library::LibraryItem,
        resource::{MetaItem, MetaItemPreview, Stream, StreamSource, Video},
    },
};
use tvkit::{Gfx, Press, Tex, after, cancel, now, since};

const HIDE_AFTER: Duration = Duration::from_secs(4);
const HOLD: Duration = Duration::from_millis(480);
/// Places in the sidebar besides the pages.
pub const SIDE_WHO: usize = 100;
pub const SIDE_UPDATE: usize = 101;
pub const LETTERS: &str = "abcdefghijklmnopqrstuvwxyzæøå";
const DEVICE: &str = "shield";
const TURN: Duration = Duration::from_secs(9);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Page {
    SignIn,
    Who,
    Rows,
    Film,
    Playing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tab {
    Search,
    Home,
    Films,
    Series,
    Library,
    Settings,
}

pub const TABS: [(Tab, &str, &str); 6] = [
    (Tab::Search, "Search", "find"),
    (Tab::Home, "Home", "home"),
    (Tab::Films, "Films", "film"),
    (Tab::Series, "Series", "series"),
    (Tab::Library, "Library", "library"),
    (Tab::Settings, "Settings", "gear"),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Zone {
    Buttons,
    Rows,
    Letters,
    Settings,
    Seasons,
    Parts,
}

/// Where the remote is while a film plays.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum At {
    Line,
    /// Subtitles, sound, the next one.
    Sign(usize),
    /// Under the line.
    Tab(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub card: String,
    /// When there is no such picture.
    pub other: String,
    pub back: String,
    pub logo: String,
    pub line: String,
    pub words: String,
    pub sub: String,
    pub progress: f32,
    /// Being watched: choosing it goes on at once.
    pub goes_on: bool,
}

pub struct Line {
    pub title: String,
    pub wide: bool,
    pub items: Vec<Item>,
    pub col: usize,
}

#[derive(Clone)]
pub struct Part {
    pub id: String,
    pub season: u32,
    pub episode: u32,
    pub title: String,
    pub words: String,
    pub picture: String,
    pub progress: f32,
    pub seen: bool,
}

#[derive(Default)]
pub struct Film {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub back: String,
    pub other: String,
    pub logo: String,
    pub poster: String,
    pub line: String,
    pub words: String,
    pub label: String,
    preview: Option<MetaItemPreview>,
    base: Option<ResourceRequest>,
    pub kept: bool,
    pub parts: Vec<Part>,
    pub seasons: Vec<u32>,
    pub season: usize,
    /// Which of `parts` are in the season on screen.
    pub in_season: Vec<usize>,
    pub part: usize,
    /// What Play plays, and from where.
    video: String,
    pub at: u64,
    /// The person chose a season: it stays.
    chose: bool,
    pub answered: bool,
}

pub struct Src {
    stream: Stream,
    request: ResourceRequest,
    url: String,
    pub badges: stream_badges::Source,
    pub from: String,
    pub words: String,
    /// It would play, as far as one can tell before.
    good: bool,
}

#[derive(Clone)]
pub enum Pick {
    None,
    Inner(String),
    Outer(String),
    Audio(String),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub glass: bool,
    pub updates: bool,
    pub best: bool,
    subs: String,
    audio: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { glass: true, updates: true, best: true, subs: String::new(), audio: String::new() }
    }
}

/// How the remote moved last, for cards to lean that way.
#[derive(Clone, Copy, Default)]
pub struct Lean {
    pub x: f32,
    pub y: f32,
    pub new: bool,
}

pub struct Tv {
    pub page: Page,
    pub who: crate::who::Who,
    /// When the way in began to play.
    pub opened: Option<Instant>,
    pub opening: bool,
    /// A newer version of the app lies here: its number, and the file.
    pub update: Option<(String, String)>,
    pub zone: Zone,
    pub tab: Tab,
    /// The sidebar is out, and where the remote is in it.
    pub side: Option<usize>,
    pub button: usize,
    pub featured: Vec<Item>,
    pub turn: usize,
    turned: Instant,
    pub lines: Vec<Line>,
    pub row: usize,
    asked_rows: usize,
    asking_again: bool,
    addons: Vec<String>,
    pub words: String,
    pub letter: usize,
    pub set_at: usize,
    pub set: Settings,
    was_signed_in: bool,
    pub code: String,
    pub square: Option<(usize, Vec<bool>)>,
    pub busy: bool,
    pub empty: &'static str,
    pub lean: Lean,
    pub pushed: bool,

    pub film: Film,
    pub sources: Vec<Src>,
    sources_for: String,
    pub loading: usize,
    torrents: usize,
    pub out: bool,
    pub source: usize,
    /// Play as soon as there is something to play.
    auto: Option<Instant>,
    tried: HashSet<String>,
    playing: Option<usize>,
    last_group: Option<(String, String)>,

    pub paused: bool,
    pub waiting: bool,
    pub shown: bool,
    pub at: At,
    pub info: bool,
    ms: u64,
    pub len: u64,
    pub ready: u64,
    when: Instant,
    told: Instant,
    speed: f32,
    pub fast: bool,
    holding: bool,
    hide: Instant,
    pub play_line: String,
    pub has_next: bool,
    audio: Vec<Track>,
    text: Vec<Track>,
    outer: Vec<(String, String, String)>,
    cues: Vec<subs::Cue>,
    cues_from: String,
    chose_words: bool,
    pub pick: Vec<(String, Pick)>,
    pub pick_title: &'static str,
    pub pick_is: usize,
    pub pick_at: usize,
    pub note: String,
    /// The newest small copy of the film's picture.
    pub copy: Option<(u32, u32, Vec<u8>)>,
    pub square_tex: Option<Tex>,
    told_going: Vec<player::Going>,
    wanted: Option<(String, String)>,
}

/// From any thread, on the screen's.
pub fn later(work: impl FnOnce(&mut Tv) + Send + 'static) {
    tvkit::later(work);
}

/// Whether the app may look for new versions: the switch as it was kept last.
pub fn wants_updates() -> bool {
    std::fs::read(env::home().join("settings.json")).ok().and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok()).unwrap_or_default().updates
}

pub fn changed(fields: Vec<Field>) {
    later(move |tv| tv.changed(&fields));
}

pub fn said(words: &str) {
    match serde_json::from_str::<Said>(words) {
        Ok(said) => later(move |tv| tv.heard(said)),
        Err(error) => tracing::warn!(%error, "the player said something odd"),
    }
}

/// A small copy of the film's picture.
pub fn frame(w: u32, h: u32, bytes: Vec<u8>) {
    later(move |tv| {
        if tv.page == Page::Playing {
            tv.copy = Some((w, h, bytes));
        }
    });
}

pub fn peeked(_id: u64, _w: u32, _h: u32, _bytes: Vec<u8>) {}

fn addons() -> Vec<String> {
    core::read(|tv| tv.ctx.profile.addons.iter().map(|addon| addon.transport_url.to_string()).collect()).unwrap_or_default()
}

impl tvkit::App for Tv {
    fn key(&mut self, key: &str, press: Press) -> bool {
        // The way in: enough of it.
        if self.opening {
            if press == Press::Down {
                self.opening = false;
            }
            return true;
        }
        if self.page == Page::Who {
            if press != Press::Up {
                let x = match key { "left" => -1., "right" => 1., _ => 0. };
                self.lean = Lean { x, y: 0., new: x != 0. };
            }
            self.who_key(key, press);
            return true;
        }
        if press == Press::Up {
            if key == "ok" {
                self.let_go();
            }
            return true;
        }
        if matches!(key, "up" | "down" | "left" | "right" | "ok" | "back") {
            self.press(key, press == Press::Again);
            return true;
        }
        // A keyboard types where there is something to look for.
        if self.page == Page::Rows && self.tab == Tab::Search {
            if key == "delete" {
                self.words.pop();
            } else if let Some(c) = key.chars().next().filter(|c| c.is_alphanumeric() || *c == ' ') {
                self.words.push(c);
            }
            self.look();
            return true;
        }
        false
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
        match self.page {
            // (The line moves a point about twice a second; subtitles want to be on time.)
            Page::Playing if self.shown => Some(Duration::from_millis(250)),
            Page::Playing if !self.cues.is_empty() && !self.paused => Some(Duration::from_millis(100)),
            Page::Rows if self.turning() => Some(TURN.saturating_sub(since(self.turned)).max(Duration::from_millis(50))),
            _ => None,
        }
    }

    fn shown(&mut self, shown: bool) {
        if !shown && self.page == Page::Playing && !self.paused {
            self.pause(true);
        }
    }
}

impl Tv {
    pub fn new() -> Self {
        let file = env::home().join("settings.json");
        let set = std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        let now = now();
        Self {
            page: Page::Rows,
            who: Default::default(),
            opened: None,
            opening: true,
            update: None,
            zone: Zone::Buttons,
            tab: Tab::Home,
            side: None,
            button: 0,
            featured: vec![],
            turn: 0,
            turned: now,
            lines: vec![],
            row: 0,
            asked_rows: 0,
            asking_again: false,
            addons: vec![],
            words: String::new(),
            letter: 0,
            set_at: 0,
            set,
            was_signed_in: false,
            code: String::new(),
            square: None,
            busy: true,
            empty: "",
            lean: Lean::default(),
            pushed: false,
            film: Film::default(),
            sources: vec![],
            sources_for: String::new(),
            loading: 0,
            torrents: 0,
            out: false,
            source: 0,
            auto: None,
            tried: HashSet::new(),
            playing: None,
            last_group: None,
            paused: false,
            waiting: false,
            shown: false,
            at: At::Line,
            info: false,
            ms: 0,
            len: 0,
            ready: 0,
            when: now,
            told: now,
            speed: 1.,
            fast: false,
            holding: false,
            hide: now,
            play_line: String::new(),
            has_next: false,
            audio: vec![],
            text: vec![],
            outer: vec![],
            cues: vec![],
            cues_from: String::new(),
            chose_words: false,
            pick: vec![],
            pick_title: "",
            pick_is: 0,
            pick_at: 0,
            note: String::new(),
            copy: None,
            square_tex: None,
            told_going: vec![],
            wanted: None,
        }
    }

    /// The core is there: show what it has.
    pub fn ready(&mut self) {
        self.was_signed_in = core::signed_in();
        self.addons = addons();
        core::load_home();
        self.opened = Some(now());
        if self.was_signed_in {
            self.fill();
            if crate::profiles::start() {
                self.ask_who(true);
            }
        } else {
            self.sign_in();
        }
        self.tell_going();
        self.after_who();
    }

    /// Whoever is watching is known: what was chosen on the home screen goes on now.
    pub fn after_who(&mut self) {
        if self.page == Page::Who {
            if self.who.gate {
                return;
            }
            self.page = Page::Rows;
        }
        if let Some((kind, id)) = self.wanted.take() {
            self.open_wanted(kind, id);
        }
    }

    /// Another profile was opened: nothing of the one before stays on the screen.
    pub fn start_over(&mut self) {
        self.tab = Tab::Home;
        self.zone = Zone::Buttons;
        (self.row, self.button, self.turn, self.asked_rows) = (0, 0, 0, 0);
        self.lines.clear();
        self.featured.clear();
        self.words.clear();
        self.film = Film::default();
        self.sources.clear();
        self.last_group = None;
        self.addons = addons();
        self.was_signed_in = true;
        self.busy = true;
        core::load_home();
        self.fill();
        self.tell_going();
    }

    pub fn update_came(&mut self, name: String, file: String) {
        if self.update.as_ref().is_none_or(|update| update.0 != name) && self.page != Page::Playing {
            self.say(&format!("Version {name} is ready. It’s in the sidebar."));
        }
        self.update = Some((name, file));
    }

    /// Which pictures of people the sidebar shows.
    pub fn person(&self) -> Option<crate::profiles::Person> {
        let (id, _) = crate::profiles::here()?;
        crate::profiles::account().filter(|account| account.several())?.person(&id).cloned()
    }

    /// Android keeps a list of what is being watched, and home screens show it.
    fn tell_going(&mut self) {
        let all: Vec<player::Going> = core::read(|tv| {
            let of = |item: &LibraryItem| {
                let shown = going_on(item);
                let picture = if shown.back.is_empty() { shown.other.clone() } else { shown.back };
                player::Going { kind: item.r#type.clone(), id: item.id.clone(), name: item.name.clone(), sub: shown.sub, picture, other: shown.other, at: item.state.time_offset, len: item.state.duration }
            };
            tv.going_on.items.iter().take(10).map(|item| of(&item.library_item)).collect()
        })
        .unwrap_or_default();
        if all != self.told_going {
            self.told_going.clone_from(&all);
            player::tell(Order::Going { all });
        }
    }

    /// Chosen on the home screen: it goes on at once.
    fn open_wanted(&mut self, kind: String, id: String) {
        let item = core::read(|tv| tv.ctx.library.items.get(&id).map(going_on)).flatten().unwrap_or_else(|| Item { kind, id: id.clone(), back: hub(&id, "background"), logo: hub(&id, "logo"), ..Item::default() });
        if self.page == Page::Playing {
            self.stop();
        }
        self.side = None;
        self.open(&item, self.set.best);
    }

    pub fn say(&mut self, words: &str) {
        words.clone_into(&mut self.note);
        after("note", Duration::from_millis(3500), |tv: &mut Self| tv.note.clear());
    }

    fn save(&self) {
        if let Ok(bytes) = serde_json::to_vec(&self.set) {
            let _ = env::write_whole(&env::home().join("settings.json"), &bytes);
        }
    }

    pub fn has_hero(&self) -> bool {
        matches!(self.tab, Tab::Home | Tab::Films | Tab::Series)
    }

    pub fn hero(&self) -> Option<&Item> {
        self.featured.get(self.turn)
    }

    fn turning(&self) -> bool {
        self.has_hero() && self.zone == Zone::Buttons && self.side.is_none() && self.featured.len() > 1
    }

    /// The next of the big ones, by itself.
    pub fn turn_by_itself(&mut self) {
        if self.page == Page::Rows && self.turning() && since(self.turned) >= TURN {
            self.turn_to((self.turn + 1) % self.featured.len());
        }
    }

    fn turn_to(&mut self, to: usize) {
        self.turn = to;
        self.turned = now();
        if let Some(next) = self.featured.get((to + 1) % self.featured.len().max(1)) {
            crate::pictures::soon(&next.back, crate::pictures::Size::Full);
            crate::pictures::soon(&next.logo, crate::pictures::Size::Logo);
        }
    }

    // ------------------------------------------------------------ news from the core

    fn changed(&mut self, fields: &[Field]) {
        if fields.contains(&Field::Ctx) {
            let signed_in = core::signed_in();
            let addons = addons();
            if addons != self.addons || signed_in != self.was_signed_in {
                self.addons = addons;
                self.asked_rows = 0;
                core::load_home();
            }
            if signed_in && !self.was_signed_in && self.page == Page::SignIn {
                cancel("link");
                self.page = Page::Rows;
                self.zone = Zone::Buttons;
                self.say("You're signed in");
            }
            // (Stremio has ended the session: there is nobody to choose any more.)
            if !signed_in && self.page == Page::Who && !self.who_busy() {
                self.who = Default::default();
                self.sign_in();
            }
            self.was_signed_in = signed_in;
        }
        if self.page != Page::Playing && (fields.contains(&Field::GoingOn) || fields.contains(&Field::Ctx)) {
            self.tell_going();
        }
        if fields.contains(&Field::Link) && self.page == Page::SignIn {
            self.link();
        }
        if fields.contains(&Field::Film) && (self.page == Page::Film || self.auto.is_some()) {
            self.fill_film();
        }
        if fields.contains(&Field::Player) && self.page == Page::Playing {
            self.fill_player();
        }
        let rows = [Field::Board, Field::GoingOn, Field::Search, Field::Library, Field::Ctx];
        if self.page != Page::Playing && fields.iter().any(|field| rows.contains(field)) {
            self.fill();
        }
    }

    // ------------------------------------------------------------ signing in

    fn sign_in(&mut self) {
        self.page = Page::SignIn;
        self.side = None;
        self.code.clear();
        self.square = None;
        self.square_tex = None;
        core::ask_code();
        after("link", Duration::from_secs(3), Self::ask_link);
    }

    fn ask_link(&mut self) {
        if self.page != Page::SignIn {
            return;
        }
        // (No code yet, for want of internet: ask again.)
        match core::read(|tv| matches!(tv.link.code, Some(Loadable::Err(_)))) {
            Some(true) => core::ask_code(),
            _ => core::ask_if_linked(),
        }
        after("link", Duration::from_secs(3), Self::ask_link);
    }

    fn link(&mut self) {
        let Some((code, data)) = core::read(|tv| (tv.link.code.clone(), tv.link.data.clone())) else { return };
        match code {
            Some(Loadable::Ready(code)) if self.code != code.code => {
                if let Ok(square) = qrcode::QrCode::new(code.link.as_bytes()) {
                    let dark = square.to_colors().into_iter().map(|dot| dot == qrcode::Color::Dark).collect();
                    self.square = Some((square.width(), dark));
                    self.square_tex = None;
                }
                self.code = code.code;
            }
            Some(Loadable::Err(_)) => self.say("Stremio doesn't answer. Is the TV on the internet?"),
            _ => {}
        }
        if let Some(Loadable::Ready(key)) = data {
            cancel("link");
            core::sign_in(key.auth_key);
        }
    }

    // ------------------------------------------------------------ rows

    /// The rows of this page, from what the core has now.
    fn fill(&mut self) {
        let wanted: Vec<(String, bool, Vec<Item>)> = core::read(|tv| match self.tab {
            Tab::Home | Tab::Films | Tab::Series => {
                let kind = match self.tab {
                    Tab::Films => "movie",
                    Tab::Series => "series",
                    _ => "",
                };
                let mut rows = Vec::new();
                let going: Vec<Item> = tv
                    .going_on
                    .items
                    .iter()
                    .filter(|item| kind.is_empty() || item.library_item.r#type == kind)
                    .take(20)
                    .map(|item| going_on(&item.library_item))
                    .collect();
                if !going.is_empty() {
                    rows.push(("Continue Watching".to_owned(), true, going));
                }
                rows.extend(catalogs(&tv.board, &tv.ctx.profile.addons, kind));
                rows
            }
            Tab::Library => {
                let mut items: Vec<&LibraryItem> = tv.ctx.library.items.values().filter(|item| !item.removed && !item.temp).collect();
                items.sort_by_key(|item| std::cmp::Reverse(item.state.last_watched.unwrap_or(item.mtime)));
                let mut rows = Vec::new();
                for (title, kind) in [("Films", "movie"), ("Series", "series"), ("Other", "")] {
                    let of: Vec<Item> = items
                        .iter()
                        .filter(|item| if kind.is_empty() { item.r#type != "movie" && item.r#type != "series" } else { item.r#type == kind })
                        .take(200)
                        .map(|item| from_library(item))
                        .collect();
                    if !of.is_empty() {
                        rows.push((title.to_owned(), false, of));
                    }
                }
                rows
            }
            Tab::Search if self.words.trim().chars().count() > 1 => catalogs(&tv.search, &tv.ctx.profile.addons, ""),
            _ => vec![],
        })
        .unwrap_or_default();

        // The big ones at the top: of the first two rows of posters, in turns. They stay while they are looked at.
        if self.has_hero() && self.featured.is_empty() {
            let mut from: Vec<_> = wanted.iter().filter(|row| !row.1).take(2).map(|row| row.2.iter().filter(|item| !item.back.is_empty())).collect();
            for _ in 0..3 {
                for row in &mut from {
                    if let Some(item) = row.next() && !self.featured.iter().any(|other| other.id == item.id) {
                        self.featured.push(item.clone());
                    }
                }
            }
            // (Only one row has come yet: wait for the other, for both kinds.)
            if from.len() < 2 && self.featured.len() < 3 {
                self.featured.clear();
            } else if !self.featured.is_empty() {
                self.turn_to(0);
            }
        }

        let before = self.lines.get(self.row).map(|line| line.title.clone());
        let mut old: Vec<Line> = std::mem::take(&mut self.lines);
        for (title, wide, items) in wanted {
            let place = old.iter().position(|line| line.title == title && line.wide == wide);
            let mut line = match place {
                Some(place) => old.remove(place),
                None => Line { title, wide, items: vec![], col: 0 },
            };
            if line.items != items {
                // (The one looked at stays the one looked at, wherever it went.)
                let on = line.items.get(line.col).map(|item| item.id.clone());
                line.col = on.and_then(|id| items.iter().position(|item| item.id == id)).unwrap_or(line.col).min(items.len().saturating_sub(1));
                line.items = items;
            }
            self.lines.push(line);
        }
        if self.zone == Zone::Rows {
            self.row = before
                .and_then(|title| self.lines.iter().position(|line| line.title == title))
                .unwrap_or(self.row)
                .min(self.lines.len().saturating_sub(1));
            if self.lines.is_empty() {
                self.zone = if self.tab == Tab::Search { Zone::Letters } else { Zone::Buttons };
            }
        } else {
            self.row = 0;
        }
        let waiting = match self.tab {
            _ if self.has_hero() => self.lines.len() < 2 && self.featured.is_empty(),
            Tab::Search => self.words.trim().chars().count() > 1 && self.lines.is_empty() && searching(),
            _ => false,
        };
        let cut_off = waiting && self.has_hero() && no_answers();
        if cut_off && !self.asking_again {
            self.asking_again = true;
            after("again", Duration::from_secs(6), |tv: &mut Self| {
                tv.asking_again = false;
                core::load_home();
            });
        }
        self.empty = match self.tab {
            _ if cut_off && self.lines.is_empty() => "Nothing answers. Is the TV on the internet? It keeps trying.",
            Tab::Library if self.lines.is_empty() => "Your library is empty. Films and series you add with + come here.",
            Tab::Search if self.words.trim().chars().count() > 1 && self.lines.is_empty() && !waiting => "Nothing was found.",
            _ => "",
        };
        self.busy = waiting && !cut_off;
        // The rest of the rows, once the first ones are there.
        if self.has_hero() && self.lines.len() >= 3 && self.asked_rows == 0 {
            self.asked_rows = 60;
            after("rows", Duration::from_millis(900), |_: &mut Self| core::load_rows(Field::Board, 60));
        }
    }

    fn is_kept(&self, id: &str) -> bool {
        core::read(|tv| tv.ctx.library.items.get(id).is_some_and(|item| !item.removed && !item.temp)).unwrap_or(false)
    }

    pub fn hero_kept(&self) -> bool {
        self.hero().is_some_and(|item| self.is_kept(&item.id))
    }

    pub fn account(&self) -> String {
        core::read(|tv| tv.ctx.profile.auth.as_ref().map(|auth| auth.user.email.clone())).flatten().unwrap_or_default()
    }

    pub fn settings(&self) -> [(&'static str, String); 6] {
        let on = |on: bool| if on { "On" } else { "Off" }.to_owned();
        [
            ("Play the Best Source by Itself", on(self.set.best)),
            ("Liquid Glass", on(self.set.glass)),
            ("Subtitles", match self.words_language().as_str() {
                "" => "Off".to_owned(),
                code => language(code),
            }),
            ("Audio Language", if self.set.audio.is_empty() { "Original".to_owned() } else { language(&self.set.audio) }),
            ("Look for New Versions", on(self.set.updates)),
            (if core::signed_in() { "Sign Out" } else { "Sign In" }, String::new()),
        ]
    }

    /// Which subtitles come on by themselves. Not chosen here yet: what the account says.
    fn words_language(&self) -> String {
        match self.set.subs.as_str() {
            "off" => String::new(),
            "" => core::read(|tv| tv.ctx.profile.settings.subtitles_language.clone()).flatten().unwrap_or_default(),
            chosen => chosen.to_owned(),
        }
    }

    // ------------------------------------------------------------ the remote

    pub fn press(&mut self, key: &str, again: bool) {
        // (Held down, only moving goes on.)
        if again && matches!(key, "ok" | "back") {
            return;
        }
        let (x, y) = match key {
            "left" => (-1., 0.),
            "right" => (1., 0.),
            "up" => (0., -1.),
            "down" => (0., 1.),
            _ => (0., 0.),
        };
        self.lean = Lean { x, y, new: x != 0. || y != 0. };
        self.pushed = key == "ok";
        self.turned = now();
        if self.side.is_some() {
            return self.press_side(key);
        }
        match self.page {
            Page::SignIn => {
                if matches!(key, "ok" | "back") {
                    cancel("link");
                    self.page = Page::Rows;
                    self.zone = Zone::Buttons;
                    self.fill();
                }
            }
            Page::Who => {}
            Page::Rows => self.press_rows(key),
            Page::Film if self.out => self.press_sources(key),
            Page::Film => self.press_film(key),
            Page::Playing => self.press_playing(key, again),
        }
    }

    fn open_side(&mut self) {
        self.side = TABS.iter().position(|(tab, ..)| *tab == self.tab);
    }

    fn press_side(&mut self, key: &str) {
        let Some(at) = self.side else { return };
        match key {
            // Over the pages: who is watching. Over the settings: a new version, when there is one.
            "up" if at == SIDE_WHO => {}
            "up" if at == 0 && crate::profiles::can_switch() => self.side = Some(SIDE_WHO),
            "up" if at == SIDE_UPDATE => self.side = Some(TABS.len() - 2),
            "up" if at + 1 == TABS.len() && self.update.is_some() => self.side = Some(SIDE_UPDATE),
            "up" => self.side = Some(at.saturating_sub(1)),
            "down" if at == SIDE_WHO => self.side = Some(0),
            "down" if at == SIDE_UPDATE => self.side = Some(TABS.len() - 1),
            "down" if at + 2 == TABS.len() && self.update.is_some() => self.side = Some(SIDE_UPDATE),
            "down" => self.side = Some((at + 1).min(TABS.len() - 1)),
            "ok" if at == SIDE_WHO => self.ask_who(false),
            "ok" if at == SIDE_UPDATE => {
                if let Some((_, file)) = self.update.clone() {
                    player::tell(Order::Install { file });
                }
            }
            "left" | "right" if at >= TABS.len() => self.side = None,
            "back" if self.tab == Tab::Home => player::tell(Order::Leave),
            "back" => {
                self.go_to(Tab::Home);
                self.side = Some(1);
            }
            _ => {
                self.go_to(TABS[at].0);
                self.side = None;
            }
        }
    }

    fn go_to(&mut self, tab: Tab) {
        if tab != self.tab {
            self.tab = tab;
            self.row = 0;
            self.button = 0;
            self.lines.clear();
            self.featured.clear();
            self.turn = 0;
        }
        self.zone = match tab {
            Tab::Search => Zone::Letters,
            Tab::Settings => Zone::Settings,
            Tab::Library => Zone::Rows,
            _ => Zone::Buttons,
        };
        self.fill();
    }

    fn press_rows(&mut self, key: &str) {
        match (self.zone, key) {
            (Zone::Buttons, "left") if self.button > 0 => self.button -= 1,
            (Zone::Buttons, "left") if self.turn > 0 => self.turn_to(self.turn - 1),
            (Zone::Buttons, "right") if self.button < 1 => self.button = 1,
            (Zone::Buttons, "right") if self.turn + 1 < self.featured.len() => {
                self.turn_to(self.turn + 1);
                self.button = 0;
            }
            (Zone::Buttons, "right") => {}
            (Zone::Buttons, "ok") => {
                let Some(item) = self.hero().cloned() else { return };
                if self.button == 0 { self.open(&item, false) } else { self.keep(&item) }
            }
            (Zone::Buttons | Zone::Letters, "down") => {
                if !self.lines.is_empty() {
                    self.zone = Zone::Rows;
                    self.row = 0;
                }
            }
            (Zone::Rows, "left") if self.lines.get(self.row).is_some_and(|line| line.col > 0) => self.lines[self.row].col -= 1,
            (Zone::Rows, "right") => {
                if let Some(line) = self.lines.get_mut(self.row) {
                    line.col = (line.col + 1).min(line.items.len().saturating_sub(1));
                }
            }
            (Zone::Rows, "down") => self.row = (self.row + 1).min(self.lines.len().saturating_sub(1)),
            (Zone::Rows, "up") if self.row > 0 => self.row -= 1,
            (Zone::Rows, "up") if self.has_hero() => {
                self.zone = Zone::Buttons;
                self.button = 0;
            }
            (Zone::Rows, "up") if self.tab == Tab::Search => self.zone = Zone::Letters,
            // First back to the start of the row, as Apple's does it, then out.
            (Zone::Rows, "back") if self.lines.get(self.row).is_some_and(|line| line.col > 3) => self.lines[self.row].col = 0,
            (Zone::Rows, "back") if self.row > 0 || self.has_hero() => {
                self.row = 0;
                self.zone = if self.has_hero() { Zone::Buttons } else { Zone::Rows };
                self.button = 0;
            }
            (Zone::Rows, "ok") => {
                if let Some(item) = self.lines.get(self.row).and_then(|line| line.items.get(line.col)).cloned() {
                    let on = item.goes_on && self.set.best;
                    self.open(&item, on);
                }
            }
            (Zone::Letters, "left") if self.letter > 0 => self.letter -= 1,
            (Zone::Letters, "right") => self.letter = (self.letter + 1).min(LETTERS.chars().count() + 1),
            (Zone::Letters, "ok") => {
                match LETTERS.chars().nth(self.letter) {
                    Some(letter) => self.words.push(letter),
                    None if self.letter == LETTERS.chars().count() => self.words.push(' '),
                    None => {
                        self.words.pop();
                    }
                }
                self.look();
            }
            (Zone::Settings, "down") => self.set_at = (self.set_at + 1).min(5),
            (Zone::Settings, "up") if self.set_at > 0 => self.set_at -= 1,
            (Zone::Settings, "ok" | "right") => self.change_setting(key),
            (_, "up" | "back" | "left") => self.open_side(),
            _ => {}
        }
    }

    fn change_setting(&mut self, key: &str) {
        const SPOKEN: [&str; 9] = ["", "eng", "dan", "jpn", "swe", "nor", "ger", "fre", "spa"];
        let step = |now: &str| {
            let place = SPOKEN.iter().position(|code| *code == now).unwrap_or(0);
            SPOKEN[(place + 1) % SPOKEN.len()]
        };
        match self.set_at {
            0 => self.set.best = !self.set.best,
            1 => self.set.glass = !self.set.glass,
            2 => {
                let to = step(&self.words_language());
                self.set.subs = if to.is_empty() { "off" } else { to }.to_owned();
            }
            3 => self.set.audio = step(&self.set.audio).to_owned(),
            4 => self.set.updates = !self.set.updates,
            _ if key != "ok" => return,
            _ if core::signed_in() => {
                core::sign_out();
                self.say("You're signed out");
            }
            _ => self.sign_in(),
        }
        self.save();
    }

    fn look(&mut self) {
        after("look", Duration::from_millis(450), |tv: &mut Self| {
            let words = tv.words.trim().to_owned();
            if words.chars().count() > 1 {
                core::search(&words);
            }
            tv.fill();
        });
    }

    fn keep(&mut self, item: &Item) {
        let kept = self.is_kept(&item.id);
        let preview = core::read(|tv| {
            tv.board
                .catalogs
                .iter()
                .chain(&tv.search.catalogs)
                .flatten()
                .filter_map(|page| match &page.content {
                    Some(Loadable::Ready(items)) => Some(items),
                    _ => None,
                })
                .flatten()
                .find(|preview| preview.id == item.id)
                .cloned()
                .or_else(|| tv.ctx.library.items.get(&item.id).map(of_library))
        })
        .flatten();
        if let Some(preview) = preview {
            core::keep(preview, !kept);
            self.say(if kept { "Removed from your library" } else { "Added to your library" });
        }
    }

    // ------------------------------------------------------------ a film

    fn open(&mut self, item: &Item, play: bool) {
        self.film = Film {
            kind: item.kind.clone(),
            id: item.id.clone(),
            name: item.name.clone(),
            back: item.back.clone(),
            other: item.other.clone(),
            poster: item.other.clone(),
            logo: item.logo.clone(),
            line: item.line.clone(),
            words: item.words.clone(),
            label: if play { "One Moment" } else { "Play" }.to_owned(),
            ..Film::default()
        };
        self.page = Page::Film;
        self.zone = Zone::Buttons;
        self.button = 0;
        self.out = false;
        self.busy = true;
        self.sources.clear();
        self.sources_for.clear();
        self.tried.clear();
        self.auto = play.then(now);
        core::load_film(&item.kind, &item.id, None);
        if play {
            self.wait_to_play();
        }
        self.fill_film();
    }

    fn fill_film(&mut self) {
        let id = self.film.id.clone();
        let Some((meta, base, item, all_failed, watched)) = core::read(|tv| {
            let film = &tv.film;
            if film.selected.as_ref().is_none_or(|selected| selected.meta_path.id != id) {
                return None;
            }
            let found = film.meta_items.iter().find_map(|page| match &page.content {
                Some(Loadable::Ready(meta)) => Some((meta.clone(), page.request.clone())),
                _ => None,
            });
            let failed = !film.meta_items.is_empty() && film.meta_items.iter().all(|page| matches!(page.content, Some(Loadable::Err(_))));
            let (meta, base) = found.unzip();
            Some((meta, base, film.library_item.clone(), failed, film.watched.clone()))
        })
        .flatten() else {
            return;
        };
        if all_failed && !self.film.answered {
            self.film.answered = true;
            self.busy = false;
            self.say("None of your add-ons knows this one");
        }
        if let Some(meta) = meta {
            self.fill_meta(&meta, item.as_ref(), |video| watched.as_ref().is_some_and(|watched| watched.get_video(&video.id)));
            self.film.base = base;
            if self.sources_for != self.film.video {
                self.sources_for = self.film.video.clone();
                self.sources.clear();
                core::load_film(&self.film.kind, &self.film.id, Some(&self.film.video));
            }
        }
        self.fill_sources();
    }

    fn fill_meta(&mut self, meta: &MetaItem, item: Option<&LibraryItem>, seen: impl Fn(&Video) -> bool) {
        let preview = &meta.preview;
        let first = !self.film.answered;
        let kept = self.is_kept(&preview.id);
        let film = &mut self.film;
        film.answered = true;
        film.name = preview.name.clone();
        if let Some(back) = &preview.background {
            film.back = back.to_string();
        }
        if let Some(logo) = &preview.logo {
            film.logo = logo.to_string();
        }
        if let Some(poster) = &preview.poster {
            film.poster = poster.to_string();
        }
        film.preview = Some(preview.clone());
        film.kept = kept;
        let state = item.map(|item| &item.state);
        let (going, at) = state.and_then(|state| Some((state.video_id.clone()?, state.time_offset))).unwrap_or_default();
        let series = meta.videos.iter().any(|video| video.series_info.is_some());
        let mut label = "Play".to_owned();
        if series {
            let number = |video: &Video| video.series_info.as_ref().map(|info| (info.season, info.episode)).unwrap_or_default();
            let mut parts: Vec<&Video> = meta.videos.iter().filter(|video| video.series_info.is_some()).collect();
            parts.sort_by_key(|video| number(video));
            let mut seasons: Vec<u32> = parts.iter().map(|video| number(video).0).collect();
            seasons.dedup();
            // (Specials last.)
            seasons.sort_by_key(|season| if *season == 0 { u32::MAX } else { *season });
            let now = chrono::Utc::now();
            let out = |video: &&&Video| video.released.is_none_or(|day| day <= now);
            let story = || parts.iter().filter(|video| number(video).0 > 0).filter(out);
            let next = parts
                .iter()
                .find(|video| video.id == going && at > 0)
                .or_else(|| {
                    let last = story().rposition_seen(&seen);
                    last.map_or_else(|| story().next(), |last| story().nth(last + 1).or_else(|| story().last()))
                })
                .or(parts.first());
            if let Some(next) = next {
                let (season, episode) = number(next);
                let resumes = next.id == going && at > 0;
                film.video = next.id.clone();
                film.at = if resumes { at } else { 0 };
                label = format!("{} S{season}, E{episode}", if resumes { "Resume" } else { "Play" });
                if !film.chose {
                    film.season = seasons.iter().position(|other| *other == season).unwrap_or(0);
                }
            }
            film.parts = parts
                .iter()
                .map(|video| {
                    let (season, episode) = number(video);
                    let on = video.id == going && at > 0;
                    Part {
                        id: video.id.clone(),
                        season,
                        episode,
                        title: video.title.clone(),
                        words: match (&video.released, out(&video)) {
                            (Some(day), false) => format!("Out {}", day.format("%-d %B")),
                            _ => stream_badges::clean(video.overview.as_deref().unwrap_or_default()),
                        },
                        picture: video.thumbnail.clone().unwrap_or_default(),
                        progress: if on { state.map_or(0., |state| share(at, state.duration)) } else { 0. },
                        seen: seen(video) && !on,
                    }
                })
                .collect();
            film.seasons = seasons;
            film.count_season();
            if first {
                film.part = film.play_part();
            }
        } else {
            film.video = preview.behavior_hints.default_video_id.clone().unwrap_or_else(|| preview.id.clone());
            film.at = at;
            if at > 0 {
                label = "Resume".to_owned();
            }
        }
        film.label = if self.auto.is_some() { "One Moment".to_owned() } else { label };
        film.line = about(preview, state.filter(|state| !series && state.time_offset > 0).map(|state| left(state.time_offset, state.duration)));
        film.words = stream_badges::clean(preview.description.as_deref().unwrap_or_default());
        self.busy = false;
    }

    fn press_film(&mut self, key: &str) {
        let many = self.film.in_season.len();
        let seasons = self.film.seasons.len();
        match (self.zone, key) {
            (Zone::Buttons, "back") => {
                self.auto = None;
                cancel("play");
                self.page = Page::Rows;
                self.button = 0;
                self.zone = match self.tab {
                    _ if !self.lines.is_empty() && (self.row > 0 || !self.has_hero() || self.from_row()) => Zone::Rows,
                    Tab::Search => Zone::Letters,
                    _ => Zone::Buttons,
                };
                self.fill();
            }
            (_, "back") => self.zone = Zone::Buttons,
            (Zone::Buttons, "left") => self.button = self.button.saturating_sub(1),
            (Zone::Buttons, "right") => self.button = (self.button + 1).min(2),
            (Zone::Buttons, "ok") => match self.button {
                0 => self.play_when_ready(),
                1 => self.open_sources(),
                _ => {
                    if let Some(preview) = self.film.preview.clone() {
                        let kept = self.is_kept(&preview.id);
                        core::keep(preview, !kept);
                        self.film.kept = !kept;
                        self.say(if kept { "Removed from your library" } else { "Added to your library" });
                    }
                }
            },
            (Zone::Buttons, "down") if many > 0 => {
                self.zone = if seasons > 1 { Zone::Seasons } else { Zone::Parts };
                self.film.part = self.film.play_part();
            }
            (Zone::Seasons, "left" | "right") => {
                let to = if key == "left" { self.film.season.saturating_sub(1) } else { (self.film.season + 1).min(seasons - 1) };
                if to != self.film.season {
                    self.film.season = to;
                    self.film.chose = true;
                    self.film.count_season();
                    self.film.part = self.film.play_part();
                }
            }
            (Zone::Seasons, "up") => self.zone = Zone::Buttons,
            (Zone::Seasons, "down" | "ok") if many > 0 => self.zone = Zone::Parts,
            (Zone::Parts, "up") => self.zone = if seasons > 1 { Zone::Seasons } else { Zone::Buttons },
            (Zone::Parts, "left") => self.film.part = self.film.part.saturating_sub(1),
            (Zone::Parts, "right") => self.film.part = (self.film.part + 1).min(many.saturating_sub(1)),
            (Zone::Parts, "ok") => {
                let Some(part) = self.film.in_season.get(self.film.part).map(|place| &self.film.parts[*place]) else { return };
                let id = part.id.clone();
                if id != self.film.video {
                    self.film.at = 0;
                }
                self.sources_for = id.clone();
                self.film.video = id.clone();
                self.sources.clear();
                core::load_film(&self.film.kind, &self.film.id, Some(&id));
                self.play_when_ready();
            }
            _ => {}
        }
    }

    /// It was opened from a card, not from the big picture.
    fn from_row(&self) -> bool {
        self.lines.get(self.row).and_then(|line| line.items.get(line.col)).is_some_and(|item| item.id == self.film.id) && self.hero().is_none_or(|item| item.id != self.film.id)
    }

    // ------------------------------------------------------------ sources
    fn fill_sources(&mut self) {
        let video = self.sources_for.clone();
        let Some((mut found, loading, torrents)) = core::read(|tv| {
            let film = &tv.film;
            let ours = film.selected.as_ref().and_then(|selected| selected.stream_path.as_ref()).is_some_and(|path| path.id == video);
            if !ours {
                return (vec![], 1, 0);
            }
            let mut found = Vec::new();
            let (mut loading, mut torrents) = (0, 0);
            for page in film.meta_streams.iter().chain(&film.streams) {
                let streams = match &page.content {
                    Some(Loadable::Ready(streams)) => streams,
                    Some(Loadable::Loading) => {
                        loading += 1;
                        continue;
                    }
                    _ => continue,
                };
                let from = tv
                    .ctx
                    .profile
                    .addons
                    .iter()
                    .find(|addon| addon.transport_url == page.request.base)
                    .map(|addon| addon.manifest.name.clone())
                    .unwrap_or_default();
                for stream in streams {
                    match &stream.source {
                        StreamSource::Url { url } if matches!(url.scheme(), "http" | "https") => found.push(Src {
                            url: url.to_string(),
                            badges: read_badges(stream),
                            words: words_of(stream),
                            stream: stream.clone(),
                            request: page.request.clone(),
                            from: from.clone(),
                            good: true,
                        }),
                        StreamSource::Torrent { .. } => torrents += 1,
                        _ => {}
                    }
                }
            }
            (found, loading, torrents)
        }) else {
            return;
        };
        self.loading = loading;
        self.torrents = torrents;
        for source in &mut found {
            let badges = &source.badges;
            // (The Shield's chip doesn't know AV1: it would be a slide show.)
            let too_new = badges.badges.iter().any(|badge| badge == "AV1");
            source.good = !badges.plain && badges.state != stream_badges::State::Waiting && !too_new;
        }
        let ranked = stream_ranking::rank_streams(
            found.iter().enumerate().map(|(place, source)| stream_ranking::RankInput {
                id: place.to_string(),
                name: source.stream.name.clone().unwrap_or_default(),
                description: source.stream.description.clone().unwrap_or_default(),
                addon: source.from.clone(),
                original_index: place,
                size_bytes: source.stream.behavior_hints.video_size,
                seeders: None,
                debrid: match source.badges.state {
                    stream_badges::State::Ready => Some(stream_ranking::DebridAvailability::Cached),
                    stream_badges::State::Waiting => Some(stream_ranking::DebridAvailability::Uncached),
                    _ => None,
                },
            }),
            stream_ranking::RankingMode::Smart,
            true,
        );
        let mut order: Vec<(bool, usize)> = ranked.iter().map(|one| (one.filtered, one.input.original_index)).collect();
        // The same kind as the episode before, then the good ones.
        let group = self.last_group.clone();
        order.sort_by_key(|(filtered, place)| {
            let source = &found[*place];
            let same = group.as_ref().is_some_and(|(base, group)| {
                source.request.base.as_str() == base && source.stream.behavior_hints.binge_group.as_ref() == Some(group)
            });
            (!(same && source.good), !source.good, *filtered)
        });
        let on = self.sources.get(self.source).map(|source| source.url.clone());
        let mut found: Vec<Option<Src>> = found.into_iter().map(Some).collect();
        self.sources = order.iter().filter_map(|(_, place)| found[*place].take()).collect();
        self.source = on.filter(|_| self.source > 0).and_then(|url| self.sources.iter().position(|source| source.url == url)).unwrap_or(0);
        self.try_to_play();
    }

    fn open_sources(&mut self) {
        self.auto = None;
        self.out = true;
        self.source = 0;
        if self.sources.is_empty() && self.loading == 0 {
            self.nothing();
        }
    }

    fn press_sources(&mut self, key: &str) {
        match key {
            "up" => self.source = self.source.saturating_sub(1),
            "down" => self.source = (self.source + 1).min(self.sources.len().saturating_sub(1)),
            "back" | "left" => self.out = false,
            "ok" if self.source < self.sources.len() => {
                self.tried.clear();
                self.out = false;
                self.start(self.source);
            }
            _ => {}
        }
    }

    fn play_when_ready(&mut self) {
        self.tried.clear();
        if !self.set.best {
            return self.open_sources();
        }
        self.auto = Some(now());
        self.wait_to_play();
        self.try_to_play();
    }

    fn wait_to_play(&mut self) {
        after("play", Duration::from_millis(400), |tv: &mut Self| {
            tv.try_to_play();
            if tv.auto.is_some() {
                tv.wait_to_play();
            }
        });
    }

    /// Not the very first that comes, unless it is as good as it gets: all have answered, or enough time went by.
    fn try_to_play(&mut self) {
        let Some(asked) = self.auto else { return };
        if self.film.video.is_empty() || self.sources_for != self.film.video {
            if self.film.answered && self.film.preview.is_none() {
                self.auto = None;
                cancel("play");
            }
            return;
        }
        let good = self.sources.iter().position(|source| source.good && !self.tried.contains(&source.url));
        let patient = since(asked) < Duration::from_secs(5);
        if self.loading > 0 && (patient || good.is_none()) && since(asked) < Duration::from_secs(35) {
            return;
        }
        self.auto = None;
        cancel("play");
        match good {
            Some(place) => self.start(place),
            None => {
                if self.page == Page::Playing {
                    self.stop();
                }
                self.fill_film();
                self.out = !self.sources.is_empty();
                self.nothing();
            }
        }
    }

    fn nothing(&mut self) {
        let words = if self.sources.is_empty() && self.torrents > 0 {
            "Only torrents were found. They need TorBox or something like it in your add-ons."
        } else if self.sources.is_empty() {
            "No add-on has this one"
        } else {
            "Nothing that's ready. Choose one yourself."
        };
        self.say(words);
    }

    // ------------------------------------------------------------ playing

    fn start(&mut self, place: usize) {
        let Some(source) = self.sources.get(place) else { return };
        let url = source.url.clone();
        let selected = Selected {
            stream: source.stream.clone(),
            stream_request: Some(source.request.clone()),
            meta_request: self.film.base.clone(),
            subtitles_path: Some(ResourcePath::without_extra(SUBTITLES_RESOURCE_NAME, &self.film.kind, &self.film.video)),
        };
        let headers = source.stream.behavior_hints.proxy_headers.as_ref().map(|headers| headers.request.clone()).unwrap_or_default();
        self.last_group = source.stream.behavior_hints.binge_group.clone().map(|group| (source.request.base.to_string(), group));
        let line = [source.badges.resolution.clone(), source.badges.quality.clone(), source.from.clone()];
        tracing::info!(from = env::hidden(&url), at = self.film.at, "playing");
        self.tried.insert(url.clone());
        self.playing = Some(place);
        self.page = Page::Playing;
        self.out = false;
        self.paused = false;
        self.waiting = true;
        self.shown = false;
        self.at = At::Line;
        self.info = false;
        self.ms = self.film.at;
        self.len = 0;
        self.ready = 0;
        self.when = now();
        self.speed = 1.;
        self.fast = false;
        self.audio.clear();
        self.text.clear();
        self.outer.clear();
        self.cues.clear();
        self.cues_from.clear();
        self.chose_words = false;
        self.pick.clear();
        let part = self.film.parts.iter().find(|part| part.id == self.film.video);
        let line = part
            .map(|part| format!("S{}, E{} · {}", part.season, part.episode, part.title))
            .into_iter()
            .chain(line.into_iter().filter(|word| !word.is_empty()))
            .collect::<Vec<_>>()
            .join("  ·  ");
        self.play_line = line;
        self.has_next = false;
        self.copy = None;
        core::act(Some(Field::Player), Action::Load(ActionLoad::Player(Box::new(selected))));
        player::tell(Order::Load {
            url,
            headers,
            at: self.film.at,
            audio: short(&self.set.audio).to_owned(),
            text: short(&self.words_language()).to_owned(),
            live: false,
            rate: true,
            voices: false,
            night: false,
        });
    }

    fn stop(&mut self) {
        player::tell(Order::Stop);
        core::act(Some(Field::Player), Action::Unload);
        cancel("hold");
        self.playing = None;
        self.film.at = self.ms;
        self.page = Page::Film;
        self.zone = Zone::Buttons;
        self.button = 0;
        self.shown = false;
        self.pick.clear();
        self.copy = None;
        self.fill_film();
    }

    pub fn clock(&self) -> u64 {
        if self.paused || self.waiting {
            return self.ms;
        }
        self.ms + (since(self.when).as_secs_f32() * 1000. * self.speed) as u64
    }

    /// What is said now, from an add-on's subtitles.
    pub fn words_now(&self) -> String {
        subs::at(&self.cues, self.clock())
    }

    /// Called with every picture: the buttons go by themselves.
    pub fn tick(&mut self) {
        if self.shown && !self.paused && self.pick.is_empty() && !self.info && since(self.hide) > HIDE_AFTER {
            self.show_buttons(false);
        }
    }

    fn show_buttons(&mut self, shown: bool) {
        if self.shown != shown {
            self.shown = shown;
            player::tell(Order::Frames { on: shown && self.set.glass, out: shown });
        }
        if !shown {
            self.info = false;
            self.at = At::Line;
        }
    }

    fn fill_player(&mut self) {
        let Some((next, mut outer)) = core::read(|tv| {
            let mut found: Vec<(String, String, String)> = Vec::new();
            for page in &tv.player.subtitles {
                if let Some(Loadable::Ready(subtitles)) = &page.content {
                    let from = tv.ctx.profile.addons.iter().find(|addon| addon.transport_url == page.request.base).map(|addon| addon.manifest.name.clone()).unwrap_or_default();
                    found.extend(subtitles.iter().map(|one| (one.lang.clone(), from.clone(), one.url.to_string())));
                }
            }
            (tv.player.next_video.is_some(), found)
        }) else {
            return;
        };
        let own = self.playing.and_then(|place| self.sources.get(place)).map(|source| source.stream.subtitles.clone()).unwrap_or_default();
        outer.extend(own.into_iter().map(|one| (one.lang, "the source".to_owned(), one.url.to_string())));
        // The languages of this home first, no more than three of each.
        let ours = [self.words_language(), "eng".to_owned(), "dan".to_owned()];
        let rank = |lang: &str| ours.iter().position(|one| short(one) == short(lang)).unwrap_or(9);
        outer.sort_by_key(|(lang, ..)| (rank(lang), language(lang)));
        let mut many: HashMap<String, usize> = HashMap::new();
        outer.retain(|(lang, ..)| {
            let count = many.entry(short(lang).to_owned()).or_default();
            *count += 1;
            *count <= 3
        });
        self.outer = outer;
        self.has_next = next;
        self.words_by_themselves();
    }

    /// The wanted language isn't in the film: an add-on's.
    fn words_by_themselves(&mut self) {
        let wanted = self.words_language();
        if self.chose_words || wanted.is_empty() || self.len == 0 || self.text.iter().any(|track| short(&track.lang) == short(&wanted)) {
            return;
        }
        if let Some((_, _, link)) = self.outer.iter().find(|(lang, ..)| short(lang) == short(&wanted)).cloned() {
            self.chose_words = true;
            self.load_words(link);
        }
    }

    fn load_words(&mut self, link: String) {
        self.cues.clear();
        self.cues_from = link.clone();
        player::tell(Order::Text { id: String::new() });
        env::spawn(async move {
            let cues = async {
                let answer = env::client().get(&link).send().await.ok()?.error_for_status().ok()?;
                Some(subs::parse(&subs::decode(&answer.bytes().await.ok()?)))
            }
            .await
            .unwrap_or_default();
            later(move |app| {
                if app.cues_from == link {
                    if cues.is_empty() {
                        app.cues_from.clear();
                        app.say("Those subtitles couldn't be fetched");
                    }
                    app.cues = cues;
                }
            });
        });
    }

    fn heard(&mut self, said: Said) {
        if let Said::Key { name } = &said {
            return self.media_key(name);
        }
        if let Said::Open { kind, id } = said {
            if self.page != Page::Who && core::started() && !self.addons.is_empty() {
                self.open_wanted(kind, id);
            } else {
                self.wanted = Some((kind, id));
            }
            return;
        }
        if let Said::Kept { why } = &said {
            return self.say(why);
        }
        if self.page != Page::Playing {
            return;
        }
        match said {
            Said::State { playing, waiting } => {
                self.ms = self.clock();
                self.when = now();
                if self.waiting && !waiting {
                    tracing::info!("the film goes");
                }
                self.waiting = waiting;
                if !waiting && playing == self.paused {
                    self.paused = !playing;
                    core::player(ActionPlayer::PausedChanged { paused: self.paused });
                }
            }
            Said::Pos { ms, len, ready } => {
                let first = self.len == 0 && len > 0;
                self.ms = ms;
                self.len = len;
                self.when = now();
                self.ready = ready;
                if first {
                    self.words_by_themselves();
                }
                if len > 0 && !self.waiting && since(self.told) > Duration::from_secs(1) {
                    self.told = now();
                    core::player(ActionPlayer::TimeChanged { time: ms, duration: len, device: DEVICE.into() });
                }
            }
            Said::Tracks { audio, text } => {
                self.audio = audio;
                self.text = text;
                self.words_by_themselves();
            }
            // It was to go on from beyond this source's end: another cut of the film. From the start, then.
            Said::Ended if self.film.at > 0 && self.playing.is_some() && (self.len == 0 || self.film.at + 1000 >= self.len) => {
                tracing::info!("this source is shorter than where it was left");
                self.film.at = 0;
                if let Some(place) = self.playing {
                    self.start(place);
                }
            }
            Said::Ended => {
                core::player(ActionPlayer::Ended);
                if !self.next() {
                    self.ms = 0;
                    self.stop();
                }
            }
            Said::Failed { why } => {
                tracing::warn!(why, "a source didn't play");
                self.film.at = if self.len > 0 { self.clock() } else { self.film.at };
                if self.tried.len() < 4 {
                    self.say("That one didn't play. Trying the next…");
                    self.auto = Some(now() - Duration::from_secs(5));
                    self.try_to_play();
                } else {
                    self.stop();
                    self.out = true;
                    self.say("None of the first four played. Choose another.");
                }
            }
            Said::Away => {
                if !self.paused {
                    self.pause(true);
                }
            }
            _ => {}
        }
    }

    fn next(&mut self) -> bool {
        let Some(next) = core::read(|tv| tv.player.next_video.clone()).flatten() else { return false };
        self.film.video = next.id.clone();
        self.film.at = 0;
        self.film.chose = false;
        self.sources_for = next.id.clone();
        self.sources.clear();
        self.tried.clear();
        self.playing = None;
        self.waiting = true;
        self.show_buttons(false);
        player::tell(Order::Stop);
        core::load_film(&self.film.kind, &self.film.id, Some(&next.id));
        self.auto = Some(now());
        self.wait_to_play();
        self.say(&format!("Next: {}", next.title));
        true
    }

    fn pause(&mut self, pause: bool) {
        self.ms = self.clock();
        self.when = now();
        self.paused = pause;
        player::tell(if pause { Order::Pause } else { Order::Play });
        core::player(ActionPlayer::PausedChanged { paused: pause });
    }

    fn jump(&mut self, by: i64) {
        let most = if self.len > 0 { self.len.saturating_sub(1500) } else { u64::MAX };
        self.ms = self.clock().saturating_add_signed(by * 1000).min(most);
        self.when = now();
        player::tell(Order::Seek { ms: self.ms });
        if self.len > 0 {
            core::player(ActionPlayer::Seek { time: self.ms, duration: self.len, device: DEVICE.into() });
        }
    }

    fn media_key(&mut self, name: &str) {
        if self.page != Page::Playing {
            return;
        }
        match name {
            "playpause" => self.pause(!self.paused),
            "play" => self.pause(false),
            "pause" => self.pause(true),
            "forward" => self.jump(30),
            "rewind" => self.jump(-30),
            "stop" => return self.stop(),
            "next" => {
                self.next();
                return;
            }
            _ => return,
        }
        self.come_out();
    }

    fn come_out(&mut self) {
        self.hide = now();
        self.show_buttons(true);
    }

    pub fn play_tabs(&self) -> Vec<&'static str> {
        let mut tabs = vec!["Info", "Sources"];
        if !self.film.parts.is_empty() {
            tabs.insert(1, "Episodes");
        }
        tabs
    }

    fn press_playing(&mut self, key: &str, again: bool) {
        self.hide = now();
        if self.out {
            self.press_sources(key);
            return;
        }
        if !self.pick.is_empty() {
            return self.press_pick(key);
        }
        if !self.shown {
            match key {
                "back" => return self.stop(),
                "left" | "right" => {
                    self.come_out();
                    self.jump(if key == "left" { -10 } else { 10 });
                }
                "ok" => {
                    // Let go at once: pause. Held: faster, as long as it's held.
                    self.holding = true;
                    after("hold", HOLD, |tv: &mut Self| {
                        if tv.holding && !tv.paused {
                            tv.speed(1.5);
                            tv.fast = true;
                        }
                    });
                }
                _ => {
                    self.at = if key == "down" { At::Tab(0) } else { At::Line };
                    self.come_out();
                }
            }
            return;
        }
        let signs = if self.has_next { 3 } else { 2 };
        let tabs = self.play_tabs();
        match (self.at, key) {
            (_, "back") if self.info => self.info = false,
            (_, "back") => self.show_buttons(false),
            (At::Line, "left" | "right") => {
                let by = if again { 30 } else { 10 };
                self.jump(if key == "left" { -by } else { by });
            }
            (At::Line, "ok") => self.pause(!self.paused),
            (At::Line, "up") => self.at = At::Sign(0),
            (At::Line, "down") => self.at = At::Tab(0),
            (At::Sign(place), "left") => self.at = At::Sign(place.saturating_sub(1)),
            (At::Sign(place), "right") => self.at = At::Sign((place + 1).min(signs - 1)),
            (At::Sign(_), "down") => self.at = At::Line,
            (At::Sign(0), "ok") => self.pick_words(),
            (At::Sign(1), "ok") => self.pick_sound(),
            (At::Sign(2), "ok") => {
                self.next();
            }
            (At::Tab(_), "up") => {
                self.info = false;
                self.at = At::Line;
            }
            (At::Tab(place), "left") => self.at = At::Tab(place.saturating_sub(1)),
            (At::Tab(place), "right") => self.at = At::Tab((place + 1).min(tabs.len() - 1)),
            (At::Tab(place), "ok") => match tabs[place] {
                "Info" => self.info = !self.info,
                "Sources" => self.open_sources(),
                _ => {
                    self.stop();
                    self.zone = Zone::Parts;
                }
            },
            _ => {}
        }
        if !matches!(self.at, At::Tab(0)) {
            self.info = false;
        }
    }

    fn speed(&mut self, to: f32) {
        self.ms = self.clock();
        self.when = now();
        self.speed = to;
        player::tell(Order::Speed { to });
    }

    fn let_go(&mut self) {
        if !std::mem::take(&mut self.holding) || self.page != Page::Playing {
            return;
        }
        cancel("hold");
        if std::mem::take(&mut self.fast) {
            self.speed(1.);
            } else {
            self.pause(!self.paused);
            self.at = At::Line;
            self.come_out();
        }
    }

    fn pick_words(&mut self) {
        let mut pick = vec![("Off".to_owned(), Pick::None)];
        let mut now = 0;
        for track in &self.text {
            if track.on && self.cues_from.is_empty() {
                now = pick.len();
            }
            let name = if track.label.is_empty() { language(&track.lang) } else { track.label.clone() };
            pick.push((name, Pick::Inner(track.id.clone())));
        }
        for (lang, from, link) in &self.outer {
            if *link == self.cues_from {
                now = pick.len();
            }
            pick.push((format!("{} · {}", language(lang), from), Pick::Outer(link.clone())));
        }
        self.show_pick("Subtitles", pick, now);
    }

    fn pick_sound(&mut self) {
        let now = self.audio.iter().position(|track| track.on).unwrap_or(0);
        let pick = self.audio.iter().map(|track| {
            let name = match (track.label.as_str(), language(&track.lang)) {
                ("", language) => language,
                (label, language) if label.contains(&language) => label.to_owned(),
                (label, language) => format!("{language} · {label}"),
            };
            (name, Pick::Audio(track.id.clone()))
        });
        let pick: Vec<_> = pick.collect();
        if pick.is_empty() {
            return self.say("This film has no sound to choose");
        }
        self.show_pick("Sound", pick, now);
    }

    fn show_pick(&mut self, title: &'static str, pick: Vec<(String, Pick)>, now: usize) {
        self.pick = pick;
        self.pick_at = now;
        self.pick_is = now;
        self.pick_title = title;
    }

    fn press_pick(&mut self, key: &str) {
        match key {
            "up" => self.pick_at = self.pick_at.saturating_sub(1),
            "down" => self.pick_at = (self.pick_at + 1).min(self.pick.len() - 1),
            "ok" => {
                let chosen = self.pick[self.pick_at].1.clone();
                match chosen {
                    Pick::Audio(id) => player::tell(Order::Audio { id }),
                    Pick::Outer(link) => {
                        self.chose_words = true;
                        self.load_words(link);
                    }
                    Pick::None | Pick::Inner(_) => {
                        self.chose_words = true;
                        self.cues.clear();
                        self.cues_from.clear();
                        let id = if let Pick::Inner(id) = chosen { id } else { String::new() };
                        player::tell(Order::Text { id });
                    }
                }
                self.pick.clear();
            }
            "back" | "left" => self.pick.clear(),
            _ => {}
        }
    }

    /// For trying it: where things are.
    pub fn where_now(&self) -> String {
        format!("{:?} {:?} {:?} side {:?} rows {} row {} sources {} (+{}) at {} of {}", self.page, self.zone, self.tab, self.side, self.lines.len(), self.row, self.sources.len(), self.loading, self.clock(), self.len)
    }
}

trait LastSeen {
    fn rposition_seen(self, seen: &impl Fn(&Video) -> bool) -> Option<usize>;
}

impl<'a, 'b: 'a, I: Iterator<Item = &'a &'b Video>> LastSeen for I {
    fn rposition_seen(self, seen: &impl Fn(&Video) -> bool) -> Option<usize> {
        self.enumerate().filter(|(_, video)| seen(video)).map(|(place, _)| place).last()
    }
}

/// Every row was asked for, and all that came back were errors.
fn no_answers() -> bool {
    core::read(|tv| {
        let mut asked = tv.board.catalogs.iter().flatten().filter_map(|page| page.content.as_ref()).peekable();
        asked.peek().is_some() && asked.all(|content| matches!(content, Loadable::Err(_)))
    })
    .unwrap_or(false)
}

fn searching() -> bool {
    core::read(|tv| tv.search.catalogs.iter().flatten().any(|page| matches!(page.content, Some(Loadable::Loading)))).unwrap_or(false)
}

pub fn share(part: u64, whole: u64) -> f32 {
    if whole == 0 { 0. } else { (part as f64 / whole as f64).clamp(0., 1.) as f32 }
}

pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub fn left(at: u64, len: u64) -> String {
    let minutes = len.saturating_sub(at).div_ceil(60_000);
    if minutes >= 60 { format!("{} h {} min left", minutes / 60, minutes % 60) } else { format!("{minutes} min left") }
}

/// Films with an IMDb number have a wide picture and a drawn title there, as Stremio's own pages use.
fn hub(id: &str, what: &str) -> String {
    let id = id.split(':').next().unwrap_or(id);
    if id.starts_with("tt") { format!("https://images.metahub.space/{what}/medium/{id}/img") } else { String::new() }
}

fn or(first: String, second: String) -> String {
    if first.is_empty() { second } else { first }
}

fn kind_name(kind: &str) -> String {
    match kind {
        "movie" => "Film".to_owned(),
        "series" => "Series".to_owned(),
        other => {
            let mut letters = other.chars();
            letters.next().map(|first| first.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
        }
    }
}

/// "S1, E4" from "tt123:1:4".
fn part_of(video: &str) -> Option<String> {
    let mut words = video.rsplit(':');
    let (episode, season) = (words.next()?.parse::<u32>().ok()?, words.next()?.parse::<u32>().ok()?);
    (season < 500).then(|| format!("S{season}, E{episode}"))
}

fn from_library(item: &LibraryItem) -> Item {
    let poster = item.poster.as_ref().map(ToString::to_string).unwrap_or_default();
    Item {
        kind: item.r#type.clone(),
        id: item.id.clone(),
        name: item.name.clone(),
        card: poster.clone(),
        other: poster.clone(),
        back: or(hub(&item.id, "background"), poster),
        logo: hub(&item.id, "logo"),
        line: kind_name(&item.r#type),
        progress: if item.state.time_offset > 0 { share(item.state.time_offset, item.state.duration) } else { 0. },
        ..Item::default()
    }
}

fn going_on(item: &LibraryItem) -> Item {
    let part = item.state.video_id.as_deref().filter(|_| item.r#type != "movie").and_then(part_of);
    let left = (item.state.duration > 0).then(|| left(item.state.time_offset, item.state.duration));
    let sub = part.into_iter().chain(left).collect::<Vec<_>>().join(" · ");
    let from = from_library(item);
    Item { card: from.back.clone(), line: sub.clone(), sub, goes_on: true, ..from }
}

fn of_library(item: &LibraryItem) -> MetaItemPreview {
    serde_json::from_value(serde_json::json!({
        "id": item.id, "type": item.r#type, "name": item.name, "poster": item.poster, "posterShape": item.poster_shape,
    }))
    .expect("made of the same things")
}

fn about(preview: &MetaItemPreview, first: Option<String>) -> String {
    let rating = preview.links.iter().find(|link| link.category == "imdb").map(|link| format!("★ {}", link.name));
    let genres: Vec<&str> = preview.links.iter().filter(|link| link.category == "Genres").take(2).map(|link| link.name.as_str()).collect();
    first
        .into_iter()
        .chain(Some(kind_name(&preview.r#type)))
        .chain((!genres.is_empty()).then(|| genres.join(", ")))
        .chain(preview.release_info.clone().filter(|word| !word.is_empty()))
        .chain(preview.runtime.clone().filter(|word| !word.is_empty()))
        .chain(rating)
        .collect::<Vec<_>>()
        .join("  ·  ")
}

fn from_preview(preview: &MetaItemPreview) -> Item {
    let poster = preview.poster.as_ref().map(ToString::to_string).unwrap_or_default();
    let link = |link: &Option<url::Url>| link.as_ref().map(ToString::to_string).unwrap_or_default();
    Item {
        kind: preview.r#type.clone(),
        id: preview.id.clone(),
        name: preview.name.clone(),
        back: or(or(link(&preview.background), hub(&preview.id, "background")), poster.clone()),
        logo: or(link(&preview.logo), hub(&preview.id, "logo")),
        other: poster.clone(),
        card: poster,
        line: about(preview, None),
        words: stream_badges::clean(preview.description.as_deref().unwrap_or_default()),
        ..Item::default()
    }
}

fn catalogs(from: &CatalogsWithExtra, addons: &[stremio_core::types::addon::Descriptor], kind: &str) -> Vec<(String, bool, Vec<Item>)> {
    let mut rows: Vec<(String, bool, Vec<Item>)> = Vec::new();
    for catalog in &from.catalogs {
        let Some(first) = catalog.first() else { continue };
        let path = &first.request.path;
        if !kind.is_empty() && path.r#type != kind {
            continue;
        }
        let mut had = HashSet::new();
        let items: Vec<Item> = catalog
            .iter()
            .filter_map(|page| match &page.content {
                Some(Loadable::Ready(items)) => Some(items),
                _ => None,
            })
            .flatten()
            .filter(|item| had.insert(item.id.as_str()))
            .take(40)
            .map(from_preview)
            .collect();
        if items.is_empty() {
            continue;
        }
        let name = addons
            .iter()
            .filter(|addon| addon.transport_url == first.request.base)
            .flat_map(|addon| &addon.manifest.catalogs)
            .find(|catalog| catalog.id == path.id && catalog.r#type == path.r#type)
            .and_then(|catalog| catalog.name.clone())
            .unwrap_or_else(|| kind_name(&path.id));
        let kinds = match path.r#type.as_str() {
            "movie" => "Films".to_owned(),
            other => kind_name(other),
        };
        let mut title = if name.to_lowercase().contains(&kinds.to_lowercase()) { name } else { format!("{name} {kinds}") };
        // (Two add-ons can have rows of the same name.)
        if rows.iter().any(|(other, ..)| *other == title) {
            let from = addons.iter().find(|addon| addon.transport_url == first.request.base).map(|addon| addon.manifest.name.as_str()).unwrap_or("2");
            title = format!("{title} · {from}");
        }
        rows.push((title, false, items));
    }
    rows
}

fn read_badges(stream: &Stream) -> stream_badges::Source {
    stream_badges::read(
        stream.name.as_deref().unwrap_or_default(),
        stream.description.as_deref().unwrap_or_default(),
        stream.behavior_hints.filename.as_deref().unwrap_or_default(),
        stream.behavior_hints.video_size,
    )
}

fn words_of(stream: &Stream) -> String {
    stream_badges::clean(stream.name.as_deref().unwrap_or_default()).replace('\n', " ").trim().to_owned()
}

impl Src {
    /// What is written small under it.
    pub fn facts(&self) -> String {
        if self.badges.plain {
            return stream_badges::clean(self.stream.description.as_deref().unwrap_or_default()).replace('\n', " ");
        }
        let from = if self.badges.from.is_empty() { &self.from } else { &self.badges.from };
        let mut facts = self.badges.facts.clone();
        if !facts.contains(from) {
            facts.push(from.clone());
        }
        facts.join("  ·  ")
    }
}

impl Film {
    fn count_season(&mut self) {
        let season = self.seasons.get(self.season).copied().unwrap_or(1);
        self.in_season = self.parts.iter().enumerate().filter(|(_, part)| part.season == season).map(|(place, _)| place).collect();
    }

    /// Where in this season the one is that Play plays.
    fn play_part(&self) -> usize {
        self.in_season.iter().position(|place| self.parts[*place].id == self.video).unwrap_or(0)
    }
}

/// The two letters of a language, whichever way it is written.
fn short(code: &str) -> &str {
    let code = code.split(['-', '_']).next().unwrap_or(code);
    match code {
        "eng" => "en",
        "dan" => "da",
        "jpn" => "ja",
        "swe" => "sv",
        "nor" | "nob" | "nno" | "nb" | "nn" => "no",
        "ger" | "deu" => "de",
        "fre" | "fra" => "fr",
        "spa" | "spl" | "spn" => "es",
        "ita" => "it",
        "por" | "pob" | "pb" => "pt",
        "dut" | "nld" => "nl",
        "fin" => "fi",
        "pol" => "pl",
        "rus" => "ru",
        "ukr" => "uk",
        "kor" => "ko",
        "chi" | "zho" | "zht" | "ze" => "zh",
        "ara" => "ar",
        "tur" => "tr",
        "gre" | "ell" => "el",
        "heb" => "he",
        "hin" => "hi",
        "cze" | "ces" => "cs",
        "hun" => "hu",
        "rum" | "ron" => "ro",
        "ice" | "isl" => "is",
        other => other,
    }
}

fn language(code: &str) -> String {
    match short(code) {
        "" | "und" | "un" | "zxx" => "Unknown",
        "en" => "English",
        "da" => "Danish",
        "ja" => "Japanese",
        "sv" => "Swedish",
        "no" => "Norwegian",
        "de" => "German",
        "fr" => "French",
        "es" => "Spanish",
        "it" => "Italian",
        "pt" => "Portuguese",
        "nl" => "Dutch",
        "fi" => "Finnish",
        "pl" => "Polish",
        "ru" => "Russian",
        "uk" => "Ukrainian",
        "ko" => "Korean",
        "zh" => "Chinese",
        "ar" => "Arabic",
        "tr" => "Turkish",
        "el" => "Greek",
        "he" => "Hebrew",
        "hi" => "Hindi",
        "cs" => "Czech",
        "hu" => "Hungarian",
        "ro" => "Romanian",
        "is" => "Icelandic",
        other => return kind_name(other),
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_things() {
        assert_eq!(part_of("tt123:1:4").as_deref(), Some("S1, E4"));
        assert_eq!(part_of("tt123"), None);
        assert_eq!(clock(3_723_000), "1:02:03");
        assert_eq!(clock(63_000), "1:03");
        assert_eq!(left(0, 4_320_000), "1 h 12 min left");
        assert_eq!(short("dan"), short("da-DK"));
        assert_eq!(language("jpn"), "Japanese");
        assert_eq!(language(""), "Unknown");
        assert_eq!(hub("kitsu:12", "logo"), "");
    }
}
