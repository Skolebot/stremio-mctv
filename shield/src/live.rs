//! Live TV: what is on now, the guide of a day, and going from one channel to the next. (The channels themselves come from
//! `live_guide.rs`, which the PC app has as well.)

use crate::{
    app::{Item, Lean, Page, Tv, or},
    core,
    draw::{self, HEAD, SIDE, UNDER, WIDE, card, edge, lean, over, tag},
    env,
    home::upto,
    live_guide::{self as guide, Channel, FAVORITES, MORE, SPORTS, Show, Source},
    menu::{Entry, Grows, Is},
    pictures::{self, Size},
    play::Play,
    player::{self, Order},
    store,
    title::Film,
};
use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    sync::{
        LazyLock, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tvkit::*;

/// A programme's data gets old quickly.
const FRESH: Duration = Duration::from_secs(15 * 60);
/// A reminder comes so long before it begins; and if nobody was there, so long after it.
const BEFORE: chrono::Duration = chrono::Duration::seconds(75);
const LATE: chrono::Duration = chrono::Duration::minutes(10);
/// So many points of the screen for a minute in the guide.
const MINUTE: f32 = 9.6;
const LINE: f32 = 100.;
const NAMES: f32 = 290.;
const TOP: f32 = 432.;

// ------------------------------------------------------------ what is kept (as on the PC)

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Reminder {
    channel: String,
    kind: String,
    name: String,
    title: String,
    from: DateTime<Utc>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    #[serde(skip)]
    who: String,
    favorites: BTreeSet<String>,
    reminders: Vec<Reminder>,
}

static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(Mutex::default);
static THERE: AtomicBool = AtomicBool::new(false);

fn kept() -> MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn opened(who: &str) {
    let mut found: Kept = store::get(&format!("live-kept:{who}"));
    who.clone_into(&mut found.who);
    *kept() = found;
    after("remind", Duration::from_secs(20), Tv::remind);
    look_for_sources();
}

fn save() {
    let kept = kept();
    store::put(&format!("live-kept:{}", kept.who), &*kept);
}

fn is_favorite(channel: &str) -> bool {
    kept().favorites.contains(channel)
}

fn toggle_favorite(channel: &str) -> bool {
    let on = {
        let mut kept = kept();
        let gone = kept.favorites.remove(channel);
        if !gone {
            kept.favorites.insert(channel.to_owned());
        }
        !gone
    };
    save();
    on
}

fn is_reminded(channel: &str, from: DateTime<Utc>) -> bool {
    kept().reminders.iter().any(|reminder| reminder.channel == channel && reminder.from == from)
}

fn toggle_reminder(new: Reminder) -> bool {
    let on = {
        let mut kept = kept();
        let before = kept.reminders.len();
        kept.reminders.retain(|other| other.channel != new.channel || other.from != new.from);
        let on = kept.reminders.len() == before;
        if on {
            kept.reminders.push(new);
        }
        on
    };
    save();
    on
}

/// Takes out what is due, and what nobody was there for.
fn due(reminders: &mut Vec<Reminder>, now: DateTime<Utc>) -> Option<Reminder> {
    let (soon, later): (Vec<_>, Vec<_>) = reminders.drain(..).partition(|reminder| reminder.from - BEFORE <= now);
    *reminders = later;
    soon.into_iter().filter(|reminder| now - reminder.from < LATE).max_by_key(|reminder| reminder.from)
}

/// Whether an add-on has channels: then the sidebar has a place for them.
pub fn there() -> bool {
    THERE.load(Ordering::Relaxed)
}

pub fn look_for_sources() {
    let found = core::read(|tv| !guide::sources(&tv.ctx.profile.addons).is_empty()).unwrap_or(false);
    THERE.store(found, Ordering::Relaxed);
}

// ------------------------------------------------------------ the page

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Spot {
    #[default]
    Chips,
    Cards,
    Guide,
}

#[derive(Clone, Debug, PartialEq)]
enum Chip {
    /// What is on now, or the guide of a day.
    Guide,
    Source,
    Day,
    /// Empty: everything.
    Genre(String),
}

/// A row of cards: channels, or something that begins later on one of them.
#[derive(Clone, Debug, Default, PartialEq)]
struct Shelf {
    title: String,
    cards: Vec<Card>,
}

/// Which channel, and which of its programmes if it isn't the one that is on.
type Card = (usize, Option<usize>);

const ON_NOW: &str = "On Now";
const COMING: &str = "Sports Coming Up";
const MOST_NOW: usize = 40;
const MOST_COMING: usize = 24;

fn is_sporty(channel: &Channel, show: Option<&Show>) -> bool {
    match show.filter(|show| !show.genres.is_empty()) {
        Some(show) => guide::is_sport(&show.genres),
        None => guide::is_sport(&channel.genres),
    }
}

/// The rows where programmes are known: what is on, the sports to come, and every channel once, among its own kind.
fn with_programmes(channels: &[Channel], now: DateTime<Utc>, favourite: impl Fn(&str) -> bool) -> Vec<Shelf> {
    let all = || channels.iter().enumerate();
    let loved: Vec<Card> = all().filter(|(_, channel)| favourite(&channel.id)).map(|(i, _)| (i, None)).collect();
    let mut on: Vec<(bool, usize)> = all().filter_map(|(i, channel)| on_now(channel, now).map(|show| (!is_sporty(channel, Some(show)), i))).collect();
    on.sort_unstable();
    let mut coming: Vec<(DateTime<Utc>, usize, usize)> = all()
        .flat_map(|(i, channel)| channel.shows.iter().enumerate().filter(|(_, show)| show.from > now && is_sporty(channel, Some(show))).map(move |(s, show)| (show.from, i, s)))
        .collect();
    coming.sort_unstable();
    // (A repeat right after it is no news.)
    let mut had: Vec<(usize, &str)> = Vec::new();
    coming.retain(|(_, i, s)| {
        let one = (*i, channels[*i].shows[*s].title.as_str());
        let new = !had.contains(&one);
        had.push(one);
        new
    });
    let mut out = vec![
        Shelf { title: FAVORITES.to_owned(), cards: loved },
        Shelf { title: ON_NOW.to_owned(), cards: on.into_iter().take(MOST_NOW).map(|(_, i)| (i, None)).collect() },
        Shelf { title: COMING.to_owned(), cards: coming.into_iter().take(MOST_COMING).map(|(_, i, s)| (i, Some(s))).collect() },
    ];
    let mut kinds: Vec<Shelf> = Vec::new();
    for (i, channel) in all() {
        let kind = if is_sporty(channel, None) { SPORTS } else { channel.genres.first().map_or(MORE, String::as_str) };
        match kinds.iter_mut().find(|shelf| shelf.title == kind) {
            Some(shelf) => shelf.cards.push((i, None)),
            None => kinds.push(Shelf { title: kind.to_owned(), cards: vec![(i, None)] }),
        }
    }
    kinds.sort_by_key(|shelf| (shelf.title == MORE, shelf.title != SPORTS));
    out.extend(kinds);
    out
}

#[derive(Default)]
pub struct Live {
    sources: Vec<Source>,
    at: usize,
    genre: String,
    /// Days from today, in the guide.
    day: i64,
    channels: Vec<Channel>,
    shelves: Vec<Shelf>,
    loaded: Option<Instant>,
    loading: bool,
    failed: bool,
    /// Only the newest question's answer counts.
    asked: u64,
    guide: bool,
    spot: Spot,
    chip: usize,
    row: usize,
    cols: HashMap<String, usize>,
    line: usize,
    /// The time the remote is at in the guide.
    time: Option<DateTime<Utc>>,
    /// Which channels one goes through, and where in them one is.
    list: Vec<Channel>,
    on: usize,
    /// The one that is being opened.
    opening: String,
}

impl Live {
    fn source(&self) -> Option<&Source> {
        self.sources.get(self.at)
    }

    /// The add-on's name, and which of its lists it is only where there are several.
    fn source_name(&self, place: usize) -> String {
        let Some(name) = self.sources.get(place).map(|source| source.name.as_str()) else { return String::new() };
        let first = |name: &str| name.split(" · ").next().unwrap_or_default().to_owned();
        let addon = first(name);
        if self.sources.iter().filter(|other| first(&other.name) == addon).count() == 1 { addon } else { name.to_owned() }
    }

    fn chips(&self) -> Vec<Chip> {
        let mut all = Vec::new();
        if self.source().is_some_and(|source| source.guide) {
            all.push(Chip::Guide);
        }
        if self.guide {
            all.push(Chip::Day);
        }
        if self.sources.len() > 1 {
            all.push(Chip::Source);
        }
        let genres = guide::chips(self.source(), &self.channels);
        if !genres.is_empty() {
            if !self.source().is_some_and(|source| source.needs_genre) {
                all.push(Chip::Genre(String::new()));
            }
            all.extend(genres.into_iter().map(Chip::Genre));
        }
        all
    }

    /// (Both: the rows only say which channels they are of.)
    fn empty(&mut self) {
        self.channels.clear();
        self.shelves.clear();
    }

    fn col(&self) -> usize {
        self.shelves.get(self.row).and_then(|shelf| self.cols.get(&shelf.title)).copied().unwrap_or(0)
    }

    /// The card that the remote is on: its channel, and what begins on it later.
    fn chosen(&self) -> Option<(&Channel, Option<&Show>)> {
        let (place, show) = *self.shelves.get(self.row)?.cards.get(self.col())?;
        let channel = self.channels.get(place)?;
        Some((channel, show.and_then(|show| channel.shows.get(show))))
    }

    /// The page has gone up.
    pub fn is_deep(&self) -> bool {
        self.spot == Spot::Cards && self.row > 0
    }

    /// The channels of the guide: favourites first.
    fn lines(&self) -> Vec<usize> {
        let fits = |channel: &Channel| self.genre.is_empty() || self.source().is_some_and(|source| !source.genres.is_empty()) || guide::of_genre(channel, &self.genre);
        let mut all: Vec<usize> = (0..self.channels.len()).filter(|i| fits(&self.channels[*i])).collect();
        all.sort_by_key(|i| !is_favorite(&self.channels[*i].id));
        all
    }

    fn arrange(&mut self) {
        let genres = self.source().is_some_and(|source| !source.genres.is_empty());
        let plain = |shelf: guide::Shelf| Shelf { title: shelf.title, cards: shelf.channels.into_iter().map(|place| (place, None)).collect() };
        let shelves = if !self.genre.is_empty() && !genres {
            let of = (0..self.channels.len()).filter(|i| guide::of_genre(&self.channels[*i], &self.genre)).map(|i| (i, None)).collect();
            vec![Shelf { title: self.genre.clone(), cards: of }]
        } else if self.channels.iter().any(|channel| !channel.shows.is_empty()) {
            with_programmes(&self.channels, Utc::now(), is_favorite)
        } else {
            guide::shelves(&self.channels, is_favorite).into_iter().map(plain).collect()
        };
        // (Where the remote is, it stays, whatever came above it.)
        let on = self.shelves.get(self.row).map(|shelf| shelf.title.clone());
        self.shelves = shelves.into_iter().filter(|shelf| !shelf.cards.is_empty()).collect();
        self.row = on.and_then(|on| self.shelves.iter().position(|shelf| shelf.title == on)).unwrap_or(self.row).min(self.shelves.len().saturating_sub(1));
        for shelf in &self.shelves {
            if let Some(col) = self.cols.get_mut(&shelf.title) {
                *col = (*col).min(shelf.cards.len() - 1);
            }
        }
        if self.shelves.is_empty() {
            self.spot = Spot::Chips;
        }
    }

    pub fn is_old(&mut self) {
        self.loaded = None;
    }
}

fn on_now(channel: &Channel, now: DateTime<Utc>) -> Option<&Show> {
    channel.shows.iter().find(|show| show.from <= now && show.to > now)
}

fn times(show: &Show) -> String {
    format!("{} – {}", guide::clock(show.from), guide::clock(show.to))
}

/// How much of it is over.
fn done(show: &Show, now: DateTime<Utc>) -> f32 {
    ((now - show.from).num_seconds() as f32 / (show.to - show.from).num_seconds().max(1) as f32).clamp(0., 1.)
}

impl Tv {
    pub fn open_live(&mut self) {
        look_for_sources();
        let found = core::read(|tv| guide::sources(&tv.ctx.profile.addons)).unwrap_or_default();
        let live = &mut self.live;
        if live.sources != found {
            let before = live.sources.get(live.at).cloned();
            live.at = before.and_then(|before| found.iter().position(|source| *source == before)).unwrap_or(0);
            live.sources = found;
            live.genre.clear();
            live.empty();
            live.loaded = None;
        }
        live.opening.clear();
        live.spot = if live.shelves.is_empty() { Spot::Chips } else if live.guide { Spot::Guide } else { Spot::Cards };
        self.look_at_live();
    }

    /// The remote's play button.
    pub fn play_of_live(&mut self) {
        if matches!(self.live.spot, Spot::Cards | Spot::Guide) {
            self.press_live("ok");
        }
    }

    /// Asks for the channels anew if they were asked for too long ago.
    pub fn look_at_live(&mut self) {
        if self.live.loaded.is_none_or(|loaded| since(loaded) > FRESH) && !self.live.loading {
            self.load_live();
        }
    }

    /// The internet is back.
    pub fn live_again(&mut self) {
        if !self.live.loading {
            self.load_live();
        }
    }

    fn load_live(&mut self) {
        let live = &mut self.live;
        let Some(source) = live.source().cloned() else { return };
        live.asked += 1;
        live.loading = true;
        live.failed = false;
        let (asked, day, genre) = (live.asked, if live.guide { live.day } else { 0 }, guide::wanted_genre(&source, &live.genre));
        env::spawn(async move {
            let answer = guide::ask(&source, &genre, day).await.map(guide::tidy);
            crate::app::later(move |tv| {
                let live = &mut tv.live;
                if live.asked != asked {
                    return;
                }
                live.loading = false;
                match answer {
                    Ok(channels) => {
                        live.loaded = Some(now());
                        tracing::info!(channels = channels.len(), guide = source.guide, "live channels");
                        let first = live.channels.is_empty();
                        live.channels = channels;
                        live.arrange();
                        if first && !live.shelves.is_empty() && live.spot == Spot::Chips && tv.side.is_none() {
                            live.spot = if live.guide { Spot::Guide } else { Spot::Cards };
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, "the channels didn't come");
                        live.failed = live.channels.is_empty();
                    }
                }
            });
        });
        // (Programmes go on while the page is open.)
        after("live", FRESH, |tv: &mut Self| {
            if tv.page == Page::Rows && tv.tab == crate::app::Tab::Live {
                tv.load_live();
            }
        });
    }

    pub fn press_live(&mut self, key: &str) {
        match self.live.spot {
            Spot::Chips => self.press_live_chips(key),
            Spot::Cards => self.press_live_cards(key),
            Spot::Guide => self.press_guide(key),
        }
    }

    fn press_live_chips(&mut self, key: &str) {
        let chips = self.live.chips();
        let live = &mut self.live;
        live.chip = live.chip.min(chips.len().saturating_sub(1));
        match key {
            "left" if live.chip > 0 => live.chip -= 1,
            "right" => live.chip = (live.chip + 1).min(chips.len().saturating_sub(1)),
            "down" if live.guide && !live.lines().is_empty() => live.spot = Spot::Guide,
            "down" if !live.guide && !live.shelves.is_empty() => {
                live.spot = Spot::Cards;
                live.row = 0;
            }
            "ok" => match chips.get(live.chip) {
                Some(Chip::Guide) => {
                    live.guide = !live.guide;
                    live.time = None;
                    live.line = 0;
                    if live.day != 0 {
                        live.day = 0;
                        live.empty();
                        self.load_live();
                    }
                }
                Some(Chip::Day) => self.choose_day(),
                Some(Chip::Source) => self.choose_live_source(),
                Some(Chip::Genre(genre)) => {
                    live.genre.clone_from(genre);
                    (live.row, live.line) = (0, 0);
                    if live.source().is_some_and(|source| !source.genres.is_empty()) {
                        live.empty();
                        self.load_live();
                    } else {
                        live.arrange();
                    }
                }
                None => {}
            },
            "up" | "back" | "left" => self.open_side(),
            _ => {}
        }
    }

    fn choose_day(&mut self) {
        self.open_menu("", draw::spot(), Grows::Beside, |tv| {
            let now = tv.live.day;
            (-2..=6)
                .map(|day| {
                    Entry::new(guide::day_name(day), move |tv, _| {
                        tv.live.day = day;
                        tv.live.time = None;
                        tv.live.empty();
                        tv.load_live();
                    })
                    .is(Is::Chosen(day == now))
                })
                .collect()
        });
    }

    fn choose_live_source(&mut self) {
        self.open_menu("", draw::spot(), Grows::Beside, |tv| {
            tv.live
                .sources
                .iter()
                .enumerate()
                .map(|(place, _)| {
                    Entry::new(tv.live.source_name(place), move |tv, _| {
                        let live = &mut tv.live;
                        live.at = place;
                        live.genre.clear();
                        live.guide &= live.sources[place].guide;
                        (live.row, live.line, live.chip) = (0, 0, 0);
                        live.empty();
                        tv.load_live();
                    })
                    .is(Is::Chosen(place == tv.live.at))
                })
                .collect()
        });
    }

    fn press_live_cards(&mut self, key: &str) {
        let live = &mut self.live;
        let Some(shelf) = live.shelves.get(live.row) else { return self.open_side() };
        let (title, many, col) = (shelf.title.clone(), shelf.cards.len(), live.col());
        match key {
            "left" if col > 0 => {
                live.cols.insert(title, col - 1);
            }
            "right" => {
                live.cols.insert(title, (col + 1).min(many - 1));
            }
            "down" => live.row = (live.row + 1).min(live.shelves.len() - 1),
            "up" if live.row > 0 => live.row -= 1,
            "up" => live.spot = Spot::Chips,
            "back" if col > 3 => {
                live.cols.insert(title, 0);
            }
            "back" => {
                live.row = 0;
                live.spot = Spot::Chips;
            }
            "ok" => {
                let cards = shelf.cards.clone();
                match self.live.chosen().map(|(channel, show)| (channel.clone(), show.cloned())) {
                    // Not yet: a word when it begins.
                    Some((channel, Some(show))) if show.from > Utc::now() => self.remind_me(&channel, &show),
                    _ => {
                        let list = cards.iter().map(|(place, _)| self.live.channels[*place].clone()).collect();
                        self.watch(list, col, None);
                    }
                }
            }
            "left" => self.open_side(),
            _ => {}
        }
    }

    // ------------------------------------------------------------ the guide

    /// The programme the remote is on, in its line.
    fn in_guide(&self) -> Option<(&Channel, usize)> {
        let live = &self.live;
        let lines = live.lines();
        let channel = live.channels.get(*lines.get(live.line)?)?;
        let time = live.time.unwrap_or_else(Utc::now);
        let place = channel.shows.iter().position(|show| show.to > time).unwrap_or(channel.shows.len().saturating_sub(1));
        Some((channel, place))
    }

    fn press_guide(&mut self, key: &str) {
        let lines = self.live.lines();
        let Some((channel, place)) = self.in_guide() else {
            self.live.spot = Spot::Chips;
            return;
        };
        let at = |place: usize| channel.shows.get(place).map(|show| show.from.max(guide::window(self.live.day, Local::now()).0));
        let (before, next) = (place.checked_sub(1).and_then(at), at(place + 1));
        let (channel, show) = (channel.clone(), channel.shows.get(place).cloned());
        let live = &mut self.live;
        match key {
            "left" => match before {
                Some(time) => live.time = Some(time),
                None => self.open_side(),
            },
            "right" => {
                if let Some(time) = next {
                    live.time = Some(time);
                }
            }
            "down" => live.line = (live.line + 1).min(lines.len().saturating_sub(1)),
            "up" if live.line > 0 => live.line -= 1,
            "up" => live.spot = Spot::Chips,
            "back" => {
                live.line = 0;
                live.time = None;
                live.spot = Spot::Chips;
            }
            "ok" => {
                let now = Utc::now();
                match show {
                    // Not yet: a word when it begins.
                    Some(show) if show.from > now => self.remind_me(&channel, &show),
                    show => {
                        let list: Vec<Channel> = lines.iter().map(|place| live.channels[*place].clone()).collect();
                        let on = live.line;
                        // (Over already: the add-on may still have it.)
                        let old = show.filter(|show| show.to <= now && !show.id.is_empty()).map(|show| show.id);
                        self.watch(list, on, old);
                    }
                }
            }
            _ => {}
        }
    }

    fn remind_me(&mut self, channel: &Channel, show: &Show) {
        let on = toggle_reminder(Reminder { channel: channel.id.clone(), kind: channel.kind.clone(), name: channel.name.clone(), title: show.title.clone(), from: show.from });
        self.say(&if on { format!("We’ll remind you at {}", guide::clock(show.from)) } else { "Reminder removed".to_owned() });
    }

    /// Looks whether something begins that somebody wanted to know of.
    fn remind(&mut self) {
        after("remind", Duration::from_secs(20), Self::remind);
        let found = {
            let mut kept = kept();
            let before = kept.reminders.len();
            let found = due(&mut kept.reminders, Utc::now());
            if kept.reminders.len() == before {
                return;
            }
            found
        };
        save();
        let Some(found) = found else { return };
        if self.menu.is_some() || self.typing.is_some() || self.page == Page::Who || self.page == Page::SignIn {
            return self.say(&format!("“{}” is starting on {}", found.title, found.name));
        }
        let from = rect(W - 60., 40., 0., 0.);
        let title = format!("{} starts at {}", found.title, guide::clock(found.from));
        self.open_menu(&title, from, Grows::Beside, move |_| {
            let channel = Channel { id: found.channel.clone(), kind: found.kind.clone(), name: found.name.clone(), ..Channel::default() };
            vec![Entry::new(format!("Watch {}", found.name), move |tv, _| tv.watch(vec![channel.clone()], 0, None)).sign("play"), Entry::new("Not Now", |_, _| {})]
        });
    }

    pub fn live_held(&mut self) -> bool {
        let (channel, show, list, on) = match self.live.spot {
            Spot::Chips => return false,
            Spot::Cards => {
                let live = &self.live;
                let Some((channel, show)) = live.chosen().map(|(channel, show)| (channel.clone(), show.cloned())) else { return false };
                let list: Vec<Channel> = live.shelves[live.row].cards.iter().map(|(place, _)| live.channels[*place].clone()).collect();
                (channel, show, list, live.col())
            }
            Spot::Guide => {
                let Some((channel, place)) = self.in_guide() else { return false };
                let list: Vec<Channel> = self.live.lines().iter().map(|place| self.live.channels[*place].clone()).collect();
                (channel.clone(), channel.shows.get(place).cloned(), list, self.live.line)
            }
        };
        let title = channel.name.clone();
        self.open_menu(&title, draw::spot(), Grows::Beside, move |_| {
            let loved = is_favorite(&channel.id);
            let (id, list) = (channel.id.clone(), list.clone());
            let mut rows = vec![
                Entry::new("Watch", move |tv, _| tv.watch(list.clone(), on, None)).sign("play"),
                Entry::new(if loved { "Remove from Favorites" } else { "Add to Favorites" }, move |tv, _| {
                    let on = toggle_favorite(&id);
                    tv.live.arrange();
                    tv.say(if on { "Added to Favorites" } else { "Removed from Favorites" });
                })
                .sign("star"),
            ];
            if let Some(show) = show.clone().filter(|show| show.from > Utc::now()) {
                let channel = channel.clone();
                rows.push(Entry::new(if is_reminded(&channel.id, show.from) { "Don’t Remind Me" } else { "Remind Me" }, move |tv, _| tv.remind_me(&channel, &show)).sign("bell"));
            }
            rows
        });
        true
    }

    // ------------------------------------------------------------ watching

    /// A channel from the library or from a search.
    pub fn watch_item(&mut self, item: &Item) {
        let logo = or(item.logo.clone(), item.other.clone());
        let channel = Channel { id: item.id.clone(), kind: item.kind.clone(), name: item.name.clone(), own_logo: !logo.is_empty(), logo, ..Channel::default() };
        self.say(&format!("Opening {}…", item.name));
        self.watch(vec![channel], 0, None);
    }

    fn watch(&mut self, list: Vec<Channel>, on: usize, video: Option<String>) {
        let Some(channel) = list.get(on).cloned() else { return };
        self.live.list = list;
        self.live.on = on;
        self.live.opening.clone_from(&channel.id);
        let logo = if channel.own_logo { channel.logo.clone() } else { String::new() };
        let show = on_now(&channel, Utc::now()).filter(|_| video.is_none());
        let video = video.unwrap_or_else(|| channel.id.clone());
        self.stop_trailer();
        self.film = Film {
            kind: channel.kind.clone(),
            id: channel.id.clone(),
            name: channel.name.clone(),
            back: show.map(|show| show.picture.clone()).unwrap_or_default(),
            logo,
            line: show.map(|show| format!("{}  ·  {}", show.title, times(show))).unwrap_or_else(|| channel.country.clone()),
            words: show.map(|show| show.text.clone()).unwrap_or_default(),
            video: video.clone(),
            answered: true,
            ..Film::default()
        };
        self.sources.clear();
        self.tried.clear();
        self.sources_for.clone_from(&video);
        if self.page == Page::Playing {
            player::tell(Order::Stop);
            self.play = Play::for_channel();
        }
        self.auto = Some(now());
        core::load_film(&channel.kind, &channel.id, Some(&video));
        self.wait_to_play();
    }

    /// The next channel, or the one before.
    pub fn zap(&mut self, by: isize) {
        let many = self.live.list.len();
        if many < 2 {
            return;
        }
        let to = (self.live.on as isize + by).rem_euclid(many as isize) as usize;
        self.zap_to(to);
    }

    pub fn zap_to(&mut self, to: usize) {
        if to == self.live.on {
            return;
        }
        let list = std::mem::take(&mut self.live.list);
        self.watch(list, to, None);
    }

    /// The channels around the one that plays, and which it is.
    pub fn live_around(&self) -> (&[Channel], usize) {
        (&self.live.list, self.live.on)
    }

    /// What is on: how much of it is over, and from when to when.
    pub fn live_now(&self) -> Option<(f32, String, String)> {
        let now = Utc::now();
        let show = on_now(self.live.list.get(self.live.on)?, now)?;
        Some((done(show, now), guide::clock(show.from), guide::clock(show.to)))
    }

    pub fn live_title(&self) -> String {
        self.live.list.get(self.live.on).and_then(|channel| on_now(channel, Utc::now())).map(|show| show.title.clone()).unwrap_or_default()
    }
}

// ------------------------------------------------------------------------------- how it looks

/// A channel's sign in the middle of a card, or its name in large letters.
fn sign(g: &mut Gfx, channel: &Channel, to: Rect, k: f32, tilt: (f32, f32), most: (f32, f32)) {
    if channel.own_logo
        && let Some((tex, there)) = pictures::get(g, &channel.logo, Size::Mark)
    {
        let s = (most.0 / tex.w as f32).min(most.1 / tex.h as f32) * k;
        let (w, h) = (tex.w as f32 * s, tex.h as f32 * s);
        g.picture(&tex, rect(to.cx() - w / 2., to.cy() - h / 2., w, h), Look { tint: white(there), tilt, ..Default::default() });
        return;
    }
    let size = if channel.name.chars().count() > 16 { 32. } else { 40. };
    g.text_at(&channel.name, to.cx(), to.cy(), font(size, 700).center().within(most.0 + 100., 2), k, tilt, (to.cx(), to.cy()));
}

/// `later`: what begins on it, if that is what the card is about. `where_`: the country, where a row has several.
#[allow(clippy::too_many_arguments)]
fn channel_card(g: &mut Gfx, which: usize, to: Rect, on: bool, from: Lean, channel: &Channel, later: Option<&Show>, where_: &str, now: DateTime<Utc>, opening: bool) {
    let show = later.or_else(|| on_now(channel, now));
    let picture = show.map_or("", |show| show.picture.as_str());
    if picture.is_empty() {
        let lift = g.spring("lift", which, if on { 1. } else { 0. }, 2.6, 0.72);
        let press = g.glide("press", 0, 0., 5.) * if on { 1. } else { 0. };
        let tilt = lean(g, which, on, from);
        let k = 1. + 0.085 * lift - 0.05 * press;
        let at = to.times(k);
        if on {
            draw::set_spot(at);
        }
        g.shadow(at.moved(0., 24. * lift), 24. * k, 70., 0.5 * lift.max(0.));
        // (A dark sign needs a light card.)
        let light = channel.own_logo && pictures::dark(&channel.logo);
        let ground = if light { [0.80, 0.80, 0.83, 1.] } else { mix([0.16, 0.165, 0.19, 1.], [0.23, 0.235, 0.27, 1.], lift.clamp(0., 1.)) };
        g.tilted_rect(at, 24. * k, ground, tilt);
        let middle = if show.is_some() { at.moved(0., -34. * k) } else { at };
        sign(g, channel, middle, k, tilt, (210., if show.is_some() { 84. } else { 112. }));
        if let Some(show) = show {
            words(g, at, k, tilt, to.w, show, later.map(|_| channel), now, light);
        } else {
            let face = font(21., 700).color(if light { black(0.5) } else { white(0.55) });
            g.text_at(&channel.quality, at.x + at.w - 20. * k, at.y + 28. * k, face.right(), k, tilt, (at.cx(), at.cy()));
            g.text_at(where_, at.x + 22. * k, at.y + at.h - 28. * k, font(21., 600).within(to.w - 44., 1).color(if light { black(0.5) } else { white(0.55) }), k, tilt, (at.cx(), at.cy()));
        }
        if opening {
            draw::busy(g, at.cx(), at.y + at.h - 50.);
        }
        return;
    }
    let (at, k, tilt) = card(g, which, to, on, from, draw::Card { veiled: false, link: picture, other: picture, size: Size::Wide, radius: 24., grow: 1.085 }, 0.85);
    if let Some(show) = show {
        words(g, at, k, tilt, to.w, show, Some(channel), now, false);
    }
    if opening {
        draw::busy(g, at.cx(), at.cy());
    }
}

/// What is on, or what will be, on its card. `named`: with the channel's name at the top.
#[allow(clippy::too_many_arguments)]
fn words(g: &mut Gfx, at: Rect, k: f32, tilt: (f32, f32), wide: f32, show: &Show, named: Option<&Channel>, now: DateTime<Utc>, light: bool) {
    let middle = (at.cx(), at.cy());
    let ink = if light { INK } else { WHITE };
    if let Some(channel) = named {
        tag(g, &channel.name, at.x + 18. * k, at.y + 18. * k, k, 1.);
    }
    // (Where there is a picture there is room for two lines.)
    let face = font(26., 700).within(wide - 44., if named.is_some() { 2 } else { 1 }).color(ink);
    let more = (g.lines(&show.title, face) as f32 - 1.) * 32.;
    g.text_at(&show.title, at.x + 22. * k, at.y + at.h - (70. + more) * k, face, k, tilt, middle);
    let y = at.y + at.h - 32. * k;
    let small = font(22., 600).color(fade(ink, 0.8));
    if show.from > now {
        g.text_at(&times(show), at.x + 22. * k, y, small, k, tilt, middle);
        if named.is_some_and(|channel| is_reminded(&channel.id, show.from)) {
            g.sign("bell", at.x + at.w - 36. * k, y, 28. * k, ink);
        }
        return;
    }
    g.tilted_rect(rect(at.x + 22. * k, y - 3. * k, 90. * k, 6. * k), 3., fade(ink, 0.3), tilt);
    g.tilted_rect(rect(at.x + 22. * k, y - 3. * k, (90. * done(show, now)).max(6.) * k, 6. * k), 3., ink, tilt);
    g.text_at(&guide::remaining((show.to - now).num_minutes()), at.x + 126. * k, y, small, k, tilt, middle);
}

pub fn draw(tv: &mut Tv, g: &mut Gfx) {
    g.gradient(rect(0., 0., W, H), 0., [0.09, 0.10, 0.13, 1.], [0.03, 0.03, 0.04, 1.], (0., 1.));
    let live = &tv.live;
    let time = Utc::now();
    let guide_there = g.glide("guide", 0, if live.guide { 1. } else { 0. }, 2.2);
    if guide_there > 0.5 {
        draw_guide(tv, g, time, (guide_there - 0.5) * 2.);
        chips(tv, g, 49., (guide_there - 0.5) * 2.);
        return;
    }
    let there = 1. - guide_there * 2.;
    let height = UNDER + WIDE.1 + 82.;
    let first = 162.;
    let in_cards = live.spot == Spot::Cards;
    let end = (first + live.shelves.len() as f32 * height - H).max(0.);
    let wanted = if in_cards && live.row > 0 { upto(first + live.row as f32 * height).min(end) } else { 0. };
    let up = g.glide("live scroll", 0, wanted, 1.9);
    let from = tv.lean;
    for (r, shelf) in live.shelves.iter().enumerate() {
        let y = first + r as f32 * height - up + 26. * (1. - there);
        if !(-height..H + 20.).contains(&y) {
            continue;
        }
        let here = in_cards && r == live.row && tv.side.is_none();
        let mark = hash(&shelf.title) ^ 33;
        let room = g.glide("room", mark, if here { 1. } else { 0. }, 2.4);
        let head = y + 22. - 14. * room;
        g.text(&shelf.title, SIDE, head, HEAD.color(white(there * edge(head))));
        let col = live.cols.get(&shelf.title).copied().unwrap_or(0);
        let size @ (w, h, gap) = WIDE;
        let slide = draw::slide(g, mark, col, shelf.cards.len(), size, 1);
        let mixed = [SPORTS, FAVORITES, MORE].contains(&shelf.title.as_str());
        // (Hundreds of channels in a row: only those in sight.)
        let from_c = (((slide - SIDE - w) / (w + gap)).floor().max(0.)) as usize;
        let to_c = (from_c + 7).min(shelf.cards.len());
        for c in (from_c..to_c).filter(|c| *c != col).chain(Some(col).filter(|c| *c < shelf.cards.len())) {
            let to = rect(SIDE + c as f32 * (w + gap) - slide, y + UNDER, w, h);
            if to.x > W + 60. || to.x + w < -60. {
                continue;
            }
            let (place, show) = shelf.cards[c];
            let channel = &live.channels[place];
            let show = show.and_then(|show| channel.shows.get(show));
            let opening = live.opening == channel.id && tv.auto.is_some();
            let which = hash(&channel.id) ^ mark ^ show.map_or(0, |show| show.from.timestamp() as usize);
            channel_card(g, which, to, here && c == col, from, channel, show, if mixed { &channel.country } else { "" }, time, opening);
        }
    }
    if live.loading && live.shelves.is_empty() {
        for r in 0..3 {
            draw::waiting_row(g, first + r as f32 * height, WIDE, there);
        }
    }
    nothing(live, g);
    chips(tv, g, 49. - up, there);
}

fn nothing(live: &Live, g: &mut Gfx) {
    let words = if live.sources.is_empty() {
        "None of your add-ons has TV channels."
    } else if live.failed {
        if crate::online::gone() { "You’re not connected to the internet. Trying again…" } else { "Channels couldn’t be loaded. Open this page again to retry." }
    } else if !live.loading && live.shelves.is_empty() {
        "Nothing here right now."
    } else {
        return;
    };
    g.text(words, W / 2., 580., font(33., 500).center().within(1000., 2).color(white(0.62)));
}

fn chips(tv: &Tv, g: &mut Gfx, y: f32, there: f32) {
    let live = &tv.live;
    let chips = live.chips();
    if chips.is_empty() || y < -100. {
        return;
    }
    let face = font(28., 700);
    let shown: Vec<(String, &'static str, bool)> = chips
        .iter()
        .map(|chip| match chip {
            Chip::Guide => (if live.guide { "On Now" } else { "Guide" }.to_owned(), if live.guide { "live" } else { "grid" }, false),
            Chip::Day => (guide::day_name(live.day), "down", false),
            Chip::Source => (live.source_name(live.at), "down", false),
            Chip::Genre(genre) => (if genre.is_empty() { "All".to_owned() } else { genre.clone() }, if genre == SPORTS || genre == FAVORITES { "star" } else { "" }, *genre == live.genre),
        })
        .collect();
    let widths: Vec<f32> = shown.iter().map(|(name, sign, _)| g.wide(name, face).min(420.) + if sign.is_empty() { 60. } else { 98. }).collect();
    let gap = 16.;
    let whole: f32 = widths.iter().sum::<f32>() + gap * (widths.len() - 1) as f32;
    let at = live.chip.min(chips.len() - 1);
    let to_here: f32 = widths[..at].iter().map(|w| w + gap).sum();
    let room = W - 2. * SIDE - 190.;
    let from = ((W - whole) / 2.).max(SIDE + 246.);
    let mut x = from - g.glide("live chips", 0, (to_here - 800.).clamp(0., (whole - room).max(0.)), 2.4);
    let on = live.spot == Spot::Chips && tv.side.is_none();
    g.look();
    for (i, ((name, sign, chosen), wide)) in shown.iter().zip(&widths).enumerate() {
        let lit = g.spring("live chip", i, if on && i == at { 1. } else { 0. }, 3.2, 0.78);
        let press = g.glide("press", 0, 0., 5.) * if on && i == at { 1. } else { 0. };
        let to = rect(x, y, *wide, 64.).times(1. + 0.05 * lit - 0.04 * press);
        if on && i == at {
            draw::set_spot(to);
        }
        if lit > 0.02 {
            g.shadow(to.moved(0., 10. * lit), 32., 34., 0.28 * lit * there);
        }
        g.glass(to, Glass { cover: white(if *chosen { 0.22 + 0.72 * lit.clamp(0., 1.) } else { 0.94 * lit.clamp(0., 1.) }), alpha: there, ..Default::default() });
        let ink = fade(mix(WHITE, INK, lit.clamp(0., 1.)), there);
        let mut left = to.x + 30.;
        if *sign == "down" {
            g.sign(sign, to.x + to.w - 40., to.cy(), 24., fade(ink, 0.7));
        } else if !sign.is_empty() {
            g.sign(sign, left + 12., to.cy(), 28., ink);
            left += 38.;
        }
        g.text(name, left, to.cy(), face.within(420., 1).color(ink));
        x += wide + gap;
    }
}

fn draw_guide(tv: &Tv, g: &mut Gfx, now: DateTime<Utc>, there: f32) {
    let live = &tv.live;
    let lines = live.lines();
    let (start, end) = guide::window(live.day, Local::now());
    let minutes = |time: DateTime<Utc>| (time - start).num_seconds() as f32 / 60.;
    if live.loading && lines.is_empty() {
        draw::busy(g, W / 2., 640.);
    }
    let Some((channel, place)) = tv.in_guide() else { return nothing(live, g) };
    let chosen = channel.shows.get(place);
    // What it is.
    let y = 200.;
    let name = chosen.map_or(channel.name.as_str(), |show| show.title.as_str());
    if let Some(show) = chosen.filter(|show| !show.picture.is_empty()) {
        let to = rect(W - SIDE - 348., 164., 348., 196.);
        if let Some((tex, come)) = pictures::get(g, &show.picture, Size::Wide) {
            g.shadow(to.moved(0., 16.), 22., 50., 0.4 * there);
            g.picture(&tex, to, Look { radius: 22., tint: white(come * there), part: Gfx::cover(&tex, to), ..Default::default() });
        }
    }
    g.text(name, SIDE, y, font(46., 700).within(1280., 1).color(white(there)));
    let facts = chosen.map_or_else(|| channel.name.clone(), |show| [channel.name.clone(), times(show), show.genres.first().cloned().unwrap_or_default()].into_iter().filter(|word| !word.is_empty()).collect::<Vec<_>>().join("  ·  "));
    g.text(&facts, SIDE, y + 50., font(27., 600).color(white(0.78 * there)));
    if let Some(show) = chosen {
        g.text(&show.text, SIDE, y + 96., font(26., 500).within(1280., 2).color(white(0.66 * there)));
    }
    // The time.
    let left = SIDE + NAMES;
    let at = chosen.map_or(0., |show| minutes(show.from).max(0.));
    let most = minutes(end) - (W - left) / MINUTE;
    let slide = g.glide("guide x", live.day as usize, (at - 34.).clamp(0., most.max(0.)), 2.2);
    let x = |minute: f32| left + (minute - slide) * MINUTE;
    let down = g.glide("guide y", 0, (live.line as f32 - 2.).clamp(0., (lines.len() as f32 - 6.).max(0.)) * LINE, 2.2);
    g.clip(Some(rect(left - 4., TOP - 60., W, 60.)));
    let offset = (30 - i64::from(chrono::Timelike::minute(&start.with_timezone(&Local))) % 30) % 30;
    let first = ((slide - offset as f32) / 30.).floor().max(0.) as i64;
    for i in first..first + 8 {
        let minute = offset + i * 30;
        let time = start + chrono::Duration::minutes(minute);
        // (One that slides out on the left fades, instead of being cut through.)
        let x = x(minute as f32);
        g.text(&guide::clock(time), x, TOP - 28., font(24., 600).color(white(0.6 * there * ((x - left + 26.) / 26.).clamp(0., 1.))));
    }
    g.clip(Some(rect(0., TOP - 6., W, H - TOP + 6.)));
    for (l, place_of) in lines.iter().enumerate() {
        let y = TOP + l as f32 * LINE - down;
        if !(TOP - LINE..H).contains(&y) {
            continue;
        }
        let channel = &live.channels[*place_of];
        let here = live.line == l && live.spot == Spot::Guide && tv.side.is_none();
        // Its programmes, between the names and the right edge.
        for (p, show) in channel.shows.iter().enumerate() {
            let (from, to) = (x(minutes(show.from).max(0.)), x(minutes(show.to)));
            if to < left || from > W {
                continue;
            }
            let from = from.max(left);
            let cell = rect(from + 3., y + 3., (to - from - 6.).max(8.), LINE - 8.);
            let on = here && p == place;
            let lit = g.glide("cell", hash(&channel.id) ^ show.from.timestamp() as usize, if on { 1. } else { 0. }, 4.);
            let running = show.from <= now && show.to > now;
            let past = show.to <= now;
            if on {
                draw::set_spot(cell);
            }
            if lit > 0.02 {
                g.shadow(cell.moved(0., 8. * lit), 18., 34., 0.32 * lit * there);
            }
            g.rect(cell, 18., fade(mix(white(if running { 0.17 } else { 0.08 }), white(0.96), lit), there));
            if running {
                // How much of it is over.
                g.rect(rect(cell.x, cell.y, (x(minutes(now)) - cell.x).clamp(0., cell.w), cell.h), 18., white(0.07 * (1. - lit) * there));
            }
            let ink = fade(mix(white(if past { 0.45 } else { 1. }), INK, lit), there);
            if cell.w > 70. {
                let bell = is_reminded(&channel.id, show.from);
                if bell {
                    g.sign("bell", cell.x + cell.w - 26., cell.y + 26., 24., ink);
                }
                g.text(&show.title, cell.x + 18., cell.y + 32., font(25., 700).within(cell.w - if bell { 60. } else { 30. }, 1).color(ink));
                let time = if cell.w < 190. { guide::clock(show.from) } else { times(show) };
                g.text(&time, cell.x + 18., cell.y + 65., font(22., 600).within(cell.w - 30., 1).color(fade(ink, 0.6)));
            }
        }
        // (Over what slides below it.)
        g.rect(rect(0., y, left - 6., LINE), 0., [0.055, 0.06, 0.08, there]);
        let name = rect(SIDE, y + 3., NAMES - 20., LINE - 8.);
        if channel.own_logo
            && let Some((tex, come)) = pictures::get(g, &channel.logo, Size::Mark)
        {
            // (Its sign says enough; its name is over the guide as soon as one is on it.)
            let k = g.glide("guide sign", hash(&channel.id), if here { 1. } else { 0. }, 4.);
            let s = (190. / tex.w as f32).min(58. / tex.h as f32) * (1. + 0.08 * k);
            let (w, h) = (tex.w as f32 * s, tex.h as f32 * s);
            g.picture(&tex, rect(name.x, name.cy() - h / 2., w, h), Look { tint: white(come * there), ..Default::default() });
        } else {
            g.text(&channel.name, name.x, name.cy(), font(25., 700).within(name.w - 10., 2).color(white((if here { 1. } else { 0.78 }) * there)));
        }
        if is_favorite(&channel.id) {
            g.sign("star", SIDE - 24., name.cy(), 20., [1., 0.80, 0.28, there]);
        }
    }
    if live.day == 0 {
        let x = x(minutes(now));
        if x > left {
            g.rect(rect(x - 1.5, TOP - 6., 3., H), 0., [0.95, 0.26, 0.24, 0.9 * there]);
        }
    }
    g.clip(None);
}

/// The channels around this one, under the line of the player.
pub fn around(tv: &Tv, g: &mut Gfx, top: f32, there: f32, col: usize) {
    let (list, on) = tv.live_around();
    let size @ (w, h, gap) = (330., 186., 34.);
    let at = if col == usize::MAX { on } else { col };
    let slide = draw::slide(g, 73, at, list.len(), size, 1);
    let now = Utc::now();
    let near = at.saturating_sub(6)..(at + 8).min(list.len());
    for c in over(list.len(), at).filter(|c| near.contains(c)) {
        let to = rect(SIDE + c as f32 * (w + gap) - slide, top + 6., w, h);
        if to.x > W + 40. || to.x + w < -40. || there < 0.05 {
            continue;
        }
        channel_card(g, hash(&list[c].id) ^ 73, to, c == col, tv.lean, &list[c], None, "", now, false);
        if c == on {
            g.text("Now Playing", to.x + 2., to.y + h + 34., font(22., 600).color(white(0.6 * there)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reminder_comes_just_before_and_only_once() {
        let now = Utc::now();
        let one = |title: &str, minutes: i64| Reminder { channel: "a".into(), kind: "tv".into(), name: "A".into(), title: title.into(), from: now + chrono::Duration::minutes(minutes) };
        let mut all = vec![one("long ago", -90), one("now", 1), one("later", 30)];
        assert_eq!(due(&mut all, now).map(|reminder| reminder.title).as_deref(), Some("now"));
        assert_eq!(all.len(), 1);
        assert_eq!(due(&mut all, now), None);
    }

    #[test]
    fn rows_where_programmes_are_known() {
        let now = Utc::now();
        let show = |title: &str, genre: &str, from: i64| Show { id: String::new(), title: title.into(), text: String::new(), picture: String::new(), genres: vec![genre.into()], from: now + chrono::Duration::minutes(from), to: now + chrono::Duration::minutes(from + 60) };
        let channel = |id: &str, genres: &[&str], shows: Vec<Show>| Channel { id: id.into(), genres: genres.iter().map(|genre| (*genre).to_owned()).collect(), shows, ..Channel::default() };
        let all = [
            channel("news", &["News"], vec![show("Report", "News", -10), show("Tennis Special", "Tennis", 90)]),
            channel("arena", &["Football", "Tennis"], vec![show("Final", "Football", -30), show("Cup", "Football", 60), show("Cup", "Football", 120)]),
            channel("quiet", &[], vec![]),
        ];
        let rows: Vec<(String, Vec<Card>)> = with_programmes(&all, now, |id| id == "quiet").into_iter().map(|shelf| (shelf.title, shelf.cards)).collect();
        let row = |title: &str, cards: &[Card]| (title.to_owned(), cards.to_vec());
        assert_eq!(rows, [row(FAVORITES, &[(2, None)]), row(ON_NOW, &[(1, None), (0, None)]), row(COMING, &[(1, Some(1)), (0, Some(1))]), row(SPORTS, &[(1, None)]), row("News", &[(0, None)]), row(MORE, &[(2, None)])]);
    }

    #[test]
    fn how_much_is_over() {
        let now = Utc::now();
        let show = Show { id: String::new(), title: "x".into(), text: String::new(), picture: String::new(), genres: vec![], from: now - chrono::Duration::minutes(15), to: now + chrono::Duration::minutes(45) };
        assert!((done(&show, now) - 0.25).abs() < 0.001);
        assert!(on_now(&Channel { shows: vec![show], ..Channel::default() }, now).is_some());
    }
}
