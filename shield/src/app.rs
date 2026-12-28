//! What there is and what the remote does with it. Each page has a file of its own, with its looks.

use crate::{
    core::{self, StremioField as Field},
    env,
    live_guide::plain_name,
    menu::{Menu, Reader, Typing},
    player::{self, Order, Said},
    settings::Set,
    sources::Src,
    stream_badges,
};
use serde::{Deserialize, Serialize};
use std::{
    any::Any,
    collections::HashSet,
    time::{Duration, Instant, SystemTime},
};
use stremio_core::{
    models::{common::Loadable, continue_watching_preview::Item as Going},
    types::{library::LibraryItem, resource::MetaItemPreview},
};
use tvkit::{Gfx, Press, Tex, after, cancel, now, since};

/// So long OK is held for a menu (or for faster).
const HOLD: Duration = Duration::from_millis(480);
/// Put away for so long, the app begins anew when somebody comes back.
const EVENING: Duration = Duration::from_secs(3 * 3600);
/// Places in the sidebar besides the pages.
pub const SIDE_WHO: usize = 100;
pub const SIDE_UPDATE: usize = 101;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Page {
    SignIn,
    Who,
    Rows,
    Title,
    Playing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tab {
    Search,
    Home,
    Films,
    Series,
    Live,
    Library,
    Settings,
    /// Everything of one genre. It isn't in the sidebar.
    Genre,
}

impl Tab {
    pub fn name(self) -> &'static str {
        match self {
            Self::Search => "Search",
            Self::Home => "Home",
            Self::Films => "Movies",
            Self::Series => "TV Shows",
            Self::Live => "Live TV",
            Self::Library => "Library",
            Self::Settings => "Settings",
            Self::Genre => "Genre",
        }
    }
    pub fn sign(self) -> &'static str {
        match self {
            Self::Search => "find",
            Self::Home => "home",
            Self::Films => "film",
            Self::Series => "series",
            Self::Live => "live",
            Self::Library => "library",
            Self::Settings => "gear",
            Self::Genre => "grid",
        }
    }
}

/// Where the remote is on a page of rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Zone {
    /// Under the big picture, or what stands at the top of a page.
    Top,
    Rows,
}

/// Who liked it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Friend {
    pub name: String,
    pub picture: String,
    pub stars: f32,
    pub more: usize,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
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
    /// YouTube's number of its trailer.
    pub trailer: String,
    pub progress: f32,
    /// Being watched: choosing it goes on at once.
    pub goes_on: bool,
    /// A few words in its corner: that new episodes are out, or on which day the next one comes.
    pub chip: String,
    pub friend: Option<Friend>,
}

type Mark = (tvkit::Rect, [usize; 5]);

/// Of the pictures in which something moved: how many, and how many came too late. And how often in a row it was too many.
#[derive(Default)]
struct Pace {
    moving: u32,
    late: u32,
    slow: u32,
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
    pub tab: Tab,
    /// The sidebar is out, and where the remote is in it.
    pub side: Option<usize>,
    pub home: crate::home::Home,
    pub search: crate::search::Search,
    pub shelf: crate::library::Shelf,
    pub pane: crate::settings::Pane,
    pub live: crate::live::Live,
    pub film: crate::title::Film,
    pub trailer: crate::trailer::Trailer,
    pub play: crate::play::Play,
    pub set: Set,
    addons: Vec<String>,
    was_signed_in: bool,
    pub code: String,
    pub square: Option<(usize, Vec<bool>)>,
    pub square_tex: Option<Tex>,
    pub lean: Lean,
    /// OK is down.
    pub holding: bool,
    /// Something was pressed just now.
    pub pushed: bool,
    pub menu: Option<Menu>,
    pub reader: Option<Reader>,
    pub typing: Option<Typing>,

    pub sources: Vec<Src>,
    pub sources_for: String,
    pub loading: usize,
    pub torrents: usize,
    pub out: bool,
    pub source: usize,
    /// Play as soon as there is something to play.
    pub auto: Option<Instant>,
    /// It would have begun, but the app was put away.
    waits: bool,
    pace: Pace,
    /// A key that perhaps moves something, and where the remote was before.
    clicks: Option<(String, Mark)>,
    /// Since when it is put away, by the clock on the wall: the other one stands still while the box sleeps.
    left: Option<SystemTime>,
    pub tried: HashSet<String>,
    pub playing: Option<usize>,
    pub last_group: Option<(String, String)>,

    pub note: String,
    /// The newest small copy of the film's picture.
    pub copy: Option<(u32, u32, Vec<u8>)>,
    told_going: Vec<player::Going>,
    /// The next episode of each show, the soonest first.
    pub upcoming: Vec<crate::home::Coming>,
    wanted: Option<(String, String)>,
    /// Whose things are open here.
    pub me: String,
    /// The remote's microphone can be used.
    pub mic: bool,
    /// From where the page that comes grows, and the one that was drawn last.
    pub from: (f32, f32),
    pub drawn: Option<(Page, Tab)>,
}

/// From any thread, on the screen's.
pub fn later(work: impl FnOnce(&mut Tv) + Send + 'static) {
    tvkit::later(work);
}

/// Whether the app may look for new versions: the switch as it was kept last.
pub fn wants_updates() -> bool {
    Set::kept().updates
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
        if tv.shows_film() {
            tv.copy = Some((w, h, bytes));
        }
    });
}

/// A picture out of the film, for the timeline. (`w`: nought if it couldn't be drawn.)
pub fn peeked(id: u64, w: u32, h: u32, bytes: Vec<u8>) {
    later(move |tv| tv.peek_came(id, w, h, bytes));
}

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
        // (On a computer the remote's other buttons come this way.)
        #[cfg(not(target_os = "android"))]
        if let Some(name) = key.strip_prefix("media:") {
            if press == Press::Down {
                self.media_key(name);
            }
            return true;
        }
        self.will_click(key, press);
        if self.page == Page::Who {
            if press != Press::Up {
                let x = match key { "left" => -1., "right" => 1., _ => 0. };
                self.lean = Lean { x, y: 0., new: x != 0. };
            }
            self.who_key(key, press);
            return true;
        }
        // OK does what it does when it's let go; held, it does something else.
        if key == "ok" {
            match press {
                Press::Down => {
                    self.holding = true;
                    self.awake();
                    after("hold", HOLD, |tv: &mut Self| {
                        if tv.holding && tv.held() {
                            tv.holding = false;
                        }
                    });
                }
                Press::Again => {}
                Press::Up => {
                    cancel("hold");
                    if std::mem::take(&mut self.holding) {
                        self.press("ok", false);
                    } else {
                        self.let_go();
                    }
                }
            }
            return true;
        }
        if press == Press::Up {
            if matches!(key, "left" | "right") {
                self.line_let_go();
            }
            return true;
        }
        self.awake();
        match key {
            "up" | "down" | "left" | "right" | "back" => self.press(key, press == Press::Again),
            // (The remote's own key for it, where there is one.)
            "menu" if press == Press::Down && self.page == Page::Playing => self.play_menu(),
            "menu" if press == Press::Down => {
                self.held();
            }
            "menu" => {}
            // A keyboard types where there is something to type.
            _ if self.typing.is_some() => self.typed(key),
            _ if self.page == Page::Rows && self.tab == Tab::Search && self.side.is_none() => self.search_typed(key),
            _ => return false,
        }
        true
    }

    fn frame(&mut self, g: &mut Gfx) {
        self.mind_pace(g.dt);
        crate::draw::frame(self, g);
        // (Known only now: at the end of a row nothing moves, and nothing clicks.)
        if let Some((way, before)) = self.clicks.take()
            && self.mark() != before
        {
            player::tell(Order::Click { way });
        }
        self.lean.new = false;
        self.pushed = false;
    }

    fn any(&mut self) -> &mut dyn Any {
        self
    }

    fn rest(&self) -> Option<Duration> {
        match self.page {
            Page::Playing => self.play_rest(),
            // (Programmes go on.)
            Page::Rows if self.tab == Tab::Live => Some(Duration::from_secs(30)),
            Page::Rows => self.home_rest(),
            _ => None,
        }
    }

    fn shown(&mut self, shown: bool) {
        if shown {
            self.back_again();
        }
        if !shown {
            self.left.get_or_insert_with(SystemTime::now);
            self.stop_trailer();
            if self.page == Page::Playing && !self.play.paused {
                self.pause(true);
            }
            // What was about to begin waits until somebody is here again.
            self.waits = self.auto.take().is_some();
            cancel("play");
            cancel("slow");
            // The home screen is what is seen next.
            self.tell_going();
        } else if std::mem::take(&mut self.waits) {
            self.auto = Some(now());
            self.wait_to_play();
        }
    }
}

impl Tv {
    pub fn new() -> Self {
        Self {
            page: Page::Rows,
            who: Default::default(),
            opened: None,
            opening: true,
            update: None,
            tab: Tab::Home,
            side: None,
            home: Default::default(),
            search: Default::default(),
            shelf: Default::default(),
            pane: Default::default(),
            live: Default::default(),
            film: Default::default(),
            trailer: Default::default(),
            play: Default::default(),
            set: Set::kept(),
            addons: vec![],
            was_signed_in: false,
            code: String::new(),
            square: None,
            square_tex: None,
            lean: Lean::default(),
            holding: false,
            pushed: false,
            menu: None,
            reader: None,
            typing: None,
            sources: vec![],
            sources_for: String::new(),
            loading: 0,
            torrents: 0,
            out: false,
            source: 0,
            auto: None,
            waits: false,
            pace: Pace::default(),
            clicks: None,
            left: None,
            tried: HashSet::new(),
            playing: None,
            last_group: None,
            note: String::new(),
            copy: None,
            told_going: vec![],
            upcoming: vec![],
            wanted: None,
            me: String::new(),
            mic: false,
            from: (960., 540.),
            drawn: None,
        }
    }

    /// The core is there: show what it has.
    pub fn ready(&mut self) {
        self.was_signed_in = core::signed_in();
        self.addons = addons();
        self.whose();
        core::load_home();
        self.ask_upcoming();
        self.opened = Some(now());
        if self.was_signed_in {
            self.fill();
            if crate::profiles::start() {
                self.ask_who(true);
            }
        } else if self.set.alone {
            self.fill();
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

    /// What is kept for whoever this is: lists, choices, friends.
    fn whose(&mut self) {
        let me = crate::profiles::here().map(|(id, _)| id).unwrap_or_default();
        if me == self.me && !me.is_empty() {
            return;
        }
        self.me = me.clone();
        // (As far as it was known the last time: the row is there from the beginning then.)
        self.upcoming = if me.is_empty() { vec![] } else { crate::store::get(&format!("upcoming:{me}")) };
        crate::lists::opened(&me);
        crate::live::opened(&me);
        if me.is_empty() {
            crate::friends::closed();
        } else {
            crate::friends::opened(&me);
        }
        crate::rows_order::opened(&me);
        env::spawn(async move { crate::player_habits::load(&me).await });
    }

    /// Another profile was opened: nothing of the one before stays on the screen.
    pub fn start_over(&mut self) {
        self.stop_trailer();
        self.tab = Tab::Home;
        self.home = Default::default();
        self.search = Default::default();
        self.shelf = Default::default();
        self.live = Default::default();
        self.film = Default::default();
        self.menu = None;
        self.reader = None;
        self.sources.clear();
        self.last_group = None;
        self.addons = addons();
        self.was_signed_in = true;
        self.whose();
        core::load_home();
        self.ask_upcoming();
        self.fill();
        self.tell_going();
    }

    pub fn update_came(&mut self, name: String, file: String) {
        if self.update.as_ref().is_none_or(|update| update.0 != name) && self.page != Page::Playing {
            self.say(&format!("Stremio TV {name} is available. You’ll find it in the sidebar."));
        }
        self.update = Some((name, file));
    }

    /// The next episodes of the shows in the library, once everything that is in sight has had its turn.
    fn ask_upcoming(&mut self) {
        after("upcoming", Duration::from_secs(5), |_: &mut Self| core::ask_upcoming());
    }

    /// Which pictures of people the sidebar shows.
    pub fn person(&self) -> Option<crate::profiles::Person> {
        let (id, _) = crate::profiles::here()?;
        crate::profiles::account().filter(|account| account.several())?.person(&id).cloned()
    }

    /// Android keeps a list of what is being watched, and home screens show it.
    fn tell_going(&mut self) {
        let all: Vec<player::Going> = core::read(|tv| {
            let of = |going: &Going| {
                let (shown, item) = (goes_on_with(tv, going), &going.library_item);
                // (Android shows this one or nothing, so it has to be one that is there.)
                let none = shown.back.is_empty() || crate::pictures::missing(&shown.back, crate::pictures::Size::Wide);
                let picture = if none { shown.other.clone() } else { shown.back };
                let (season, episode) = numbers_in(&shown.sub).unwrap_or_default();
                player::Going {
                    kind: item.r#type.clone(),
                    id: item.id.clone(),
                    name: item.name.clone(),
                    sub: shown.sub,
                    picture,
                    other: shown.other,
                    at: item.state.time_offset,
                    len: item.state.duration,
                    when: item.state.last_watched.map_or(0, |when| when.timestamp_millis()),
                    fresh: !shown.chip.is_empty(),
                    season,
                    episode,
                }
            };
            tv.going_on.items.iter().filter(|item| !crate::play::is_live(&item.library_item.r#type)).take(10).map(of).collect()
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

    fn will_click(&mut self, key: &str, press: Press) {
        if !self.set.clicks || self.page == Page::Playing || self.trailer.on {
            return;
        }
        match key {
            "up" | "down" | "left" | "right" if press != Press::Up => self.clicks = Some((key.to_owned(), self.mark())),
            "ok" if press == Press::Up => player::tell(Order::Click { way: key.to_owned() }),
            "back" if press == Press::Down => player::tell(Order::Click { way: key.to_owned() }),
            _ => {}
        }
    }

    /// Where the remote is.
    fn mark(&self) -> Mark {
        let menu = self.menu.as_ref().map_or(0, |menu| menu.at + 1);
        (crate::draw::spot(), [self.side.map_or(0, |at| at + 1), menu, self.source, self.who.mark(), self.pane.at])
    }

    /// Glass costs something. A box that can't keep up with it goes on without. (Only where no film plays: with one, a
    /// television often shows 24 pictures a second and no more.)
    fn mind_pace(&mut self, dt: f32) {
        if !self.set.glass || self.set.glass_chosen || self.page == Page::Playing || self.trailer.on || self.opened.is_none_or(|opened| since(opened) < Duration::from_secs(25)) {
            return;
        }
        let pace = &mut self.pace;
        pace.moving += 1;
        pace.late += u32::from(dt > 0.027);
        if pace.moving < 240 {
            return;
        }
        let slow = pace.late * 2 > pace.moving;
        tracing::info!(moving = pace.moving, late = pace.late, "how well it moves");
        *pace = Pace { slow: if slow { pace.slow + 1 } else { 0 }, ..Pace::default() };
        if pace.slow >= 3 {
            self.set.glass = false;
            self.set.keep();
            self.say("Liquid Glass is off now, so everything moves smoothly. You can turn it back on in Settings.");
        }
    }

    /// Somebody is here again. Android keeps the app for days, and meanwhile something was watched on the phone.
    fn back_again(&mut self) {
        let Some(left) = self.left.take() else { return };
        let gone = left.elapsed().unwrap_or_default();
        #[cfg(not(target_os = "android"))]
        let gone = std::env::var("TV_GONE").ok().and_then(|gone| gone.parse().ok()).map_or(gone, Duration::from_secs);
        if gone < Duration::from_secs(5) || !core::started() {
            return;
        }
        core::sync();
        if gone > Duration::from_secs(10 * 60) {
            self.live.is_old();
            self.ask_upcoming();
            if self.page == Page::Rows && self.tab == Tab::Live {
                self.look_at_live();
            }
        }
        // Another evening: as if it had just been opened. (A film that was stopped halfway is still there.)
        if gone > EVENING && !self.opening && core::signed_in() && !matches!(self.page, Page::Playing | Page::Who | Page::SignIn) {
            (self.waits, self.out) = (false, false);
            (self.side, self.typing, self.auto) = (None, None, None);
            self.page = Page::Rows;
            core::forget_home();
            self.start_over();
            if crate::profiles::start() {
                self.ask_who(true);
            }
        }
    }

    /// The internet is gone, or it's back: then whatever didn't come is asked for again.
    pub fn internet(&mut self, there: bool) {
        if !there {
            if self.page != Page::Playing {
                self.say("You’re not connected to the internet.");
                self.fill();
            }
            return;
        }
        if !core::started() {
            return;
        }
        self.who_again();
        core::sync();
        crate::profiles::look_again();
        crate::pictures::again();
        crate::friends::look(false);
        self.ask_upcoming();
        self.rows_again();
        match self.page {
            Page::Title => self.film_again(),
            Page::Rows if self.tab == Tab::Live => self.live_again(),
            Page::Rows if self.tab == Tab::Genre => self.genre_again(),
            Page::Rows if self.tab == Tab::Search => self.search_again(),
            _ => {}
        }
    }

    /// From the home screen: now, or once everything is there.
    pub fn asked_from_outside(&mut self, kind: String, id: String) {
        self.back_again();
        if self.page != Page::Who && core::started() && !self.addons.is_empty() {
            self.open_wanted(kind, id);
        } else {
            self.wanted = Some((kind, id));
        }
    }

    pub fn say(&mut self, words: &str) {
        words.clone_into(&mut self.note);
        after("note", Duration::from_millis(3500), |tv: &mut Self| tv.note.clear());
    }

    /// The film's own picture lies below what is drawn.
    pub fn shows_film(&self) -> bool {
        self.page == Page::Playing || self.trailer.asked
    }

    // ------------------------------------------------------------ news from the core

    fn changed(&mut self, fields: &[Field]) {
        if fields.contains(&Field::Ctx) {
            let signed_in = core::signed_in();
            let addons = addons();
            if addons != self.addons || signed_in != self.was_signed_in {
                self.addons = addons;
                self.home.asked_rows = 0;
                core::load_home();
            }
            if signed_in && !self.was_signed_in && self.page == Page::SignIn {
                cancel("link");
                self.set.alone = false;
                self.set.keep();
                self.page = Page::Rows;
                self.home.zone = Zone::Top;
                self.say("You’re signed in");
            }
            // (Stremio has ended the session: there is nobody to choose any more.)
            if !signed_in && self.page == Page::Who && !self.who_busy() {
                self.who = Default::default();
                self.sign_in();
            }
            self.was_signed_in = signed_in;
            self.whose();
            crate::live::look_for_sources();
        }
        if fields.contains(&Field::Calendar) && let Some(upcoming) = crate::home::upcoming() {
            tracing::info!(shows = upcoming.len(), "episodes to come");
            self.upcoming = upcoming;
            crate::store::put(&format!("upcoming:{}", self.me), &self.upcoming);
            core::forget_upcoming();
        }
        if (self.page != Page::Playing || self.left.is_some()) && (fields.contains(&Field::GoingOn) || fields.contains(&Field::Ctx)) {
            self.tell_going();
        }
        if fields.contains(&Field::Link) && self.page == Page::SignIn {
            self.link();
        }
        if fields.contains(&Field::Film) && (self.page == Page::Title || self.auto.is_some() || self.page == Page::Playing) {
            self.fill_film();
        }
        if fields.contains(&Field::Player) && self.page == Page::Playing {
            self.fill_player();
        }
        if fields.contains(&Field::Ideas) && self.tab == Tab::Search {
            self.fill_ideas();
        }
        let rows = [Field::Board, Field::GoingOn, Field::Calendar, Field::Search, Field::Genre, Field::Ctx];
        if self.page != Page::Playing && fields.iter().any(|field| rows.contains(field)) {
            self.fill();
        }
    }

    /// What is on this page, from what is known now.
    pub fn fill(&mut self) {
        match self.tab {
            Tab::Home | Tab::Films | Tab::Series | Tab::Search | Tab::Genre => self.fill_rows(),
            Tab::Library => self.fill_library(),
            Tab::Live | Tab::Settings => {}
        }
    }

    /// Friends have said something, or others are friends now.
    pub fn friends_came(&mut self) {
        if self.page != Page::Playing {
            self.fill();
            self.friends_of_film();
        }
    }

    /// Whether there is such a member.
    pub fn friends_said(&mut self, words: Result<(), String>) {
        match words {
            Ok(()) => self.say("Done. Ratings will appear in a moment."),
            Err(why) => self.say(&why),
        }
    }

    /// Home's rows are others now, or in another order.
    pub fn rows_moved(&mut self) {
        self.fill();
    }

    pub fn rows_unsaved(&mut self) {
        self.say("Home was changed on this TV, but couldn’t be saved to your Stremio account.");
    }

    // ------------------------------------------------------------ signing in

    pub fn sign_in(&mut self) {
        self.stop_trailer();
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
            Some(Loadable::Err(_)) => self.say(crate::profiles::NO_INTERNET),
            _ => {}
        }
        if let Some(Loadable::Ready(key)) = data {
            cancel("link");
            core::sign_in(key.auth_key);
        }
    }

    // ------------------------------------------------------------ the library

    pub fn is_kept(&self, id: &str) -> bool {
        core::read(|tv| tv.ctx.library.items.get(id).is_some_and(|item| !item.removed && !item.temp)).unwrap_or(false)
    }

    pub fn account(&self) -> String {
        core::read(|tv| tv.ctx.profile.auth.as_ref().map(|auth| auth.user.email.clone())).flatten().unwrap_or_default()
    }

    /// Into the library, or out of it.
    pub fn keep(&mut self, item: &Item) {
        let kept = self.is_kept(&item.id);
        if let Some(preview) = preview_of(item) {
            core::keep(preview, !kept);
            self.ask_upcoming();
            self.say(if kept { "Removed from Library" } else { "Added to Library" });
        }
    }

    // ------------------------------------------------------------ the remote

    /// Somebody is there.
    fn awake(&mut self) {
        crate::player_habits::awake();
        self.home.turned = now();
        self.play.wake();
    }

    pub fn press(&mut self, key: &str, again: bool) {
        // (Held down, only moving goes on.)
        if again && key == "back" {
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
        if self.typing.is_some() {
            return self.press_typing(key);
        }
        if self.reader.is_some() {
            return self.press_reader(key);
        }
        if self.menu.is_some() {
            return self.press_menu(key);
        }
        if self.side.is_some() {
            return self.press_side(key);
        }
        if self.out {
            return self.press_sources(key);
        }
        match self.page {
            Page::SignIn => {
                if matches!(key, "ok" | "back") {
                    cancel("link");
                    self.set.alone = true;
                    self.set.keep();
                    self.page = Page::Rows;
                    self.home.zone = Zone::Top;
                    self.fill();
                }
            }
            Page::Who => {}
            Page::Rows if key == "back" && self.tab == Tab::Search && self.search.who.is_some() => self.leave_person(),
            Page::Rows => match self.tab {
                Tab::Settings => self.press_settings(key),
                Tab::Live => self.press_live(key),
                Tab::Library => self.press_library(key),
                _ => self.press_rows(key),
            },
            Page::Title => self.press_film(key),
            Page::Playing => self.press_playing(key, again),
        }
    }

    /// OK was held. Whether that means something here; if not, it's only a long press.
    fn held(&mut self) -> bool {
        if self.typing.is_some() || self.reader.is_some() || self.menu.is_some() || self.side.is_some() || self.out {
            return false;
        }
        match self.page {
            Page::Rows => match self.tab {
                Tab::Settings => false,
                Tab::Live => self.live_held(),
                Tab::Library => self.library_held(),
                _ => self.rows_held(),
            },
            Page::Title => self.film_held(),
            Page::Playing => self.play_held(),
            _ => false,
        }
    }

    /// The remote's own play button: what is looked at plays, without its page first.
    pub fn play_in_focus(&mut self) {
        if self.typing.is_some() || self.reader.is_some() || self.menu.is_some() || self.side.is_some() || self.out || self.trailer.full {
            return;
        }
        let item = match (self.page, self.tab) {
            (Page::Title, _) => return self.play_of_film(),
            (Page::Rows, Tab::Library) => return self.play_of_library(),
            (Page::Rows, Tab::Live) => return self.play_of_live(),
            (Page::Rows, Tab::Settings) => None,
            (Page::Rows, _) => self.row_in_focus(),
            _ => None,
        };
        if let Some(item) = item {
            // (What only comes in some days can't play yet: its page says when.)
            let comes_later = !item.goes_on && !item.chip.is_empty();
            self.open(&item, !comes_later);
        }
    }

    /// And then let go.
    fn let_go(&mut self) {
        if self.page == Page::Playing {
            self.play_let_go();
        }
    }

    // ------------------------------------------------------------ the sidebar

    pub fn tabs(&self) -> Vec<Tab> {
        let mut tabs = vec![Tab::Search, Tab::Home, Tab::Films, Tab::Series, Tab::Library, Tab::Settings];
        if crate::live::there() {
            tabs.insert(4, Tab::Live);
        }
        tabs
    }

    pub fn open_side(&mut self) {
        let tab = if self.tab == Tab::Genre { self.home.genre_from } else { self.tab };
        self.side = Some(self.tabs().iter().position(|other| *other == tab).unwrap_or(1));
    }

    fn press_side(&mut self, key: &str) {
        let Some(at) = self.side else { return };
        let tabs = self.tabs();
        match key {
            // Over the pages: who is watching. Over the settings: a new version, when there is one.
            "up" if at == SIDE_WHO => {}
            "up" if at == 0 && crate::profiles::can_switch() => self.side = Some(SIDE_WHO),
            "up" if at == SIDE_UPDATE => self.side = Some(tabs.len() - 2),
            "up" if at + 1 == tabs.len() && self.update.is_some() => self.side = Some(SIDE_UPDATE),
            "up" => self.side = Some(at.saturating_sub(1)),
            "down" if at == SIDE_WHO => self.side = Some(0),
            "down" if at == SIDE_UPDATE => self.side = Some(tabs.len() - 1),
            "down" if at + 2 == tabs.len() && self.update.is_some() => self.side = Some(SIDE_UPDATE),
            "down" => self.side = Some((at + 1).min(tabs.len() - 1)),
            "ok" if at == SIDE_WHO => self.ask_who(false),
            "ok" if at == SIDE_UPDATE => {
                if let Some((_, file)) = self.update.clone() {
                    player::tell(Order::Install { file });
                }
            }
            "left" | "right" if at >= tabs.len() => self.side = None,
            "back" if self.tab == Tab::Home => player::tell(Order::Leave),
            "back" => {
                self.go_to(Tab::Home);
                self.side = Some(1);
            }
            _ => {
                self.go_to(tabs[at]);
                self.side = None;
            }
        }
    }

    pub fn go_to(&mut self, tab: Tab) {
        self.not_now();
        if tab != self.tab {
            self.stop_trailer();
            self.tab = tab;
            self.leave_rows();
        }
        self.home.zone = Zone::Top;
        match tab {
            Tab::Library => self.open_library(),
            Tab::Settings => self.pane = Default::default(),
            Tab::Live => self.open_live(),
            Tab::Search => self.open_search(),
            _ => {}
        }
        self.fill();
    }

    /// Nothing begins by itself any more.
    pub fn not_now(&mut self) {
        self.auto = None;
        cancel("play");
    }

    /// For trying it: where things are.
    pub fn where_now(&self) -> String {
        format!("{:?} {:?} {:?} side {:?} rows {} row {} sources {} (+{}) at {} of {}", self.page, self.home.zone, self.tab, self.side, self.home.lines.len(), self.home.row, self.sources.len(), self.loading, self.play.clock(), self.play.len)
    }
}

// ------------------------------------------------------------------------------- words and links

pub fn share(part: u64, whole: u64) -> f32 {
    if whole == 0 { 0. } else { (part as f64 / whole as f64).clamp(0., 1.) as f32 }
}

pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub fn left(at: u64, len: u64) -> String {
    format!("{} left", crate::how_long::in_words(len.saturating_sub(at).div_ceil(60_000)))
}

/// Films with an IMDb number have a wide picture and a drawn title there, as Stremio's own pages use.
pub fn hub(id: &str, what: &str) -> String {
    let id = id.split(':').next().unwrap_or(id);
    if id.starts_with("tt") { format!("https://images.metahub.space/{what}/medium/{id}/img") } else { String::new() }
}

pub fn or(first: String, second: String) -> String {
    if first.is_empty() { second } else { first }
}

pub fn kind_name(kind: &str) -> String {
    match kind {
        "movie" => "Movie".to_owned(),
        "series" => "TV Show".to_owned(),
        other => {
            let mut letters = other.chars();
            letters.next().map(|first| first.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
        }
    }
}

/// Season and episode, from "tt123:1:4".
fn number_of(video: &str) -> Option<(u32, u32)> {
    let mut words = video.rsplit(':');
    let (episode, season) = (words.next()?.parse::<u32>().ok()?, words.next()?.parse::<u32>().ok()?);
    (season < 500).then_some((season, episode))
}

/// "S1, E4" from "tt123:1:4".
pub fn part_of(video: &str) -> Option<String> {
    number_of(video).map(|(season, episode)| format!("S{season}, E{episode}"))
}

/// Back again: (1, 4) from "S1, E4 · 23 min left".
fn numbers_in(words: &str) -> Option<(u32, u32)> {
    let (season, rest) = words.strip_prefix('S')?.split_once(", E")?;
    let episode = rest.split(|c: char| !c.is_ascii_digit()).next()?;
    Some((season.parse().ok()?, episode.parse().ok()?))
}

/// Whether one episode comes right after the other: only then is it sure which one plays next.
fn follows(before: &str, video: &str) -> bool {
    match (number_of(before), number_of(video)) {
        (Some((s, e)), Some((season, episode))) => (season == s && episode == e + 1) || (season == s + 1 && episode == 1),
        _ => false,
    }
}

pub fn from_library(item: &LibraryItem) -> Item {
    let poster = item.poster.as_ref().map(ToString::to_string).unwrap_or_default();
    Item {
        kind: item.r#type.clone(),
        id: item.id.clone(),
        name: plain_name(&item.r#type, &item.name).into_owned(),
        card: poster.clone(),
        other: poster.clone(),
        back: or(hub(&item.id, "background"), poster),
        logo: hub(&item.id, "logo"),
        line: kind_name(&item.r#type),
        progress: if item.state.time_offset > 0 { share(item.state.time_offset, item.state.duration) } else { 0. },
        ..Item::default()
    }
}

pub fn going_on(item: &LibraryItem) -> Item {
    let part = item.state.video_id.as_deref().filter(|_| item.r#type != "movie").and_then(part_of);
    let left = (item.state.duration > 0).then(|| left(item.state.time_offset, item.state.duration));
    let sub = part.into_iter().chain(left).collect::<Vec<_>>().join(" · ");
    let from = from_library(item);
    Item { card: from.back.clone(), line: sub.clone(), sub, goes_on: true, ..from }
}

/// What is being watched, or was seen to its end until new episodes came: then the one after the last that was seen.
pub fn goes_on_with(tv: &core::Stremio, item: &Going) -> Item {
    let mut card = going_on(&item.library_item);
    card.chip = match item.notifications {
        0 => String::new(),
        1 => "New Episode".to_owned(),
        many => format!("{many} New Episodes"),
    };
    if item.library_item.state.time_offset == 0 {
        let last = item.library_item.state.video_id.as_deref().unwrap_or_default();
        let news = tv.ctx.notifications.items.get(&item.library_item.id);
        card.sub = news.and_then(|news| news.values().find(|one| follows(last, &one.video_id))).and_then(|one| part_of(&one.video_id)).unwrap_or_default();
        card.line.clone_from(&card.sub);
    }
    card
}

fn of_library(item: &LibraryItem) -> Option<MetaItemPreview> {
    serde_json::from_value(serde_json::json!({
        "id": item.id, "type": item.r#type, "name": item.name, "poster": item.poster, "posterShape": item.poster_shape,
    }))
    .ok()
}

/// A title as the core knows it: from the rows, the library, or only what the card says.
pub fn preview_of(item: &Item) -> Option<MetaItemPreview> {
    core::read(|tv| {
        [&tv.board, &tv.search, &tv.genre]
            .into_iter()
            .flat_map(|rows| rows.catalogs.iter().flatten())
            .filter_map(|page| page.content.as_ref()?.ready())
            .flatten()
            .find(|preview| preview.id == item.id)
            .cloned()
            .or_else(|| tv.ctx.library.items.get(&item.id).and_then(of_library))
    })
    .flatten()
    .or_else(|| {
        let poster = Some(&item.other).filter(|link| !link.is_empty());
        serde_json::from_value(serde_json::json!({"id": item.id, "type": item.kind, "name": item.name, "poster": poster})).ok()
    })
}

pub fn about(preview: &MetaItemPreview, first: Option<String>) -> String {
    let rating = preview.links.iter().find(|link| link.category == "imdb").map(|link| format!("★ {}", link.name));
    let genres: Vec<&str> = preview.links.iter().filter(|link| link.category == "Genres").take(2).map(|link| link.name.as_str()).collect();
    first
        .into_iter()
        .chain(Some(kind_name(&preview.r#type)))
        .chain((!genres.is_empty()).then(|| genres.join(", ")))
        .chain(preview.release_info.clone().filter(|word| !word.is_empty()))
        .chain(preview.runtime.as_deref().filter(|word| !word.is_empty()).map(crate::how_long::short))
        .chain(rating)
        .collect::<Vec<_>>()
        .join("  ·  ")
}

pub fn from_preview(preview: &MetaItemPreview) -> Item {
    let poster = preview.poster.as_ref().map(ToString::to_string).unwrap_or_default();
    let link = |link: &Option<url::Url>| link.as_ref().map(ToString::to_string).unwrap_or_default();
    Item {
        kind: preview.r#type.clone(),
        id: preview.id.clone(),
        name: plain_name(&preview.r#type, &preview.name).into_owned(),
        back: or(or(link(&preview.background), hub(&preview.id, "background")), poster.clone()),
        logo: or(link(&preview.logo), hub(&preview.id, "logo")),
        other: poster.clone(),
        card: poster,
        line: about(preview, None),
        words: stream_badges::clean(preview.description.as_deref().unwrap_or_default()),
        trailer: crate::trailer::of(preview).unwrap_or_default(),
        ..Item::default()
    }
}

/// The two letters of a language, whichever way it is written.
pub fn short(code: &str) -> &str {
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

pub fn language(code: &str) -> String {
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
        assert!(follows("tt123:1:3", "tt123:1:4") && follows("tt123:1:10", "tt123:2:1"));
        assert!(!follows("tt123:1:3", "tt123:1:10") && !follows("tt123:1:3", "tt123:0:3") && !follows("", "tt123:1:1"));
        assert_eq!(clock(3_723_000), "1:02:03");
        assert_eq!(clock(63_000), "1:03");
        assert_eq!(left(0, 4_320_000), "1 hr 12 min left");
        assert_eq!(short("dan"), short("da-DK"));
        assert_eq!(language("jpn"), "Japanese");
        assert_eq!(language(""), "Unknown");
        assert_eq!(hub("kitsu:12", "logo"), "");
    }
}
