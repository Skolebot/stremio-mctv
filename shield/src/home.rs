//! Home, Films and Series: a big picture at the top, and rows of cards below it. The rows of a genre and of a search are
//! made of the same.

use crate::{
    app::{Friend, Item, Lean, Page, Tab, Tv, Zone, from_preview, goes_on_with, hub, kind_name},
    core::{self, StremioField as Field},
    draw::{self, HEAD, SIDE, TALL, UNDER, WIDE, ambient, backdrop, busy, button, button_wide, card, edge, face, going, named, over, poster, progress, slide, stars, title},
    pictures::{self, Size},
    play::is_live,
    rows_order,
};
use chrono::{DateTime, Local, NaiveDate, NaiveTime, Utc};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use stremio_core::{
    models::{catalogs_with_extra::CatalogsWithExtra, common::Loadable},
    runtime::msg::Action,
    types::addon::Descriptor,
};
use tvkit::*;

const TURN: Duration = Duration::from_secs(9);
/// So long rows that are asked for once more stay as they were.
const HOLD: Duration = Duration::from_secs(4);
const GENRE: (f32, f32, f32) = (410., 190., 40.);
/// The first row under the big picture.
const FIRST: f32 = 850.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// What is being watched.
    Wide,
    Tall,
    /// The best known first, with their numbers.
    Numbers,
    /// What friends liked, and who.
    Friends,
    Genres,
    /// Genres as well, in a page of them: row under row.
    Tiles,
}

impl Shape {
    /// How wide and high a card is, and how much is between two.
    pub fn card(self) -> (f32, f32, f32) {
        match self {
            Self::Wide => WIDE,
            Self::Genres | Self::Tiles => GENRE,
            _ => TALL,
        }
    }
    /// From one row's top to the next one's.
    pub fn height(self) -> f32 {
        let below = match self {
            // (Only the first has a heading.)
            Self::Tiles => 40. - UNDER,
            Self::Wide | Self::Genres => 88.,
            Self::Tall => 98.,
            Self::Numbers => 158.,
            Self::Friends => 148.,
        };
        UNDER + self.card().1 + below
    }
    fn picture(self) -> Size {
        if matches!(self, Self::Wide | Self::Genres | Self::Tiles) { Size::Wide } else { Size::Poster }
    }
}

pub struct Line {
    pub title: String,
    pub shape: Shape,
    pub items: Vec<Item>,
    pub col: usize,
}

type Row = (String, Shape, Vec<Item>);

/// What rows are made of.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Of {
    /// The account's own, in the order and by the names it has for them.
    Ours,
    Genre,
    /// What was found for a word: a row is named after what is in it.
    Found,
}

pub struct Home {
    pub zone: Zone,
    pub button: usize,
    /// The banner is on the screen and nothing over it.
    seen: bool,
    pub featured: Vec<Item>,
    pub turn: usize,
    pub turned: Instant,
    pub lines: Vec<Line>,
    pub row: usize,
    pub asked_rows: usize,
    asking_again: bool,
    /// Nothing came at all, and it is being asked for again.
    cut_off: bool,
    /// The same rows are asked for once more: they stay as they are until then.
    hold: Option<Instant>,
    /// The big ones at the top may be others too, the next time.
    renew: bool,
    pub busy: bool,
    pub empty: &'static str,
    /// Which genre is open, and from which page.
    pub genre: String,
    pub genre_from: Tab,
}

impl Default for Home {
    fn default() -> Self {
        Self {
            zone: Zone::Top,
            button: 0,
            seen: false,
            featured: vec![],
            turn: 0,
            turned: now(),
            lines: vec![],
            row: 0,
            asked_rows: 0,
            asking_again: false,
            cut_off: false,
            hold: None,
            renew: false,
            busy: true,
            empty: "",
            genre: String::new(),
            genre_from: Tab::Home,
        }
    }
}

impl Tv {
    pub fn has_hero(&self) -> bool {
        matches!(self.tab, Tab::Home | Tab::Films | Tab::Series)
    }

    pub fn hero(&self) -> Option<&Item> {
        self.home.featured.get(self.home.turn)
    }

    fn turning(&self) -> bool {
        self.page == Page::Rows && self.has_hero() && self.home.zone == Zone::Top && self.side.is_none() && self.menu.is_none() && self.home.featured.len() > 1 && !self.trailer_plays()
    }

    pub fn home_rest(&self) -> Option<Duration> {
        self.turning().then(|| TURN.saturating_sub(since(self.home.turned)).max(Duration::from_millis(50)))
    }

    /// The next of the big ones, by itself.
    pub fn turn_by_itself(&mut self) {
        // (Back in view after something else: the time begins anew.)
        let seen = self.turning();
        if seen && !self.home.seen {
            self.home.turned = now();
        }
        self.home.seen = seen;
        let gone = since(self.home.turned);
        if seen && gone >= TURN {
            // (Not before its picture has come, unless that takes for ever.)
            let next = self.home.featured.get((self.home.turn + 1) % self.home.featured.len());
            if gone > TURN * 2 || next.is_none_or(|next| !pictures::on_its_way(&next.back, Size::Full)) {
                self.turn_on();
            }
        }
    }

    pub fn turn_on(&mut self) {
        if self.home.featured.len() > 1 {
            self.turn_to((self.home.turn + 1) % self.home.featured.len());
        }
    }

    fn turn_to(&mut self, to: usize) {
        let home = &mut self.home;
        home.turn = to;
        home.turned = now();
        if let Some(next) = home.featured.get((to + 1) % home.featured.len().max(1)) {
            pictures::soon(&next.back, Size::Full);
            pictures::soon(&next.logo, Size::Logo);
        }
    }

    /// Another page: nothing of this one's rows stays.
    pub fn leave_rows(&mut self) {
        let home = &mut self.home;
        (home.row, home.button, home.turn) = (0, 0, 0);
        home.lines.clear();
        home.featured.clear();
        home.busy = true;
        home.empty = "";
    }

    /// The add-ons say something else than the last time. Their rows are filled anew once nobody is in them: nothing
    /// moves away under somebody's hands.
    pub fn rows_are_new(&mut self) {
        after("news", Duration::from_millis(700), Self::take_new_rows);
    }

    fn take_new_rows(&mut self) {
        if self.page == Page::Rows && self.home.zone == Zone::Rows {
            return after("news", Duration::from_secs(5), Self::take_new_rows);
        }
        // (Nobody has seen Home yet: the large ones at the top can be others too.)
        self.home.renew |= self.page == Page::Who || self.opening;
        self.rows_again();
    }

    /// All rows once more, those too that didn't come. What is there already comes from the disk.
    pub fn rows_again(&mut self) {
        self.home.hold = Some(now());
        self.home.asked_rows = 60;
        core::home_again();
        after("hold", HOLD, |tv: &mut Self| {
            if tv.home.hold.take().is_some() && tv.page != Page::Playing {
                tv.fill();
            }
        });
    }

    pub fn fill_rows(&mut self) {
        let (tab, words) = (self.tab, self.search.words.trim().to_owned());
        if self.home.hold.is_some() && (self.has_hero() || (tab == Tab::Search && words.chars().count() < 2)) {
            if still_asking(|tv| &tv.board) {
                return;
            }
            self.home.hold = None;
        }
        let typed = words.chars().count() > 1;
        let coming: Vec<Item> = match tab {
            Tab::Home => coming_up(&self.upcoming, 7),
            Tab::Series => coming_up(&self.upcoming, 30),
            _ => vec![],
        };
        let wanted: Vec<Row> = core::read(|tv| match tab {
            Tab::Home | Tab::Films | Tab::Series => {
                let kind = match tab {
                    Tab::Films => "movie",
                    Tab::Series => "series",
                    _ => "",
                };
                let mut rows = Vec::new();
                let going: Vec<Item> = tv
                    .going_on
                    .items
                    .iter()
                    .filter(|item| if kind.is_empty() { !is_live(&item.library_item.r#type) } else { item.library_item.r#type == kind })
                    .take(20)
                    .map(|item| goes_on_with(tv, item))
                    .collect();
                if !going.is_empty() {
                    rows.push(("Continue Watching".to_owned(), Shape::Wide, going));
                }
                if !coming.is_empty() {
                    rows.push(("Upcoming Episodes".to_owned(), Shape::Wide, coming.clone()));
                }
                if tab == Tab::Home {
                    let seen: HashSet<String> = tv.ctx.library.items.values().filter(|item| item.watched() || item.state.time_offset > 0).map(|item| item.id.clone()).collect();
                    let liked = liked(&seen);
                    if !liked.is_empty() {
                        rows.push(("Your Friends Liked".to_owned(), Shape::Friends, liked));
                    }
                }
                rows.extend(catalogs(&tv.board, &tv.ctx.profile.addons, kind, Of::Ours));
                // (Once the others are there: a list of genres alone would be a poor page.)
                if rows.len() > 2 {
                    let genres = genres(&tv.ctx.profile.addons, kind, &rows);
                    if genres.len() > 2 {
                        rows.push(("Browse by Genre".to_owned(), Shape::Genres, genres));
                    }
                }
                rows
            }
            Tab::Genre => catalogs(&tv.genre, &tv.ctx.profile.addons, "", Of::Genre),
            Tab::Search if typed => catalogs(&tv.search, &tv.ctx.profile.addons, "", Of::Found),
            Tab::Search => {
                let genres = genres(&tv.ctx.profile.addons, "", &catalogs(&tv.board, &tv.ctx.profile.addons, "", Of::Ours));
                // (Each row has a name of its own, which nobody sees.)
                genres.chunks(4).enumerate().map(|(i, some)| (if i == 0 { "Browse".to_owned() } else { " ".repeat(i) }, Shape::Tiles, some.to_vec())).collect()
            }
            _ => vec![],
        })
        .unwrap_or_default();

        let hero = self.has_hero();
        // The big ones at the top: of the first two rows of posters, in turns. They stay while they are looked at.
        if hero && (self.home.featured.is_empty() || self.home.renew) {
            let mut from: Vec<_> = wanted.iter().filter(|row| matches!(row.1, Shape::Tall | Shape::Numbers)).take(2).map(|row| row.2.iter().filter(|item| !item.back.is_empty())).collect();
            let mut featured: Vec<Item> = Vec::new();
            for _ in 0..3 {
                for row in &mut from {
                    if let Some(item) = row.next()
                        && !featured.iter().any(|other| other.id == item.id)
                    {
                        featured.push(item.clone());
                    }
                }
            }
            // (Only one row has come yet: wait for the other, for both kinds.)
            if !(from.len() < 2 && featured.len() < 3) && !featured.is_empty() {
                self.home.renew = false;
                if self.home.featured != featured {
                    self.home.featured = featured;
                    self.turn_to(0);
                }
            }
        }

        let home = &mut self.home;
        let before = home.lines.get(home.row).map(|line| line.title.clone());
        let mut old: Vec<Line> = std::mem::take(&mut home.lines);
        for (title, shape, items) in wanted {
            let place = old.iter().position(|line| line.title == title && line.shape == shape);
            let mut line = match place {
                Some(place) => old.remove(place),
                None => Line { title, shape, items: vec![], col: 0 },
            };
            if line.items != items {
                // (The one looked at stays the one looked at, wherever it went. A row in which nobody is begins at its beginning.)
                let looked_at = line.col > 0 || (home.zone == Zone::Rows && before.as_ref() == Some(&line.title));
                let on = line.items.get(line.col).filter(|_| looked_at).map(|item| item.id.clone());
                line.col = on.and_then(|id| items.iter().position(|item| item.id == id)).unwrap_or(line.col).min(items.len().saturating_sub(1));
                line.items = items;
            }
            home.lines.push(line);
        }
        if home.zone == Zone::Rows {
            home.row = before
                .and_then(|title| home.lines.iter().position(|line| line.title == title))
                .unwrap_or(home.row)
                .min(home.lines.len().saturating_sub(1));
            if home.lines.is_empty() {
                home.zone = Zone::Top;
            }
        } else {
            home.row = 0;
            // (Pages that have nothing over their rows.)
            if (tab == Tab::Genre || (tab == Tab::Search && self.search.who.is_some())) && !home.lines.is_empty() {
                home.zone = Zone::Rows;
            }
        }
        let waiting = match tab {
            Tab::Search => typed && home.lines.is_empty() && still_asking(|tv| &tv.search),
            Tab::Genre => home.lines.is_empty() && still_asking(|tv| &tv.genre),
            _ => home.lines.len() < 2 && home.featured.is_empty(),
        };
        // (What was watched and what friends liked is known without the internet: that alone isn't Home.)
        if hero {
            home.cut_off = no_answers() || (home.cut_off && home.featured.is_empty() && still_asking(|tv| &tv.board));
        }
        let cut_off = hero && home.cut_off;
        if cut_off && !home.asking_again {
            home.asking_again = true;
            after("again", Duration::from_secs(8), |tv: &mut Self| {
                tv.home.asking_again = false;
                if tv.home.cut_off {
                    core::home_again();
                }
            });
        }
        home.empty = match tab {
            _ if cut_off && crate::online::gone() => "You’re not connected to the internet. Trying again…",
            _ if cut_off => "Your add-ons don’t answer. Trying again…",
            Tab::Search if typed && home.lines.is_empty() && !waiting => "No Results",
            Tab::Genre if home.lines.is_empty() && !waiting => "None of your add-ons has titles in this genre.",
            _ => "",
        };
        home.busy = waiting && !cut_off;
        // The rest of the rows, once the first ones are there.
        if hero && home.lines.len() >= 3 && home.asked_rows == 0 {
            home.asked_rows = 60;
            after("rows", Duration::from_millis(900), |_: &mut Self| core::load_rows(Field::Board, 60));
        }
    }

    // ------------------------------------------------------------ the remote

    pub fn press_rows(&mut self, key: &str) {
        if self.home.zone == Zone::Top {
            return if self.tab == Tab::Search { self.press_search(key) } else { self.press_hero(key) };
        }
        let hero = self.has_hero();
        let home = &mut self.home;
        let col = home.lines.get(home.row).map_or(0, |line| line.col);
        match key {
            "left" if col > 0 => home.lines[home.row].col -= 1,
            "right" => {
                if let Some(line) = home.lines.get_mut(home.row) {
                    line.col = (line.col + 1).min(line.items.len().saturating_sub(1));
                }
            }
            "down" | "up" if key == "down" || home.row > 0 => {
                let to = if key == "down" { (home.row + 1).min(home.lines.len().saturating_sub(1)) } else { home.row - 1 };
                home.row = to;
                // (Straight up and down where all of it is one page.)
                if let Some(line) = home.lines.get_mut(to).filter(|line| line.shape == Shape::Tiles) {
                    line.col = col.min(line.items.len().saturating_sub(1));
                }
            }
            // (Over somebody's films there's nothing to choose.)
            "up" if self.tab == Tab::Search && self.search.who.is_some() => {}
            "up" if hero || self.tab == Tab::Search => {
                home.zone = Zone::Top;
                home.button = 0;
            }
            // First back to the start of the row, as Apple's does it, then out.
            "back" if col > 3 => home.lines[home.row].col = 0,
            "back" if hero || (self.tab == Tab::Search) => {
                home.row = 0;
                home.zone = Zone::Top;
                home.button = 0;
            }
            "back" if self.tab == Tab::Genre => self.leave_genre(),
            "ok" => {
                if let Some(item) = home.lines.get(home.row).and_then(|line| line.items.get(line.col)).cloned() {
                    self.chosen_card(&item);
                }
            }
            "up" | "back" | "left" => self.open_side(),
            _ => {}
        }
    }

    fn chosen_card(&mut self, item: &Item) {
        if item.kind == "genre" {
            return self.open_genre(&item.name);
        }
        let on = item.goes_on && self.set.best;
        self.open(item, on);
    }

    fn press_hero(&mut self, key: &str) {
        let home = &mut self.home;
        match key {
            "left" if home.button > 0 => home.button -= 1,
            "left" if home.turn > 0 => {
                let to = home.turn - 1;
                self.turn_to(to);
            }
            "right" if home.button < 2 && !home.featured.is_empty() => home.button += 1,
            "right" if home.turn + 1 < home.featured.len() => {
                home.button = 0;
                let to = home.turn + 1;
                self.turn_to(to);
            }
            "right" => {}
            "ok" => {
                let Some(item) = self.hero().cloned() else { return };
                match self.home.button {
                    0 => self.open(&item, true),
                    1 => self.open(&item, false),
                    _ => self.keep(&item),
                }
            }
            "down" if !home.lines.is_empty() => {
                home.zone = Zone::Rows;
                home.row = 0;
            }
            "up" | "back" | "left" => self.open_side(),
            _ => {}
        }
    }

    /// OK was held on a card: what can be done with it.
    /// The title that is looked at.
    pub fn row_in_focus(&self) -> Option<Item> {
        let item = match self.home.zone {
            Zone::Rows => self.home.lines.get(self.home.row).and_then(|line| line.items.get(line.col)),
            Zone::Top if self.has_hero() => self.hero(),
            Zone::Top => None,
        };
        item.filter(|item| item.kind != "genre").cloned()
    }

    pub fn rows_held(&mut self) -> bool {
        let Some(item) = self.row_in_focus() else { return false };
        self.title_menu(&item, draw::spot());
        true
    }

    // ------------------------------------------------------------ a genre

    fn open_genre(&mut self, genre: &str) {
        let from = if self.tab == Tab::Genre { self.home.genre_from } else { self.tab };
        core::browse(genre);
        self.stop_trailer();
        self.leave_rows();
        self.home.genre = genre.to_owned();
        self.home.genre_from = from;
        self.home.zone = Zone::Rows;
        self.tab = Tab::Genre;
        self.fill();
        self.home.zone = Zone::Rows;
    }

    /// The internet is back.
    pub fn genre_again(&mut self) {
        if self.home.lines.is_empty() {
            core::act(Some(Field::Genre), Action::Unload);
            core::browse(&self.home.genre);
        }
    }

    fn leave_genre(&mut self) {
        let from = self.home.genre_from;
        self.go_to(from);
    }

    /// The film that is open was opened from a card, not from the big picture.
    pub fn from_row(&self) -> bool {
        let home = &self.home;
        home.lines.get(home.row).and_then(|line| line.items.get(line.col)).is_some_and(|item| item.id == self.film.id) && self.hero().is_none_or(|item| item.id != self.film.id)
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

fn still_asking(which: impl Fn(&core::Stremio) -> &CatalogsWithExtra) -> bool {
    core::read(|tv| {
        let pages = || which(tv).catalogs.iter().flatten();
        pages().next().is_none() || pages().any(|page| matches!(page.content, Some(Loadable::Loading)))
    })
    .unwrap_or(false)
}

fn liked(seen: &HashSet<String>) -> Vec<Item> {
    crate::friends::liked(seen, 24)
        .into_iter()
        .map(|one| Item {
            kind: one.kind,
            card: hub(&one.imdb, "poster"),
            other: hub(&one.imdb, "poster"),
            back: hub(&one.imdb, "background"),
            logo: hub(&one.imdb, "logo"),
            id: one.imdb,
            name: one.title,
            friend: Some(Friend { name: one.name, picture: one.picture, stars: one.stars, more: one.more }),
            ..Item::default()
        })
        .collect()
}

/// When the next episode comes, and of what.
pub type Coming = (DateTime<Utc>, Item);

/// The next episode of every show in the library. (`None`: not all of the answers are there.)
pub fn upcoming() -> Option<Vec<Coming>> {
    let now = Utc::now();
    core::read(|tv| {
        let asked = &tv.calendar.meta_items;
        // (Without the internet all of them are errors, and what was known stays.)
        let ready = asked.iter().any(|one| matches!(one.content, Some(Loadable::Ready(_))));
        if !ready || asked.iter().any(|one| !matches!(one.content, Some(Loadable::Ready(_) | Loadable::Err(_)))) {
            return None;
        }
        let shows = asked.iter().filter_map(|one| one.content.as_ref()?.ready()).flatten();
        let mut had = HashSet::new();
        let mut all: Vec<Coming> = shows
            .filter(|show| had.insert(show.preview.id.clone()))
            .filter_map(|show| {
                let next = show.videos.iter().filter(|video| video.released.is_some_and(|at| at > now)).min_by_key(|video| video.released)?;
                let part = next.series_info.as_ref();
                let sub = match part.map(|part| (part.season, part.episode)) {
                    Some((1, 1)) => "Series Premiere".to_owned(),
                    Some((season, 1)) if season > 0 => format!("Season {season} Premiere"),
                    Some((season, episode)) if season > 0 => format!("S{season}, E{episode}"),
                    _ => "Special".to_owned(),
                };
                let show = from_preview(&show.preview);
                Some((next.released?, Item { card: show.back.clone(), line: sub.clone(), sub, ..show }))
            })
            .collect();
        all.sort_by_key(|(at, _)| *at);
        Some(all)
    })?
}

/// Those of the next days, with the day in the corner.
fn coming_up(all: &[Coming], days: i64) -> Vec<Item> {
    let today = Local::now().date_naive();
    all.iter()
        .filter_map(|(at, item)| {
            let day = day_of(*at);
            let to = (day - today).num_days();
            (0..=days).contains(&to).then(|| Item { chip: day_words(day, to), ..item.clone() })
        })
        .take(12)
        .collect()
}

/// (Midnight stands for a day without a time: it is the same day everywhere.)
fn day_of(at: DateTime<Utc>) -> NaiveDate {
    if at.time() == NaiveTime::MIN { at.date_naive() } else { at.with_timezone(&Local).date_naive() }
}

fn day_words(day: NaiveDate, to: i64) -> String {
    match to {
        ..=0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        2..=6 => day.format("%A").to_string(),
        _ => day.format("%b %-d").to_string(),
    }
}

/// The genres that the add-ons can be asked for, each with a picture of something that is in it.
fn genres(addons: &[Descriptor], kind: &str, rows: &[Row]) -> Vec<Item> {
    let Some(names) = addons
        .iter()
        .flat_map(|addon| &addon.manifest.catalogs)
        .filter(|catalog| matches!(catalog.r#type.as_str(), "movie" | "series") && (kind.is_empty() || catalog.r#type == kind))
        .filter_map(|catalog| catalog.extra.iter().find(|extra| extra.name == "genre").map(|extra| extra.options.clone()))
        .find(|options| options.len() > 4 && options.iter().all(|one| !one.starts_with(|c: char| c.is_ascii_digit())))
    else {
        return vec![];
    };
    let mut had = HashSet::new();
    names
        .iter()
        .take(24)
        .map(|name| {
            let of = rows.iter().filter(|row| row.1 != Shape::Friends).flat_map(|row| &row.2).find(|item| item.line.contains(name.as_str()) && !item.back.is_empty() && had.insert(item.id.clone()));
            Item { kind: "genre".to_owned(), id: format!("genre:{name}"), name: name.clone(), card: of.map(|item| item.back.clone()).unwrap_or_default(), ..Item::default() }
        })
        .collect()
}

pub fn catalogs(from: &CatalogsWithExtra, addons: &[Descriptor], kind: &str, of: Of) -> Vec<Row> {
    let ours = of == Of::Ours;
    let order = if ours { rows_order::order(from) } else { (0..from.catalogs.len()).map(|place| (place, None)).collect() };
    let mut rows: Vec<Row> = Vec::new();
    for (place, own) in order {
        let Some(catalog) = from.catalogs.get(place) else { continue };
        let Some(first) = catalog.first() else { continue };
        let path = &first.request.path;
        // (Channels have a page of their own.)
        if (!kind.is_empty() && path.r#type != kind) || (ours && is_live(&path.r#type)) {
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
        let addon = addons.iter().find(|addon| addon.transport_url == first.request.base);
        let name = addon
            .into_iter()
            .flat_map(|addon| &addon.manifest.catalogs)
            .find(|catalog| catalog.id == path.id && catalog.r#type == path.r#type)
            .and_then(|catalog| catalog.name.clone())
            .unwrap_or_else(|| kind_name(&path.id));
        // Stremio's own list of what is watched most. (Of a genre, or found by a word, it's no such list.)
        let numbers = ours && path.id == "top" && matches!(path.r#type.as_str(), "movie" | "series") && name.eq_ignore_ascii_case("popular");
        let mut title = own.unwrap_or_else(|| if of == Of::Found { kinds(&path.r#type) } else { row_title(&name, &path.r#type) });
        // (Two add-ons can have rows of the same name.)
        if rows.iter().any(|(other, ..)| *other == title) {
            title = format!("{title} · {}", addon.map_or("2", |addon| addon.manifest.name.as_str()));
        }
        rows.push((title, if numbers { Shape::Numbers } else { Shape::Tall }, items));
    }
    rows
}

/// More than one of them.
fn kinds(kind: &str) -> String {
    match kind {
        "movie" => "Movies".to_owned(),
        "series" => "TV Shows".to_owned(),
        "tv" | "channel" => "Channels".to_owned(),
        other => kind_name(other),
    }
}

/// "Popular Movies": what an add-on calls it, and what kind of titles are in it.
pub fn row_title(name: &str, kind: &str) -> String {
    let small = name.to_lowercase();
    let said: &[&str] = match kind {
        "movie" => &["movie", "film"],
        "series" => &["series", "show"],
        "tv" | "channel" => &["channel", "tv"],
        other => &[other],
    };
    if said.iter().any(|word| small.contains(&word.to_lowercase())) { name.to_owned() } else { format!("{name} {}", kinds(kind)) }
}

// ------------------------------------------------------------------------------- how it looks

/// Where each row begins, and how far the page has gone up for the one that is looked at.
pub fn tops(lines: &[Line], first: f32) -> Vec<f32> {
    let mut y = first;
    lines
        .iter()
        .map(|line| {
            let top = y;
            y += line.shape.height();
            top
        })
        .collect()
}

/// The page goes up so far that this row begins near the top of the screen: what follows has the rest of it.
pub fn upto(top: f32) -> f32 {
    (top - 84.).max(0.)
}

/// A row in the middle, where all of a page is one thing.
fn middle(top: f32, high: f32) -> f32 {
    (top + UNDER + high / 2. - H / 2. - 14.).max(0.)
}

pub fn draw(tv: &mut Tv, g: &mut Gfx) {
    let in_rows = tv.home.zone == Zone::Rows;
    let hero_page = tv.has_hero();
    let first = match tv.tab {
        Tab::Search => crate::search::under(tv, g),
        Tab::Genre => 212.,
        _ => FIRST,
    };
    let tops = tops(&tv.home.lines, first);
    let wanted = match (in_rows, tops.get(tv.home.row)) {
        (true, Some(top)) if tv.home.row > 0 || hero_page => {
            let end = tops.last().map_or(0., |last| last + tv.home.lines[tops.len() - 1].shape.height());
            let shape = tv.home.lines[tv.home.row].shape;
            let up = if shape == Shape::Tiles { middle(*top, shape.card().1) } else { upto(*top) };
            up.min((end - H).max(if hero_page { FIRST - 420. } else { 0. }))
        }
        _ => 0.,
    };
    let which = tv.tab as usize;
    let scroll = g.glide("scroll", which, wanted, 1.9);
    let looked_at = tv.home.lines.get(tv.home.row).filter(|_| in_rows).and_then(|line| Some((line.shape.picture(), line.items.get(line.col)?)));

    if hero_page {
        let away = g.glide("away", 0, if in_rows { 1. } else { 0. }, 1.8);
        // The picture makes room for the trailer that plays below it.
        let film = g.glide("trailer", 0, if tv.trailer.on { 1. } else { 0. }, 0.9);
        if let Some(item) = tv.hero().cloned() {
            backdrop(&item.back, &item.other, g, away, -scroll * 0.10, 1. - film);
        } else {
            g.gradient(rect(0., 0., W, H), 0., [0.09, 0.10, 0.13, 1.], [0.03, 0.03, 0.04, 1.], (0., 1.));
        }
        if let Some((size, item)) = looked_at {
            ambient(g, if pictures::missing(&item.card, size) { &item.other } else { &item.card }, size, away);
        }
        g.gradient(rect(0., 0., 1150., H), 0., black(0.62 * (1. - away)), black(0.), (1., 0.));
        g.gradient(rect(0., 420., W, H - 420.), 0., black(0.), black(0.80 * (1. - away * 0.6)), (0., 1.));
        if away < 0.98 && tv.hero().is_some() {
            hero(tv, g, scroll, 1. - away);
        }
    } else {
        g.gradient(rect(0., 0., W, H), 0., [0.09, 0.10, 0.13, 1.], [0.03, 0.03, 0.04, 1.], (0., 1.));
        if let Some((size, item)) = looked_at {
            ambient(g, if pictures::missing(&item.card, size) { &item.other } else { &item.card }, size, 1.);
        }
        match tv.tab {
            Tab::Search => crate::search::draw(tv, g, scroll),
            Tab::Genre => {
                g.text(&tv.home.genre, W / 2., 112. - scroll, font(57., 700).center());
            }
            _ => {}
        }
    }

    let waiting = g.glide("waiting", which, if tv.home.busy { 1. } else { 0. }, 2.6);
    if waiting > 0.01 {
        if hero_page {
            draw::waiting_row(g, FIRST, WIDE, waiting);
            g.rect(rect(SIDE, 470., 520., 92.), 24., white(0.07 * waiting));
            g.rect(rect(SIDE, 590., 380., 26.), 13., white(0.07 * waiting));
            g.rect(rect(SIDE, 716., 230., 78.), 39., white(0.07 * waiting));
        } else {
            draw::waiting_row(g, first, TALL, waiting);
        }
    }
    let from = tv.lean;
    for (r, top) in tops.iter().enumerate() {
        let line = &tv.home.lines[r];
        let y = top - scroll;
        if y > H + 40. || y + line.shape.height() < -60. {
            // The next ones' pictures, before they are in sight.
            if y > H && y < H + 700. {
                for item in line.items.iter().skip(line.col.saturating_sub(1)).take(7) {
                    pictures::soon(&item.card, line.shape.picture());
                }
            }
            continue;
        }
        shelf(g, line, y, in_rows && r == tv.home.row && tv.side.is_none(), from, which);
    }
    if tv.home.busy && !hero_page && tv.home.lines.is_empty() && waiting < 0.2 {
        busy(g, W / 2., 620.);
    }
    // (Somebody or something else may be suggested right above: that is a result.)
    if !tv.home.empty.is_empty() && !(tv.tab == Tab::Search && tv.search.suggests()) {
        g.text(tv.home.empty, W / 2., 640., font(33., 500).center().within(1100., 2).color(white(0.65)));
    }
}

/// A heading and its cards. `here`: the remote is in this row.
pub fn shelf(g: &mut Gfx, line: &Line, y: f32, here: bool, from: Lean, salt: usize) {
    let size @ (w, h, gap) = line.shape.card();
    let mark = hash(&line.title) ^ salt;
    // The heading makes room for the one that lifts.
    let room = g.glide("room", mark, if here { 1. } else { 0. }, 2.4);
    let head = y + 22. - 14. * room;
    g.text(&line.title, SIDE, head, HEAD.color(white(edge(head))));
    let slide = slide(g, mark, line.col, line.items.len(), size, if w > 300. { 1 } else { 2 });
    for c in over(line.items.len(), line.col) {
        let to = rect(SIDE + c as f32 * (w + gap) - slide, y + UNDER, w, h);
        if to.x > W + 60. || to.x + w < -60. {
            continue;
        }
        let item = &line.items[c];
        let which = hash(&item.id) ^ mark;
        let on = here && c == line.col;
        match line.shape {
            Shape::Wide => going(g, which, to, on, from, item),
            Shape::Genres | Shape::Tiles => genre(g, which, to, on, from, item),
            Shape::Tall => {
                poster(g, which, to, on, from, item);
                named(g, which, to, on, &item.name);
            }
            Shape::Numbers => {
                poster(g, which, to, on, from, item);
                let y = to.y + h + 52. + 12. * g.glide("named", which, if on { 1. } else { 0. }, 2.6);
                let there = edge(y);
                let wide = g.text(&(c + 1).to_string(), to.x + 2., y, font(62., 800).color(white(there)));
                let x = to.x + wide + 18.;
                let room = to.x + w - x;
                g.text(&item.name, x, y - 14., font(24., 700).within(room, 1).color(white(there)));
                g.text(genre_of(item), x, y + 16., font(23., 500).within(room, 1).color(white(0.64 * there)));
            }
            Shape::Friends => {
                poster(g, which, to, on, from, item);
                if let Some(friend) = &item.friend {
                    let y = to.y + h + 48. + 12. * g.glide("named", which, if on { 1. } else { 0. }, 2.6);
                    let there = edge(y);
                    face(g, &friend.picture, &friend.name, rect(to.x, y - 25., 50., 50.), there);
                    let more = if friend.more > 0 { format!(" +{}", friend.more) } else { String::new() };
                    g.text(&format!("{}{more}", friend.name), to.x + 64., y - 13., font(24., 700).within(w - 66., 1).color(white(there)));
                    stars(g, to.x + 62., y + 15., 22., friend.stars, there);
                }
            }
        }
    }
}

/// The first of its genres.
fn genre_of(item: &Item) -> &str {
    item.line.split("  ·  ").nth(1).and_then(|genres| genres.split(", ").next()).filter(|word| !word.starts_with(|c: char| c.is_ascii_digit() || c == '★')).unwrap_or("")
}

/// A genre: a picture of something in it, in the genre's own colour.
fn genre(g: &mut Gfx, which: usize, to: Rect, on: bool, from: Lean, item: &Item) {
    const TONES: [[f32; 3]; 8] =
        [[0.80, 0.27, 0.23], [0.86, 0.50, 0.16], [0.31, 0.55, 0.30], [0.15, 0.51, 0.60], [0.22, 0.38, 0.76], [0.42, 0.30, 0.72], [0.70, 0.27, 0.55], [0.44, 0.43, 0.48]];
    let [r, gr, b] = TONES[hash(&item.name) % TONES.len()];
    let lift = g.spring("lift", which, if on { 1. } else { 0. }, 2.6, 0.72);
    let press = g.glide("press", 0, 0., 5.) * if on { 1. } else { 0. };
    let tilt = draw::lean(g, which, on, from);
    let k = 1. + 0.085 * lift - 0.05 * press;
    let now = to.times(k);
    if lift > 0.01 {
        g.shadow(now.moved(0., 24. * lift), 24. * k, 70., 0.5 * lift);
    }
    g.tilted_rect(now, 24. * k, [r * 0.62, gr * 0.62, b * 0.62, 1.], tilt);
    if let Some((tex, there)) = pictures::get(g, &item.card, Size::Wide) {
        g.picture(&tex, now, Look { radius: 24. * k, tint: [0.35 + r * 0.75, 0.35 + gr * 0.75, 0.35 + b * 0.75, 0.62 * there], tilt, shine: lift.max(0.), dim: 0.55, part: Gfx::cover(&tex, to), ..Default::default() });
    }
    g.text_at(&item.name, now.x + 28. * k, now.y + now.h - 40. * k, font(33., 700).within(to.w - 56., 1), k, tilt, (now.cx(), now.cy()));
}

fn hero(tv: &Tv, g: &mut Gfx, scroll: f32, there: f32) {
    let Some(item) = tv.hero() else { return };
    thread_local!(static WHICH: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });
    if WHICH.with_borrow(|which| *which != item.id) {
        WHICH.with_borrow_mut(|which| which.clone_from(&item.id));
        g.put("hero", 0, 0.);
    }
    // Its words come after its picture, one after the other.
    let late = since(tv.home.turned) > Duration::from_millis(1200);
    let come = if late || pictures::missing(&item.back, Size::Full) || pictures::get(g, &item.back, Size::Full).is_some() {
        g.glide("hero", 0, 1., 1.15)
    } else {
        g.moving = true;
        0.
    };
    let part = |place: f32| ((come * 1.5 - place * 0.16).clamp(0., 1.) * there * there, 26. * (1. - (come * 1.5 - place * 0.16).clamp(0., 1.)));
    let up = -scroll * 0.6;
    // While a trailer plays only the title and the buttons stay.
    let quiet = 1. - g.glide("quiet", 0, if tv.trailer.on { 1. } else { 0. }, 0.9);
    // (The words are gone before the title gets to where they were, and back when it has left.)
    let told = draw::told(quiet);
    let (alpha, down) = part(0.);
    title(g, &item.name, &item.logo, SIDE, 552. + up + down + 62. * (1. - quiet), alpha, (640., 200.));
    let (alpha, down) = part(1.);
    g.text(&item.line, SIDE, 594. + up + down + 62. * (1. - quiet), font(27., 600).color(white(0.88 * alpha)));
    let (alpha, down) = part(2.);
    g.text(&item.words, SIDE, 638. + up + down, font(27., 500).within(880., 2).color(white(0.80 * alpha * told)));
    if there > 0.3 {
        g.look();
        let on = |place: usize| tv.home.zone == Zone::Top && tv.home.button == place && tv.side.is_none();
        let y = 716. - scroll;
        let wide = button_wide(g, "Play").max(236.);
        button(g, 1, rect(SIDE, y, wide, 78.), on(0), "play", "Play");
        button(g, 2, rect(SIDE + wide + 26., y, 78., 78.), on(1), "info", "");
        button(g, 3, rect(SIDE + wide + 130., y, 78., 78.), on(2), if tv.is_kept(&item.id) { "tick" } else { "plus" }, "");
        // Which of them it is.
        let many = tv.home.featured.len();
        if many > 1 {
            let x = W / 2. - (many - 1) as f32 * 13.;
            for i in 0..many {
                let on = g.glide("dot", i, if i == tv.home.turn { 1. } else { 0. }, 3.);
                let half = 5. + 1.5 * on;
                g.rect(rect(x + i as f32 * 26. - half, y + 39. - half, half * 2., half * 2.), 7., white((0.42 + 0.58 * on) * there));
            }
        }
    }
}

/// A card in a page of its own (the library, a list).
pub fn cell(g: &mut Gfx, which: usize, to: Rect, on: bool, from: Lean, item: &Item) {
    poster(g, which, to, on, from, item);
    named(g, which, to, on, &item.name);
}

/// A wide card with words under it: an episode, a chapter, something in a playlist.
#[allow(clippy::too_many_arguments)]
pub fn wide_card(g: &mut Gfx, which: usize, to: Rect, on: bool, from: Lean, link: &str, other: &str, done: f32, veiled: bool) -> (Rect, f32) {
    let (now, k, tilt) = card(g, which, to, on, from, draw::Card { veiled, link, other, size: Size::Wide, radius: 24., grow: 1.08 }, if done > 0. { 0.4 } else { 0. });
    if done > 0. {
        progress(g, rect(now.x + 20. * k, now.y + now.h - 26. * k, now.w - 40. * k, 7. * k), done, 1., tilt);
    }
    (now, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_day_an_episode_comes() {
        let day = |text: &str| NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap();
        let friday = day("2027-01-01");
        assert_eq!(day_words(friday, 0), "Today");
        assert_eq!(day_words(friday, 1), "Tomorrow");
        assert_eq!(day_words(friday, 4), "Friday");
        assert_eq!(day_words(friday, 9), "Jan 1");
        // A day without a time is that day, wherever one is.
        assert_eq!(day_of("2027-01-01T00:00:00Z".parse().unwrap()), friday);
        let now = Utc::now();
        let all: Vec<Coming> = [2, 30, 200].map(|hours| (now + chrono::Duration::hours(hours), Item::default())).into();
        assert_eq!(coming_up(&all, 7).len(), 2);
        assert_eq!(coming_up(&all, 30).len(), 3);
    }

    #[test]
    fn rows_have_one_name() {
        assert_eq!(row_title("Popular", "movie"), "Popular Movies");
        assert_eq!(row_title("New", "series"), "New TV Shows");
        assert_eq!(row_title("Films of the Year", "movie"), "Films of the Year");
        assert_eq!(row_title("Series of the Year", "series"), "Series of the Year");
        assert_eq!(row_title("Channels", "tv"), "Channels");
        assert_eq!(kinds("anime"), "Anime");
    }

    #[test]
    fn how_far_a_page_goes_up() {
        // The cards' middle is a little under the screen's.
        assert_eq!(middle(850., 390.), 850. + UNDER + 195. - 554.);
        assert_eq!(middle(100., 390.), 0.);
        assert_eq!(upto(850.), 766.);
        assert_eq!(upto(60.), 0.);
    }
}
