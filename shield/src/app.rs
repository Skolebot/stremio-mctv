//! What is on the screen and what the remote does with it. The look (`ui/tv.slint`) only shows.

use crate::{
    Card, Hero, Row, Source, TvWindow,
    core::{self, TvField},
    env,
    pictures::{self, Size},
    player::{self, Order, Said, Track},
    stream_badges, subs,
};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};
use stremio_core::{
    constants::*,
    models::{
        catalogs_with_extra::CatalogsWithExtra,
        common::Loadable,
        player::Selected,
    },
    runtime::msg::{Action, ActionLoad, ActionPlayer},
    types::{
        addon::{ResourcePath, ResourceRequest},
        library::LibraryItem,
        resource::{MetaItem, MetaItemPreview, Stream, StreamSource, Video},
    },
};

const HERO_Y: f32 = 406.;
const ROW_AT: f32 = 170.;
const HIDE_AFTER: Duration = Duration::from_secs(4);
const HOLD: Duration = Duration::from_millis(480);
const LETTERS: &str = "abcdefghijklmnopqrstuvwxyzæøå";
const DEVICE: &str = "shield";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Page {
    SignIn,
    Rows,
    Film,
    Playing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Zone {
    Bar,
    Buttons,
    Rows,
    Letters,
    Settings,
    Seasons,
    Parts,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Item {
    kind: String,
    id: String,
    name: String,
    card: String,
    /// When there is no such picture.
    other: String,
    back: String,
    logo: String,
    line: String,
    words: String,
    sub: String,
    progress: f32,
    /// Being watched: choosing it goes on at once.
    goes_on: bool,
}

struct Line {
    title: String,
    wide: bool,
    items: Vec<Item>,
    cards: Rc<VecModel<Card>>,
    col: usize,
    y: f32,
}

struct Part {
    id: String,
    season: u32,
    episode: u32,
    title: String,
}

#[derive(Default)]
struct Film {
    kind: String,
    id: String,
    name: String,
    back: String,
    logo: String,
    preview: Option<MetaItemPreview>,
    base: Option<ResourceRequest>,
    kept: bool,
    parts: Vec<Part>,
    seasons: Vec<u32>,
    season: usize,
    in_season: Vec<usize>,
    cards: Rc<VecModel<Card>>,
    pictures: Vec<String>,
    /// What Play plays, and from where.
    video: String,
    at: u64,
    /// The person chose a season: it stays.
    chose: bool,
    answered: bool,
}

struct Src {
    stream: Stream,
    request: ResourceRequest,
    url: String,
    badges: stream_badges::Source,
    from: String,
    /// It would play, as far as one can tell before.
    good: bool,
}

#[derive(Clone)]
enum Pick {
    None,
    Inner(String),
    Outer(String),
    Audio(String),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
struct Settings {
    glass: bool,
    best: bool,
    subs: String,
    audio: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { glass: true, best: true, subs: String::new(), audio: String::new() }
    }
}

pub struct App {
    ui: slint::Weak<TvWindow>,
    page: Page,
    zone: Zone,
    tab: usize,
    button: usize,
    lines: Vec<Line>,
    row: usize,
    slides: Rc<VecModel<f32>>,
    rows: Rc<VecModel<Row>>,
    hero: Item,
    behind: String,
    behind_wanted: String,
    behind_second: bool,
    settle: Timer,
    asked_rows: usize,
    asking_again: bool,
    addons: Vec<String>,
    words: String,
    letter: usize,
    search_later: Timer,
    set_at: usize,
    set: Settings,
    linking: Timer,
    was_signed_in: bool,

    film: Film,
    sources: Vec<Src>,
    sources_for: String,
    loading: usize,
    out: bool,
    source: usize,
    /// Play as soon as there is something to play.
    auto: Option<Instant>,
    auto_timer: Timer,
    tried: HashSet<String>,
    playing: Option<usize>,
    last_group: Option<(String, String)>,

    paused: bool,
    waiting: bool,
    shown: bool,
    at: usize,
    ms: u64,
    len: u64,
    when: Instant,
    told: Instant,
    speed: f32,
    fast: bool,
    hold: Timer,
    holding: bool,
    tick: Timer,
    hide: Instant,
    audio: Vec<Track>,
    text: Vec<Track>,
    outer: Vec<(String, String, String)>,
    cues: Vec<subs::Cue>,
    cues_from: String,
    chose_words: bool,
    pick: Vec<(String, Pick)>,
    pick_at: usize,
    note: Timer,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with<T>(work: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|app| app.try_borrow_mut().ok()?.as_mut().map(work))
}

/// From any thread, on the screen's.
pub fn later(work: impl FnOnce(&mut App) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        with(work);
    });
}

pub fn begin(ui: &TvWindow) {
    let file = env::home().join("settings.json");
    let set = std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    let now = Instant::now();
    let app = App {
        ui: ui.as_weak(),
        page: Page::Rows,
        zone: Zone::Bar,
        tab: 0,
        button: 0,
        lines: vec![],
        row: 0,
        slides: Default::default(),
        rows: Default::default(),
        hero: Item::default(),
        behind: String::new(),
        behind_wanted: String::new(),
        behind_second: false,
        settle: Timer::default(),
        asked_rows: 0,
        asking_again: false,
        addons: vec![],
        words: String::new(),
        letter: 0,
        search_later: Timer::default(),
        set_at: 0,
        set,
        linking: Timer::default(),
        was_signed_in: false,
        film: Film::default(),
        sources: vec![],
        sources_for: String::new(),
        loading: 0,
        out: false,
        source: 0,
        auto: None,
        auto_timer: Timer::default(),
        tried: HashSet::new(),
        playing: None,
        last_group: None,
        paused: false,
        waiting: false,
        shown: false,
        at: 1,
        ms: 0,
        len: 0,
        when: now,
        told: now,
        speed: 1.,
        fast: false,
        hold: Timer::default(),
        holding: false,
        tick: Timer::default(),
        hide: now,
        audio: vec![],
        text: vec![],
        outer: vec![],
        cues: vec![],
        cues_from: String::new(),
        chose_words: false,
        pick: vec![],
        pick_at: 0,
        note: Timer::default(),
    };
    ui.set_rows(ModelRc::from(app.rows.clone()));
    ui.set_slides(ModelRc::from(app.slides.clone()));
    let mut letters: Vec<SharedString> = LETTERS.chars().map(|c| c.to_string().into()).collect();
    letters.extend(["Space".into(), "Delete".into()]);
    ui.set_letters(model(letters));
    ui.set_busy(true);
    ui.on_key(|text, again| with(|app| app.key(&text, again)).unwrap_or(false));
    ui.on_key_up(|text| {
        with(|app| app.key_up(&text));
    });
    APP.set(Some(app));
}

/// The core is there: show what it has.
pub fn ready() {
    with(|app| {
        app.was_signed_in = core::signed_in();
        app.addons = addons();
        core::load_home();
        if app.was_signed_in {
            app.fill();
            app.zone = Zone::Buttons;
            app.show();
        } else {
            app.sign_in();
        }
    });
}

pub fn changed(fields: Vec<TvField>) {
    later(move |app| app.changed(&fields));
}

pub fn said(words: &str) {
    match serde_json::from_str::<Said>(words) {
        Ok(said) => later(move |app| app.heard(said)),
        Err(error) => tracing::warn!(%error, "the player said something odd"),
    }
}

/// A small copy of the film's picture.
pub fn frame(picture: slint::SharedPixelBuffer<slint::Rgba8Pixel>) {
    later(move |app| {
        if app.page == Page::Playing {
            app.ui().set_film(Image::from_rgba8(picture));
        }
    });
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::from(Rc::new(VecModel::from(items)))
}

fn addons() -> Vec<String> {
    core::read(|tv| tv.ctx.profile.addons.iter().map(|addon| addon.transport_url.to_string()).collect()).unwrap_or_default()
}

impl App {
    fn ui(&self) -> TvWindow {
        self.ui.upgrade().expect("the window lives as long as the app")
    }

    fn say(&mut self, words: &str) {
        self.ui().set_note(words.into());
        let ui = self.ui.clone();
        self.note.start(TimerMode::SingleShot, Duration::from_millis(3500), move || {
            if let Some(ui) = ui.upgrade() {
                ui.set_note("".into());
            }
        });
    }

    fn save(&self) {
        if let Ok(bytes) = serde_json::to_vec(&self.set) {
            let _ = env::write_whole(&env::home().join("settings.json"), &bytes);
        }
    }

    // ------------------------------------------------------------ news from the core

    fn changed(&mut self, fields: &[TvField]) {
        if fields.contains(&TvField::Ctx) {
            let signed_in = core::signed_in();
            let addons = addons();
            if addons != self.addons || signed_in != self.was_signed_in {
                self.addons = addons;
                self.asked_rows = 0;
                core::load_home();
            }
            if signed_in && !self.was_signed_in && self.page == Page::SignIn {
                self.linking.stop();
                self.page = Page::Rows;
                self.zone = Zone::Buttons;
                self.fill();
                self.show();
                self.say("You're signed in");
            }
            self.was_signed_in = signed_in;
        }
        if fields.contains(&TvField::Link) && self.page == Page::SignIn {
            self.link();
        }
        if fields.contains(&TvField::Film) && (self.page == Page::Film || self.auto.is_some()) {
            self.fill_film();
        }
        if fields.contains(&TvField::Player) && self.page == Page::Playing {
            self.fill_player();
        }
        let rows = [TvField::Board, TvField::GoingOn, TvField::Search, TvField::Library, TvField::Ctx];
        if self.page != Page::Playing && fields.iter().any(|field| rows.contains(field)) {
            self.fill();
            self.show();
        }
    }

    // ------------------------------------------------------------ signing in

    fn sign_in(&mut self) {
        self.page = Page::SignIn;
        core::ask_code();
        self.linking.start(TimerMode::Repeated, Duration::from_secs(3), || {
            // (No code yet, for want of internet: ask again.)
            match core::read(|tv| matches!(tv.link.code, Some(Loadable::Err(_)))) {
                Some(true) => core::ask_code(),
                _ => core::ask_if_linked(),
            }
        });
        self.show();
    }

    fn link(&mut self) {
        let Some((code, data)) = core::read(|tv| (tv.link.code.clone(), tv.link.data.clone())) else { return };
        let ui = self.ui();
        match code {
            Some(Loadable::Ready(code)) => {
                if ui.get_code() != code.code.as_str() {
                    if let Ok(square) = qrcode::QrCode::new(code.link.as_bytes()) {
                        let wide = square.width() as u32;
                        let mut picture = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(wide, wide);
                        for (pixel, dot) in picture.make_mut_slice().iter_mut().zip(square.to_colors()) {
                            let shade = if dot == qrcode::Color::Dark { 0 } else { 255 };
                            *pixel = slint::Rgba8Pixel::new(shade, shade, shade, 255);
                        }
                        ui.set_square(Image::from_rgba8(picture));
                        ui.set_has_square(true);
                    }
                    ui.set_code(code.code.into());
                }
            }
            Some(Loadable::Err(_)) => {
                self.say("Stremio doesn't answer. Is the TV on the internet?");
            }
            _ => ui.set_code("".into()),
        }
        if let Some(Loadable::Ready(key)) = data {
            self.linking.stop();
            core::sign_in(key.auth_key);
        }
    }

    // ------------------------------------------------------------ rows

    /// The rows of this page, from what the core has now. Cards that stay keep their pictures.
    fn fill(&mut self) {
        let wanted: Vec<(String, bool, Vec<Item>)> = core::read(|tv| match self.tab {
            0..=2 => {
                let kind = ["", "movie", "series"][self.tab];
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
            3 => {
                let mut items: Vec<&LibraryItem> = tv.ctx.library.items.values().filter(|item| !item.removed && !item.temp).collect();
                items.sort_by_key(|item| std::cmp::Reverse(item.state.last_watched.unwrap_or(item.mtime)));
                let mut rows = Vec::new();
                for (title, kind) in [("Films", "movie"), ("Series", "series"), ("Other", "")] {
                    let of: Vec<Item> = items
                        .iter()
                        .filter(|item| if kind.is_empty() { item.r#type != "movie" && item.r#type != "series" } else { item.r#type == kind })
                        .take(120)
                        .map(|item| from_library(item))
                        .collect();
                    if !of.is_empty() {
                        rows.push((title.to_owned(), false, of));
                    }
                }
                rows
            }
            4 if self.words.chars().count() > 1 => catalogs(&tv.search, &tv.ctx.profile.addons, ""),
            _ => vec![],
        })
        .unwrap_or_default();

        let before = self.lines.get(self.row).map(|line| line.title.clone());
        let mut old: Vec<Line> = std::mem::take(&mut self.lines);
        let mut y = match self.tab {
            0..=2 => HERO_Y,
            3 => 92.,
            _ => 208.,
        };
        for (title, wide, items) in wanted {
            let place = old.iter().position(|line| line.title == title && line.wide == wide);
            let mut line = match place {
                Some(place) => old.remove(place),
                None => Line { title, wide, items: vec![], cards: Default::default(), col: 0, y: 0. },
            };
            if line.items != items {
                // (The one looked at stays the one looked at, wherever it went.)
                let on = line.items.get(line.col).map(|item| item.id.clone());
                line.col = on
                    .and_then(|id| items.iter().position(|item| item.id == id))
                    .unwrap_or(line.col)
                    .min(items.len().saturating_sub(1));
                let cards: Vec<Card> = items
                    .iter()
                    .map(|item| {
                        let picture = line.cards.iter().zip(&line.items).find(|(_, had)| had.card == item.card).map(|(card, _)| card);
                        Card {
                            title: item.name.as_str().into(),
                            sub: item.sub.as_str().into(),
                            here: picture.as_ref().is_some_and(|card| card.here),
                            picture: picture.map(|card| card.picture).unwrap_or_default(),
                            progress: item.progress,
                            seen: false,
                        }
                    })
                    .collect();
                line.cards.set_vec(cards);
                line.items = items;
            }
            line.y = y;
            y += if line.wide { 202. } else { 262. };
            self.lines.push(line);
        }
        if self.zone == Zone::Rows {
            self.row = before
                .and_then(|title| self.lines.iter().position(|line| line.title == title))
                .unwrap_or(self.row)
                .min(self.lines.len().saturating_sub(1));
            if self.lines.is_empty() {
                self.zone = if self.tab == 4 { Zone::Letters } else { Zone::Bar };
            }
        } else {
            self.row = 0;
        }
        self.rows.set_vec(
            self.lines
                .iter()
                .map(|line| Row {
                    title: line.title.as_str().into(),
                    y: line.y,
                    wide: line.wide,
                    cards: ModelRc::from(line.cards.clone()),
                })
                .collect::<Vec<_>>(),
        );
        self.slides.set_vec(self.lines.iter().map(slide).collect::<Vec<_>>());
        if self.zone != Zone::Rows && let Some(first) = self.lines.first().and_then(|line| line.items.get(line.col)) {
            self.hero = first.clone();
        }
        let waiting = match self.tab {
            0..=2 => self.lines.len() < 2,
            4 => self.words.chars().count() > 1 && self.lines.is_empty() && searching(),
            _ => false,
        };
        let cut_off = waiting && self.tab < 3 && no_answers();
        if cut_off && !self.asking_again {
            self.asking_again = true;
            Timer::single_shot(Duration::from_secs(6), || {
                with(|app| app.asking_again = false);
                core::load_home();
            });
        }
        let empty = match self.tab {
            0..=2 if cut_off && self.lines.is_empty() => "Nothing answers. Is the TV on the internet? It keeps trying.",
            3 if self.lines.is_empty() => "Your library is empty. Films and series you add with + come here.",
            4 if self.words.chars().count() > 1 && self.lines.is_empty() && !waiting => "Nothing was found.",
            _ => "",
        };
        let ui = self.ui();
        ui.set_busy(waiting && !cut_off && self.page == Page::Rows || self.page == Page::Film && !self.film.answered);
        ui.set_empty(empty.into());
        self.ask_pictures();
        // The rest of the rows, once the first ones are there.
        if self.tab < 3 && self.lines.len() >= 3 && self.asked_rows == 0 {
            self.asked_rows = 60;
            Timer::single_shot(Duration::from_millis(900), || core::load_rows(TvField::Board, 60));
        }
    }

    /// The pictures of the rows in sight, and a little around them.
    fn ask_pictures(&mut self) {
        let first = if self.zone == Zone::Rows { self.row.saturating_sub(1) } else { 0 };
        for line in self.lines.iter().skip(first).take(4) {
            let many = if line.wide { 7 } else { 10 };
            let from = line.col.saturating_sub(5);
            for place in from..(line.col + many).min(line.items.len()) {
                let Some(mut card) = line.cards.row_data(place) else { continue };
                if card.here {
                    continue;
                }
                let size = if line.wide { Size::Wide } else { Size::Poster };
                let item = &line.items[place];
                let link = if pictures::missing(&item.card) { &item.other } else { &item.card };
                if let Some(picture) = pictures::get(link, size, came) {
                    card.picture = picture;
                    card.here = true;
                    line.cards.set_row_data(place, card);
                }
            }
        }
    }

    fn picture_came(&mut self, link: &str) {
        self.ask_pictures();
        for (place, picture) in self.film.pictures.iter().enumerate() {
            if picture == link && let Some(mut card) = self.film.cards.row_data(place)
                && let Some(picture) = pictures::get(link, Size::Wide, came)
            {
                card.picture = picture;
                card.here = true;
                self.film.cards.set_row_data(place, card);
            }
        }
        if link == self.behind_wanted {
            self.show_behind();
        }
        if link == self.hero.logo || link == self.film.logo {
            self.show_hero();
        }
    }

    /// The big picture follows, a moment after the remote rests.
    fn want_behind(&mut self, link: &str) {
        if self.behind_wanted == link || link.is_empty() {
            return;
        }
        link.clone_into(&mut self.behind_wanted);
        self.settle.start(TimerMode::SingleShot, Duration::from_millis(220), || {
            with(App::show_behind);
        });
    }

    fn show_behind(&mut self) {
        if pictures::missing(&self.behind_wanted) && self.behind_wanted == self.hero.back {
            self.behind_wanted = self.hero.other.clone();
        }
        if self.behind == self.behind_wanted {
            return;
        }
        if let Some(picture) = pictures::get(&self.behind_wanted, Size::Full, came) {
            self.behind = self.behind_wanted.clone();
            self.behind_second = !self.behind_second;
            let ui = self.ui();
            if self.behind_second { ui.set_behind_b(picture) } else { ui.set_behind_a(picture) }
            ui.set_behind_second(self.behind_second);
        }
    }

    fn show_hero(&mut self) {
        let ui = self.ui();
        let (title, logo, line, words) = if self.page == Page::Film {
            let hero = ui.get_hero();
            (self.film.name.clone(), self.film.logo.clone(), hero.line.to_string(), hero.words.to_string())
        } else {
            (self.hero.name.clone(), self.hero.logo.clone(), self.hero.line.clone(), self.hero.words.clone())
        };
        self.put_hero(&title, &logo, &line, &words);
    }

    fn put_hero(&self, title: &str, logo: &str, line: &str, words: &str) {
        let logo = pictures::get(logo, Size::Logo, came);
        self.ui().set_hero(Hero {
            title: title.into(),
            has_logo: logo.is_some(),
            logo: logo.unwrap_or_default(),
            line: line.into(),
            words: words.into(),
        });
    }

    /// Everything that depends on where the remote is.
    fn show(&mut self) {
        let ui = self.ui();
        let row = if self.zone == Zone::Rows && self.page == Page::Rows { self.row as i32 } else { -1 };
        let hero = self.zone != Zone::Rows;
        ui.set_page(self.page as i32);
        ui.set_tab(self.tab as i32);
        ui.set_bar_chosen(self.zone == Zone::Bar);
        ui.set_button(if self.zone == Zone::Buttons && !self.out { self.button as i32 } else { -1 });
        ui.set_letter(if self.zone == Zone::Letters { self.letter as i32 } else { -1 });
        ui.set_set_at(if self.zone == Zone::Settings { self.set_at as i32 } else { -1 });
        ui.set_season_at(if self.zone == Zone::Seasons { self.film.season as i32 } else { -1 });
        ui.set_sources_out(self.out);
        match self.page {
            Page::Rows => {
                if let Some(line) = self.lines.get(self.row).filter(|_| self.zone == Zone::Rows) {
                    if let Some(item) = line.items.get(line.col) {
                        self.hero = item.clone();
                    }
                    ui.set_col_at(line.col as i32);
                    ui.set_scroll((line.y - if self.tab == 4 { 208. } else if self.tab == 3 { 92. } else { ROW_AT }).max(0.));
                    self.slides.set_row_data(self.row, slide(line));
                } else {
                    ui.set_scroll(0.);
                }
                ui.set_row_at(row);
                ui.set_row_near(if row < 0 { 0 } else { row });
                ui.set_hero_shown(if hero && self.tab < 3 { 1. } else { 0. });
                let back = self.hero.back.clone();
                self.want_behind(&back);
                if self.tab < 3 {
                    let label = if self.hero.goes_on { "Resume" } else { "Play" };
                    let kept = self.is_kept(&self.hero.id);
                    let mut buttons: Vec<SharedString> = vec![];
                    if !self.hero.id.is_empty() {
                        buttons = vec![label.into(), if kept { "tick" } else { "plus" }.into(), "list".into()];
                    }
                    ui.set_buttons(model(buttons));
                }
                if self.tab == 5 {
                    self.show_settings();
                }
                self.show_hero();
                self.ask_pictures();
            }
            Page::Film => {
                let film = &self.film;
                let parts = self.zone == Zone::Parts;
                ui.set_part_at(if parts { ui.get_part_at().max(0) } else { -1 });
                ui.set_film_scroll(if matches!(self.zone, Zone::Parts | Zone::Seasons) { 160. } else { 0. });
                ui.set_season(film.season as i32);
            }
            _ => {}
        }
    }

    fn is_kept(&self, id: &str) -> bool {
        core::read(|tv| tv.ctx.library.items.get(id).is_some_and(|item| !item.removed && !item.temp)).unwrap_or(false)
    }

    fn show_settings(&self) {
        let ui = self.ui();
        let account = core::read(|tv| tv.ctx.profile.auth.is_some()).unwrap_or(false);
        let names = ["Play the best source by itself", "Real glass over films", "Subtitles", "Sound", if account { "Sign out" } else { "Sign in" }];
        let on = |on| if on { "On" } else { "Off" };
        let values = [
            on(self.set.best).to_owned(),
            on(self.set.glass).to_owned(),
            match self.words_language().as_str() {
                "" => "Off".to_owned(),
                code => language(code),
            },
            if self.set.audio.is_empty() { "The film's own".to_owned() } else { language(&self.set.audio) },
            String::new(),
        ];
        ui.set_set_names(model(names.iter().map(|name| (*name).into()).collect()));
        ui.set_set_values(model(values.iter().map(|value| value.as_str().into()).collect()));
        ui.set_set_foot(format!("Stremio TV for Android TV {} · not made by Stremio", env!("CARGO_PKG_VERSION")).as_str().into());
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

    fn key(&mut self, text: &str, again: bool) -> bool {
        use slint::platform::Key;
        let is = |key: Key| text == SharedString::from(key).as_str();
        let key = if is(Key::UpArrow) {
            "up"
        } else if is(Key::DownArrow) {
            "down"
        } else if is(Key::LeftArrow) {
            "left"
        } else if is(Key::RightArrow) {
            "right"
        } else if is(Key::Return) {
            "ok"
        } else if is(Key::Back) || is(Key::Escape) {
            "back"
        } else {
            // A keyboard types where there is something to look for.
            if self.page == Page::Rows && self.tab == 4 {
                if is(Key::Backspace) {
                    self.words.pop();
                } else if let Some(c) = text.chars().next().filter(|c| c.is_alphanumeric() || *c == ' ') {
                    self.words.push(c);
                } else {
                    return false;
                }
                self.look();
                return true;
            }
            return false;
        };
        self.press(key, again);
        true
    }

    fn key_up(&mut self, text: &str) {
        if text == SharedString::from(slint::platform::Key::Return).as_str() {
            self.let_go();
        }
    }

    pub fn press(&mut self, key: &str, again: bool) {
        // (Held down, only moving goes on.)
        if again && matches!(key, "ok" | "back") {
            return;
        }
        match self.page {
            Page::SignIn => {
                if matches!(key, "ok" | "back") {
                    self.linking.stop();
                    self.page = Page::Rows;
                    self.zone = Zone::Buttons;
                    self.fill();
                }
            }
            Page::Rows => self.press_rows(key),
            Page::Film if self.out => self.press_sources(key),
            Page::Film => self.press_film(key),
            Page::Playing => return self.press_playing(key, again),
        }
        if self.page != Page::Playing {
            self.show();
        }
    }

    fn press_rows(&mut self, key: &str) {
        match (self.zone, key) {
            (Zone::Bar, "left" | "right") => {
                let to = if key == "left" { self.tab.saturating_sub(1) } else { (self.tab + 1).min(5) };
                if to != self.tab {
                    self.tab = to;
                    self.row = 0;
                    self.button = 0;
                    self.lines.clear();
                    self.fill();
                }
            }
            (Zone::Bar, "down" | "ok") => {
                self.zone = match self.tab {
                    0..=2 if !self.hero.id.is_empty() => Zone::Buttons,
                    4 => Zone::Letters,
                    5 => Zone::Settings,
                    _ if !self.lines.is_empty() => Zone::Rows,
                    _ => Zone::Bar,
                };
            }
            (Zone::Bar, "back") => {
                if self.tab == 0 {
                    player::tell(Order::Leave);
                } else {
                    self.tab = 0;
                    self.lines.clear();
                    self.fill();
                }
            }
            (Zone::Buttons, "left") => self.button = self.button.saturating_sub(1),
            (Zone::Buttons, "right") => self.button = (self.button + 1).min(2),
            (Zone::Buttons, "ok") => {
                let item = self.hero.clone();
                match self.button {
                    0 => self.open(&item, true),
                    1 => self.keep(&item),
                    _ => self.open(&item, false),
                }
            }
            (Zone::Buttons | Zone::Letters, "down") => {
                if !self.lines.is_empty() {
                    self.zone = Zone::Rows;
                    self.row = 0;
                }
            }
            (Zone::Rows, "left" | "right") => {
                if let Some(line) = self.lines.get_mut(self.row) {
                    line.col = if key == "left" { line.col.saturating_sub(1) } else { (line.col + 1).min(line.items.len().saturating_sub(1)) };
                }
            }
            (Zone::Rows, "down") => self.row = (self.row + 1).min(self.lines.len().saturating_sub(1)),
            (Zone::Rows, "up") if self.row > 0 => self.row -= 1,
            (Zone::Rows, "up" | "back") => {
                self.zone = match self.tab {
                    0..=2 => Zone::Buttons,
                    4 => Zone::Letters,
                    _ => Zone::Bar,
                };
                if self.tab < 3 && key == "back" {
                    self.zone = Zone::Bar;
                }
                self.button = 0;
                self.row = 0;
            }
            (Zone::Rows, "ok") => {
                if let Some(item) = self.lines.get(self.row).and_then(|line| line.items.get(line.col)).cloned() {
                    let on = item.goes_on && self.set.best;
                    self.open(&item, on);
                }
            }
            (Zone::Letters, "left") => self.letter = self.letter.saturating_sub(1),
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
            (Zone::Settings, "down") => self.set_at = (self.set_at + 1).min(4),
            (Zone::Settings, "up") if self.set_at > 0 => self.set_at -= 1,
            (Zone::Settings, "ok" | "right" | "left") => self.change_setting(key),
            (_, "up" | "back") => self.zone = Zone::Bar,
            _ => {}
        }
    }

    fn change_setting(&mut self, key: &str) {
        const SPOKEN: [&str; 9] = ["", "eng", "dan", "jpn", "swe", "nor", "ger", "fre", "spa"];
        let step = |now: &str| {
            let place = SPOKEN.iter().position(|code| *code == now).unwrap_or(0);
            let many = SPOKEN.len();
            SPOKEN[if key == "left" { place + many - 1 } else { place + 1 } % many]
        };
        match self.set_at {
            0 => self.set.best = !self.set.best,
            1 => self.set.glass = !self.set.glass,
            2 => {
                let to = step(&self.words_language());
                self.set.subs = if to.is_empty() { "off" } else { to }.to_owned();
            }
            3 => self.set.audio = step(&self.set.audio).to_owned(),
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
        let words = self.words.trim().to_owned();
        self.ui().set_looked_for(self.words.as_str().into());
        self.search_later.start(TimerMode::SingleShot, Duration::from_millis(450), move || {
            if words.chars().count() > 1 {
                core::search(&words);
            }
            with(|app| {
                app.fill();
                app.show();
            });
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
            logo: item.logo.clone(),
            ..Film::default()
        };
        self.page = Page::Film;
        self.zone = Zone::Buttons;
        self.button = 0;
        self.out = false;
        self.sources.clear();
        self.sources_for.clear();
        self.tried.clear();
        self.auto = play.then(Instant::now);
        let ui = self.ui();
        ui.set_parts(ModelRc::from(self.film.cards.clone()));
        ui.set_seasons(model(vec![]));
        ui.set_part_slide(0.);
        ui.set_busy(true);
        ui.set_buttons(model(vec![if play { "One moment…" } else { "Play" }.into(), "Sources".into(), "plus".into()]));
        self.put_hero(&item.name, &item.logo, &item.line, &item.words);
        self.want_behind(&item.back);
        core::load_film(&item.kind, &item.id, None);
        if play {
            self.wait_to_play();
        }
        self.show();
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
            self.ui().set_busy(false);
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
        self.show();
    }

    fn fill_meta(&mut self, meta: &MetaItem, item: Option<&LibraryItem>, seen: impl Fn(&Video) -> bool) {
        let preview = &meta.preview;
        let first = !self.film.answered;
        self.film.answered = true;
        self.film.name = preview.name.clone();
        if let Some(back) = &preview.background {
            self.film.back = back.to_string();
        }
        if let Some(logo) = &preview.logo {
            self.film.logo = logo.to_string();
        }
        self.film.preview = Some(preview.clone());
        self.film.kept = self.is_kept(&preview.id);
        let state = item.map(|item| &item.state);
        let (going, at) = state
            .and_then(|state| Some((state.video_id.clone()?, state.time_offset)))
            .unwrap_or_default();

        let series = meta.videos.iter().any(|video| video.series_info.is_some());
        let mut label = "Play".to_owned();
        if series {
            let mut parts: Vec<&Video> = meta.videos.iter().filter(|video| video.series_info.is_some()).collect();
            parts.sort_by_key(|video| video.series_info.as_ref().map(|info| (info.season, info.episode)));
            let mut seasons: Vec<u32> = parts.iter().filter_map(|video| Some(video.series_info.as_ref()?.season)).collect();
            seasons.dedup();
            // (Specials last.)
            seasons.sort_by_key(|season| if *season == 0 { u32::MAX } else { *season });
            let now = chrono::Utc::now();
            let out = |video: &&&Video| video.released.is_none_or(|day| day <= now);
            let story = || parts.iter().filter(|video| video.series_info.as_ref().is_some_and(|info| info.season > 0)).filter(out);
            let next = parts
                .iter()
                .find(|video| video.id == going && at > 0)
                .or_else(|| {
                    let last = story().rposition_seen(&seen);
                    last.map_or_else(|| story().next(), |last| story().nth(last + 1).or_else(|| story().last()))
                })
                .or(parts.first());
            if let Some(next) = next {
                let info = next.series_info.as_ref().map(|info| (info.season, info.episode)).unwrap_or_default();
                let resumes = next.id == going && at > 0;
                self.film.video = next.id.clone();
                self.film.at = if resumes { at } else { 0 };
                label = format!("{} S{} E{}", if resumes { "Resume" } else { "Play" }, info.0, info.1);
                if !self.film.chose {
                    self.film.season = seasons.iter().position(|season| *season == info.0).unwrap_or(0);
                }
            }
            self.film.parts = parts
                .iter()
                .map(|video| {
                    let info = video.series_info.as_ref().map(|info| (info.season, info.episode)).unwrap_or_default();
                    Part { id: video.id.clone(), season: info.0, episode: info.1, title: video.title.clone() }
                })
                .collect();
            self.film.seasons = seasons;
            let names = self.film.seasons.iter().map(|season| if *season == 0 { "Specials".into() } else { format!("Season {season}").as_str().into() });
            self.ui().set_seasons(model(names.collect()));
            let season = self.film.seasons.get(self.film.season).copied().unwrap_or(1);
            let mut cards = Vec::new();
            let mut links = Vec::new();
            self.film.in_season.clear();
            for (place, video) in parts.iter().enumerate() {
                let Some(info) = video.series_info.as_ref().filter(|info| info.season == season) else { continue };
                let link = video.thumbnail.clone().filter(|link| !link.is_empty()).unwrap_or_else(|| self.film.back.clone());
                let picture = pictures::get(&link, Size::Wide, came);
                let on = video.id == going && at > 0;
                let sub = match (&video.released, out(&video)) {
                    (Some(day), false) => format!("Out {}", day.format("%-d %B")),
                    _ => stream_badges::clean(video.overview.as_deref().unwrap_or_default()),
                };
                cards.push(Card {
                    title: format!("{}. {}", info.episode, video.title).as_str().into(),
                    sub: sub.as_str().into(),
                    here: picture.is_some(),
                    picture: picture.unwrap_or_default(),
                    progress: if on { state.map_or(0., |state| share(at, state.duration)) } else { 0. },
                    seen: seen(video) && !on,
                });
                links.push(link);
                self.film.in_season.push(place);
            }
            self.film.cards.set_vec(cards);
            self.film.pictures = links;
        } else {
            self.film.video = preview.behavior_hints.default_video_id.clone().unwrap_or_else(|| preview.id.clone());
            self.film.at = if at > 0 { at } else { 0 };
            if at > 0 {
                label = "Resume".to_owned();
            }
        }
        if self.auto.is_some() {
            label = "One moment…".to_owned();
        }
        let ui = self.ui();
        ui.set_busy(false);
        ui.set_first_wide(if label.len() > 8 { 170. } else { 134. });
        ui.set_buttons(model(vec![label.as_str().into(), "Sources".into(), if self.film.kept { "tick" } else { "plus" }.into()]));
        let line = about(preview, state.filter(|_| !series).filter(|state| state.time_offset > 0).map(|state| left(state.time_offset, state.duration)));
        let (name, logo, back) = (self.film.name.clone(), self.film.logo.clone(), self.film.back.clone());
        self.put_hero(&name, &logo, &line, &stream_badges::clean(preview.description.as_deref().unwrap_or_default()));
        self.want_behind(&back);
        if first && series {
            let at = self.film.in_season.iter().position(|place| self.film.parts[*place].id == self.film.video).unwrap_or(0);
            ui.set_part_slide(part_slide(at, self.film.in_season.len()));
        }
    }

    fn part_now(&self) -> usize {
        self.ui().get_part_at().max(0) as usize
    }

    fn press_film(&mut self, key: &str) {
        let ui = self.ui();
        let many = self.film.in_season.len();
        match (self.zone, key) {
            (_, "back") if self.zone == Zone::Buttons => {
                self.auto = None;
                self.auto_timer.stop();
                self.page = Page::Rows;
                self.zone = if self.lines.is_empty() || self.ui().get_row_at() < 0 && self.tab < 3 { Zone::Buttons } else { Zone::Rows };
                self.button = 0;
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
            (Zone::Buttons, "down") => {
                self.zone = match (self.film.seasons.len(), many) {
                    (_, 0) => Zone::Buttons,
                    (0 | 1, _) => Zone::Parts,
                    _ => Zone::Seasons,
                };
                self.to_part_of_play();
            }
            (Zone::Seasons, "left" | "right") => {
                let to = if key == "left" { self.film.season.saturating_sub(1) } else { (self.film.season + 1).min(self.film.seasons.len() - 1) };
                if to != self.film.season {
                    self.film.season = to;
                    self.film.chose = true;
                    ui.set_part_slide(0.);
                    self.fill_film();
                }
            }
            (Zone::Seasons, "up") => self.zone = Zone::Buttons,
            (Zone::Seasons, "down" | "ok") if many > 0 => {
                self.zone = Zone::Parts;
                self.to_part_of_play();
            }
            (Zone::Parts, "up") => self.zone = if self.film.seasons.len() > 1 { Zone::Seasons } else { Zone::Buttons },
            (Zone::Parts, "left" | "right") => {
                let to = if key == "left" { self.part_now().saturating_sub(1) } else { (self.part_now() + 1).min(many.saturating_sub(1)) };
                ui.set_part_at(to as i32);
                ui.set_part_slide(part_slide(to, many));
            }
            (Zone::Parts, "ok") => {
                let Some(part) = self.film.in_season.get(self.part_now()).map(|place| &self.film.parts[*place]) else { return };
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

    fn to_part_of_play(&mut self) {
        let at = self.film.in_season.iter().position(|place| self.film.parts[*place].id == self.film.video).unwrap_or(0);
        let ui = self.ui();
        ui.set_part_at(at as i32);
        ui.set_part_slide(part_slide(at, self.film.in_season.len()));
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
        let ui = self.ui();
        ui.set_sources(model(self.sources.iter().map(shown_source).collect()));
        ui.set_sources_say(
            match (self.sources.len(), loading, torrents) {
                (_, 1.., _) => "Still looking…".to_owned(),
                (0, 0, 1..) => "Only torrents".to_owned(),
                (0, 0, 0) => "Nothing found".to_owned(),
                (many, ..) => format!("{many} found"),
            }
            .as_str()
            .into(),
        );
        self.show_source();
        self.try_to_play();
    }

    fn show_source(&self) {
        let ui = self.ui();
        ui.set_source_at(self.source as i32);
        let most = (self.sources.len() as f32 * 66. - 440.).max(0.);
        ui.set_source_slide((self.source as f32 * 66. - 187.).clamp(0., most));
    }

    fn open_sources(&mut self) {
        self.auto = None;
        self.out = true;
        self.source = 0;
        self.show_source();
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
        self.show_source();
    }

    fn play_when_ready(&mut self) {
        self.tried.clear();
        if !self.set.best {
            return self.open_sources();
        }
        self.auto = Some(Instant::now());
        self.wait_to_play();
        self.try_to_play();
    }

    fn wait_to_play(&mut self) {
        self.auto_timer.start(TimerMode::Repeated, Duration::from_millis(400), || {
            with(App::try_to_play);
        });
    }

    /// Not the very first that comes, unless it is as good as it gets: all have answered, or enough time went by.
    fn try_to_play(&mut self) {
        let Some(since) = self.auto else { return };
        if self.film.video.is_empty() || self.sources_for != self.film.video {
            if self.film.answered && self.film.preview.is_none() {
                self.auto = None;
                self.auto_timer.stop();
            }
            return;
        }
        let good = self.sources.iter().position(|source| source.good && !self.tried.contains(&source.url));
        let patient = since.elapsed() < Duration::from_secs(5);
        if self.loading > 0 && (patient || good.is_none()) && since.elapsed() < Duration::from_secs(35) {
            return;
        }
        self.auto = None;
        self.auto_timer.stop();
        match good {
            Some(place) => self.start(place),
            None => {
                if self.page == Page::Playing {
                    self.stop();
                }
                self.fill_film();
                self.out = !self.sources.is_empty();
                self.nothing();
                self.show();
            }
        }
    }

    fn nothing(&mut self) {
        let words = if self.sources.is_empty() && self.ui().get_sources_say() == "Only torrents" {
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
        self.at = 1;
        self.ms = self.film.at;
        self.len = 0;
        self.when = Instant::now();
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
        let ui = self.ui();
        ui.set_film(Image::default());
        ui.set_play_title(self.film.name.as_str().into());
        ui.set_play_line(line.as_str().into());
        ui.set_words_now("".into());
        ui.set_has_next(false);
        ui.set_pick(model(vec![]));
        core::act(Some(TvField::Player), Action::Load(ActionLoad::Player(Box::new(selected))));
        player::tell(Order::Load {
            url,
            headers,
            at: self.film.at,
            audio: short(&self.set.audio).to_owned(),
            text: short(&self.words_language()).to_owned(),
        });
        self.tick.start(TimerMode::Repeated, Duration::from_millis(100), || {
            with(App::tick);
        });
        self.show_player();
        self.show();
    }

    fn stop(&mut self) {
        player::tell(Order::Stop);
        core::act(Some(TvField::Player), Action::Unload);
        self.tick.stop();
        self.hold.stop();
        self.playing = None;
        self.film.at = self.ms;
        self.page = Page::Film;
        self.zone = Zone::Buttons;
        self.button = 0;
        let ui = self.ui();
        ui.set_film(Image::default());
        ui.set_buttons_out(false);
        self.fill_film();
        self.show();
    }

    fn clock(&self) -> u64 {
        if self.paused || self.waiting {
            return self.ms;
        }
        self.ms + (self.when.elapsed().as_secs_f32() * 1000. * self.speed) as u64
    }

    fn tick(&mut self) {
        let ui = self.ui();
        let words = subs::at(&self.cues, self.clock());
        if ui.get_words_now() != words.as_str() {
            ui.set_words_now(words.as_str().into());
        }
        if self.shown {
            if !self.paused && self.pick.is_empty() && self.hide.elapsed() > HIDE_AFTER {
                self.shown = false;
                self.show_player();
            } else {
                self.show_time();
            }
        }
    }

    fn show_time(&self) {
        let ui = self.ui();
        let now = self.clock().min(self.len.max(1));
        ui.set_done(share(now, self.len));
        ui.set_time_now(clock(now).as_str().into());
        ui.set_time_left(if self.len > 0 { format!("−{}", clock(self.len.saturating_sub(now))) } else { String::new() }.as_str().into());
    }

    fn show_player(&self) {
        let ui = self.ui();
        if ui.get_buttons_out() != self.shown {
            ui.set_buttons_out(self.shown);
            player::tell(Order::Frames { on: self.shown && self.set.glass, out: self.shown });
        }
        ui.set_playing(!self.paused);
        ui.set_waiting(self.waiting);
        ui.set_play_at(self.at as i32);
        ui.set_fast(self.fast);
        self.show_time();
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
        self.ui().set_has_next(next);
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
        if self.page != Page::Playing {
            return;
        }
        match said {
            Said::State { playing, waiting } => {
                self.ms = self.clock();
                self.when = Instant::now();
                if self.waiting && !waiting {
                    tracing::info!("the film goes");
                }
                self.waiting = waiting;
                if !waiting && playing == self.paused {
                    self.paused = !playing;
                    core::player(ActionPlayer::PausedChanged { paused: self.paused });
                }
                self.show_player();
            }
            Said::Pos { ms, len, ready } => {
                let first = self.len == 0 && len > 0;
                self.ms = ms;
                self.len = len;
                self.when = Instant::now();
                self.ui().set_loaded(share(ready, len));
                if first {
                    self.words_by_themselves();
                }
                if len > 0 && !self.waiting && self.told.elapsed() > Duration::from_secs(1) {
                    self.told = Instant::now();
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
                    self.auto = Some(Instant::now() - Duration::from_secs(5));
                    self.try_to_play();
                } else {
                    self.stop();
                    self.out = true;
                    self.show();
                    self.say("None of the first four played. Choose another.");
                }
            }
            Said::Away => {
                if !self.paused {
                    self.pause(true);
                }
            }
            Said::Key { .. } => {}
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
        self.shown = false;
        player::tell(Order::Stop);
        self.show_player();
        core::load_film(&self.film.kind, &self.film.id, Some(&next.id));
        self.auto = Some(Instant::now());
        self.wait_to_play();
        self.say(&format!("Next: {}", next.title));
        true
    }

    fn pause(&mut self, pause: bool) {
        self.ms = self.clock();
        self.when = Instant::now();
        self.paused = pause;
        player::tell(if pause { Order::Pause } else { Order::Play });
        core::player(ActionPlayer::PausedChanged { paused: pause });
        self.show_player();
    }

    fn jump(&mut self, by: i64) {
        let most = if self.len > 0 { self.len.saturating_sub(1500) } else { u64::MAX };
        self.ms = self.clock().saturating_add_signed(by * 1000).min(most);
        self.when = Instant::now();
        player::tell(Order::Seek { ms: self.ms });
        if self.len > 0 {
            core::player(ActionPlayer::Seek { time: self.ms, duration: self.len, device: DEVICE.into() });
        }
        self.show_time();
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
        self.shown = true;
        self.hide = Instant::now();
        self.show_player();
    }

    fn press_playing(&mut self, key: &str, again: bool) {
        self.hide = Instant::now();
        if !self.pick.is_empty() {
            return self.press_pick(key);
        }
        if !self.shown {
            match key {
                "back" => return self.stop(),
                "left" | "right" => {
                    self.at = 3;
                    self.come_out();
                    self.jump(if key == "left" { -10 } else { 10 });
                }
                "ok" => {
                    // Let go at once: pause. Held: faster, as long as it's held.
                    self.holding = true;
                    self.hold.start(TimerMode::SingleShot, HOLD, || {
                        with(|app| {
                            if app.holding && !app.paused {
                                app.speed(1.5);
                                app.fast = true;
                                app.show_player();
                            }
                        });
                    });
                }
                _ => {
                    self.at = if key == "down" { 4 } else { 1 };
                    self.come_out();
                }
            }
            return;
        }
        let last = if self.ui().get_has_next() { 6 } else { 5 };
        match (self.at, key) {
            (_, "back") => self.shown = false,
            (3, "left" | "right") => {
                let by = if again { 30 } else { 10 };
                self.jump(if key == "left" { -by } else { by });
            }
            (0, "left") => {}
            (_, "left") if self.at < 3 => self.at -= 1,
            (4, "left") => {}
            (_, "left") => self.at -= 1,
            (2, "right") => self.at = 4,
            (_, "right") => self.at = (self.at + 1).min(last),
            (0..=2, "down") => self.at = 4,
            (4..=6, "down") => self.at = 3,
            (3, "up") => self.at = 4,
            (4..=6, "up") => self.at = 1,
            (0, "ok") => self.jump(-10),
            (1 | 3, "ok") => self.pause(!self.paused),
            (2, "ok") => self.jump(10),
            (4, "ok") => self.pick_words(),
            (5, "ok") => self.pick_sound(),
            (6, "ok") => {
                self.next();
                return;
            }
            _ => {}
        }
        self.show_player();
    }

    fn speed(&mut self, to: f32) {
        self.ms = self.clock();
        self.when = Instant::now();
        self.speed = to;
        player::tell(Order::Speed { to });
    }

    fn let_go(&mut self) {
        if !std::mem::take(&mut self.holding) || self.page != Page::Playing {
            return;
        }
        self.hold.stop();
        if std::mem::take(&mut self.fast) {
            self.speed(1.);
            self.show_player();
        } else {
            self.pause(!self.paused);
            self.at = 1;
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

    fn show_pick(&mut self, title: &str, pick: Vec<(String, Pick)>, now: usize) {
        self.pick = pick;
        self.pick_at = now;
        let ui = self.ui();
        ui.set_pick_title(title.into());
        ui.set_pick_is(now as i32);
        ui.set_pick(model(self.pick.iter().map(|(name, _)| name.as_str().into()).collect()));
        self.show_pick_at();
    }

    fn show_pick_at(&self) {
        let ui = self.ui();
        ui.set_pick_at(self.pick_at as i32);
        let most = (self.pick.len() as f32 - 6.).max(0.);
        ui.set_pick_slide((self.pick_at as f32 - 2.5).clamp(0., most) * 38.);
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
        if self.pick.is_empty() {
            self.ui().set_pick(model(vec![]));
            self.show_player();
        } else {
            self.show_pick_at();
        }
    }

    /// For the pretended television: where things are.
    pub fn where_now(&self) -> String {
        format!("{:?} {:?} tab {} rows {} row {} sources {} (+{}) at {} of {}", self.page, self.zone, self.tab, self.lines.len(), self.row, self.sources.len(), self.loading, self.clock(), self.len)
    }
}

pub fn where_now() -> String {
    with(|app| app.where_now()).unwrap_or_default()
}

trait LastSeen {
    fn rposition_seen(self, seen: &impl Fn(&Video) -> bool) -> Option<usize>;
}

impl<'a, 'b: 'a, I: Iterator<Item = &'a &'b Video>> LastSeen for I {
    fn rposition_seen(self, seen: &impl Fn(&Video) -> bool) -> Option<usize> {
        self.enumerate().filter(|(_, video)| seen(video)).map(|(place, _)| place).last()
    }
}

fn came(link: &str) {
    with(|app| app.picture_came(link));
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

fn slide(line: &Line) -> f32 {
    let (pitch, before) = if line.wide { (218., 2) } else { (146., 3) };
    let most = (line.items.len() as f32 * pitch - 18. - 868.).max(0.);
    (line.col.saturating_sub(before) as f32 * pitch).min(most)
}

fn part_slide(at: usize, many: usize) -> f32 {
    let most = (many as f32 * 222. - 18. - 868.).max(0.);
    (at.saturating_sub(1) as f32 * 222.).min(most)
}

fn share(part: u64, whole: u64) -> f32 {
    if whole == 0 { 0. } else { (part as f64 / whole as f64).clamp(0., 1.) as f32 }
}

fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn left(at: u64, len: u64) -> String {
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

fn shown_source(source: &Src) -> Source {
    let badges = &source.badges;
    let from = if badges.from.is_empty() { source.from.clone() } else { badges.from.clone() };
    let mut facts = badges.facts.clone();
    if !facts.contains(&from) {
        facts.push(from.clone());
    }
    let words = stream_badges::clean(source.stream.name.as_deref().unwrap_or_default()).replace('\n', " ");
    Source {
        res: if badges.resolution.is_empty() { "–".into() } else { badges.resolution.as_str().into() },
        title: if badges.plain || badges.quality.is_empty() { words.trim().into() } else { badges.quality.as_str().into() },
        facts: if badges.plain { stream_badges::clean(source.stream.description.as_deref().unwrap_or_default()).replace('\n', " ").as_str().into() } else { facts.join("  ·  ").as_str().into() },
        from: from.as_str().into(),
        badges: model(badges.badges.iter().take(4).map(|badge| badge.as_str().into()).collect()),
        ready: match badges.state {
            stream_badges::State::Ready => 1,
            stream_badges::State::Waiting => 2,
            _ => 0,
        },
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
