//! A title's page: what it is, its episodes, what friends say, what is like it, who is in it.

use crate::{
    app::{Item, Page, Tab, Tv, Zone, about, from_preview, left, or, share},
    core,
    draw::{self, HEAD, SIDE, TALL, UNDER, WIDE, ambient, backdrop, button, button_wide, face, over, poster, stars_on, tag, title},
    env::{self, TvEnv},
    filler_list::{self, Kind},
    friends::{self, Said},
    home::{upto, wide_card},
    lists::One,
    menu::{Entry, Grows, Is, Reader},
    pictures::{self, Size},
    play::is_live,
    stream_badges,
};
use std::collections::{BTreeMap, HashMap};
use stremio_core::{
    models::common::Loadable,
    runtime::Env,
    types::{
        addon::{ExtraValue, ResourcePath, ResourceRequest, ResourceResponse},
        library::LibraryItem,
        resource::{MetaItem, MetaItemPreview, Video},
    },
};
use tvkit::*;

const RELATED: usize = 18;
const FACES: usize = 14;
/// The first shelf under the big picture.
const FIRST: f32 = 850.;
/// Pages one inside the other, for Back.
const DEEP: usize = 12;

#[derive(Clone)]
pub struct Part {
    /// Not seen yet, and spoilers are to be hidden.
    pub veiled: bool,
    pub id: String,
    pub season: u32,
    pub episode: u32,
    pub title: String,
    pub words: String,
    pub picture: String,
    pub progress: f32,
    pub seen: bool,
    video: Video,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Spot {
    #[default]
    Buttons,
    Seasons,
    Shelf(usize),
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Row {
    Parts,
    Friends,
    Related,
    Cast,
    About,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Do {
    Play,
    Trailer,
    Sources,
    Keep,
    List,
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
    pub preview: Option<MetaItemPreview>,
    pub base: Option<ResourceRequest>,
    pub kept: bool,
    pub parts: Vec<Part>,
    pub seasons: Vec<u32>,
    pub season: usize,
    /// Which of `parts` are in the season on screen.
    pub in_season: Vec<usize>,
    /// What Play plays, and from where.
    pub video: String,
    pub at: u64,
    /// The person chose a season: it stays.
    pub chose: bool,
    /// This episode was asked for, not only the next by the book.
    pub picked: bool,
    pub answered: bool,
    pub busy: bool,
    pub trailer: String,
    pub cast: Vec<String>,
    /// "Director", and who.
    pub makers: Vec<(&'static str, String)>,
    /// "Comedy, Drama  ·  1970"
    pub short: String,
    /// What stands in the last row, by heading.
    pub facts: Vec<(&'static str, String)>,
    pub related: Vec<Item>,
    pub asked_related: bool,
    pub friends: Vec<Said>,
    pub marks: HashMap<String, Kind>,
    pub asked_marks: bool,
    pub asked_faces: bool,
    pub faces: HashMap<String, String>,
    pub spot: Spot,
    pub button: usize,
    pub cols: BTreeMap<Row, usize>,
    /// The pages before this one.
    pub trail: Vec<Item>,
}

impl Film {
    pub fn at_top(&self) -> bool {
        self.spot == Spot::Buttons
    }

    pub fn rows(&self) -> Vec<Row> {
        [
            (Row::Parts, !self.in_season.is_empty()),
            (Row::Friends, !self.friends.is_empty()),
            (Row::Related, !self.related.is_empty()),
            (Row::Cast, !self.cast.is_empty()),
            (Row::About, self.answered && self.preview.is_some()),
        ]
        .into_iter()
        .filter_map(|(row, there)| there.then_some(row))
        .collect()
    }

    fn buttons(&self) -> Vec<(Do, &'static str, &str)> {
        let mut all = vec![(Do::Play, "play", self.label.as_str())];
        if !self.trailer.is_empty() {
            all.push((Do::Trailer, "trailer", "Trailer"));
        }
        all.push((Do::Sources, "list", "Sources"));
        all.push((Do::Keep, if self.kept { "tick" } else { "plus" }, ""));
        all.push((Do::List, "lists", ""));
        all
    }

    fn col(&self, row: Row) -> usize {
        self.cols.get(&row).copied().unwrap_or(0)
    }

    fn many(&self, row: Row) -> usize {
        match row {
            Row::Parts => self.in_season.len(),
            Row::Friends => self.friends.len(),
            Row::Related => self.related.len(),
            Row::Cast => self.cast.len(),
            Row::About => 1,
        }
    }

    pub fn count_season(&mut self) {
        let season = self.seasons.get(self.season).copied().unwrap_or(1);
        self.in_season = self.parts.iter().enumerate().filter(|(_, part)| part.season == season).map(|(place, _)| place).collect();
    }

    /// Where in this season the one is that Play plays.
    fn play_part(&self) -> usize {
        self.in_season.iter().position(|place| self.parts[*place].id == self.video).unwrap_or(0)
    }

    pub fn part_now(&self) -> Option<&Part> {
        self.parts.iter().find(|part| part.id == self.video)
    }

    pub fn item(&self) -> Item {
        Item { kind: self.kind.clone(), id: self.id.clone(), name: self.name.clone(), card: self.poster.clone(), other: self.poster.clone(), back: self.back.clone(), logo: self.logo.clone(), line: self.line.clone(), words: self.words.clone(), trailer: self.trailer.clone(), ..Item::default() }
    }
}

fn names(preview: &MetaItemPreview, of: &[&str]) -> Vec<String> {
    preview.links.iter().filter(|link| of.iter().any(|one| link.category.eq_ignore_ascii_case(one))).map(|link| link.name.clone()).collect()
}

impl Tv {
    pub fn open(&mut self, item: &Item, play: bool) {
        let spot = draw::spot();
        self.from = (spot.cx(), spot.cy());
        // (There's nothing to say of a channel: it plays.)
        if is_live(&item.kind) {
            return self.watch_item(item);
        }
        let mut trail = Vec::new();
        if self.page == Page::Title {
            trail = std::mem::take(&mut self.film.trail);
            trail.push(self.film.item());
            if trail.len() > DEEP {
                trail.remove(0);
            }
        }
        self.show_title(item, play, trail);
    }

    pub fn show_title(&mut self, item: &Item, play: bool, trail: Vec<Item>) {
        // (Its trailer may be playing already, behind the big picture.)
        if item.trailer.is_empty() || self.hero().is_none_or(|hero| hero.trailer != item.trailer) {
            self.stop_trailer();
        }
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
            trailer: item.trailer.clone(),
            label: if play { "Loading…" } else { "Play" }.to_owned(),
            busy: true,
            trail,
            ..Film::default()
        };
        self.page = Page::Title;
        // (The same page again, about something else: it changes like any other.)
        self.drawn = self.drawn.filter(|drawn| drawn.0 != Page::Title);
        self.menu = None;
        self.out = false;
        self.sources.clear();
        self.sources_for.clear();
        self.tried.clear();
        // (What was left of a playlist isn't what comes after this one. A playlist puts its own back.)
        self.play.queue.clear();
        self.auto = play.then(now);
        core::load_film(&item.kind, &item.id, None);
        if play {
            self.wait_to_play();
        }
        self.friends_of_film();
        self.fill_film();
    }

    pub fn friends_of_film(&mut self) {
        self.film.friends = friends::about(&self.film.id);
    }

    pub fn fill_film(&mut self) {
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
            self.film.busy = false;
            self.say(if crate::online::gone() { "You’re not connected to the internet." } else { "None of your add-ons has this title" });
        }
        if let Some(meta) = meta {
            self.fill_meta(&meta, item.as_ref(), |video| watched.as_ref().is_some_and(|watched| watched.get_video(&video.id)));
            self.film.base = base;
            if self.sources_for != self.film.video && self.page != Page::Playing {
                self.sources_for = self.film.video.clone();
                self.sources.clear();
                core::load_film(&self.film.kind, &self.film.id, Some(&self.film.video));
            }
        }
        self.fill_sources();
    }

    /// The internet is back: whatever of this page didn't come is asked for again.
    pub fn film_again(&mut self) {
        let missing = |tv: &core::Stremio| {
            let film = &tv.film;
            film.meta_items.iter().all(|page| matches!(page.content, Some(Loadable::Err(_)))) || film.streams.iter().any(|page| matches!(page.content, Some(Loadable::Err(_))))
        };
        if !core::read(missing).unwrap_or(false) {
            return;
        }
        if self.film.preview.is_none() {
            (self.film.answered, self.film.busy) = (false, true);
        }
        self.sources_for.clear();
        core::forget_film();
        core::load_film(&self.film.kind, &self.film.id, None);
    }

    fn fill_meta(&mut self, meta: &MetaItem, item: Option<&LibraryItem>, seen: impl Fn(&Video) -> bool) {
        let preview = &meta.preview;
        // (A channel is known already, and what is to be seen of it: perhaps not the channel but a programme of yesterday.)
        if is_live(&self.film.kind) {
            self.film.preview = Some(preview.clone());
            self.film.busy = false;
            return;
        }
        let first = !self.film.answered;
        let kept = self.is_kept(&preview.id);
        let hides = core::read(|tv| tv.ctx.profile.settings.hide_spoilers).unwrap_or(false);
        let playing = self.page == Page::Playing || self.auto.is_some();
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
        if let Some(trailer) = crate::trailer::of(preview) {
            film.trailer = trailer;
        }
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
                .find(|video| video.id == going && (at > 0 || !seen(video)))
                .or_else(|| {
                    let last = story().enumerate().filter(|(_, video)| seen(video)).map(|(place, _)| place).last();
                    last.map_or_else(|| story().next(), |last| story().nth(last + 1).or_else(|| story().last()))
                })
                .or(parts.first());
            // (While one plays, or once one was chosen, it is that one, whatever comes next by the book.)
            if let Some(next) = next.filter(|_| !(playing || film.picked) || film.video.is_empty()) {
                let (season, episode) = number(next);
                let resumes = next.id == going && at > 0;
                film.video = next.id.clone();
                film.at = if resumes { at } else { 0 };
                label = format!("{} S{season}, E{episode}", if resumes { "Resume" } else { "Play" });
                if !film.chose {
                    film.season = seasons.iter().position(|other| *other == season).unwrap_or(0);
                }
            } else {
                label.clone_from(&film.label);
            }
            film.parts = parts
                .iter()
                .map(|video| {
                    let (season, episode) = number(video);
                    let on = video.id == going && at > 0;
                    let seen_it = seen(video);
                    Part {
                        veiled: hides && !on && !seen_it,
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
                        seen: seen_it && !on,
                        video: (*video).clone(),
                    }
                })
                .collect();
            film.seasons = seasons;
            film.count_season();
            if first {
                film.cols.insert(Row::Parts, film.play_part());
            }
        } else {
            film.video = preview.behavior_hints.default_video_id.clone().unwrap_or_else(|| preview.id.clone());
            // (Played at once, from a card: then it isn't known yet where it was left.)
            if !playing || first {
                film.at = at;
            }
            if at > 0 {
                label = "Resume".to_owned();
            }
        }
        film.label = if self.auto.is_some() { "Loading…".to_owned() } else { label };
        film.line = about(preview, state.filter(|state| !series && state.time_offset > 0).map(|state| left(state.time_offset, state.duration)));
        film.words = stream_badges::clean(preview.description.as_deref().unwrap_or_default());
        film.cast = names(preview, &["actor", "actors", "cast"]).into_iter().take(FACES).collect();
        let join = |of: &[&str]| names(preview, of).into_iter().take(3).collect::<Vec<_>>().join(", ");
        film.makers = [("Director", join(&["director", "directors"])), ("Writer", join(&["writer", "writers"]))].into_iter().filter(|(_, who)| !who.is_empty()).collect();
        let day = preview.released.map(|day| day.format("%-d %B %Y").to_string()).unwrap_or_default();
        let genres = names(preview, &["genre", "genres"]);
        film.short = genres.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
        if let Some(year) = preview.release_info.as_ref().filter(|year| !year.is_empty()) {
            film.short = if film.short.is_empty() { year.clone() } else { format!("{}  ·  {year}", film.short) };
        }
        film.facts = [
            ("Released", or(day, preview.release_info.clone().unwrap_or_default())),
            ("Runtime", preview.runtime.as_deref().map(crate::how_long::long).unwrap_or_default()),
            ("Genres", genres.join(", ")),
            ("IMDb", names(preview, &["imdb"]).first().map(|rating| format!("{rating} of 10")).unwrap_or_default()),
        ]
        .into_iter()
        .filter(|(_, what)| !what.is_empty())
        .collect();
        film.preview = Some(preview.clone());
        film.busy = false;
        if !std::mem::replace(&mut film.asked_related, true) {
            ask_related(&film.id, &film.kind, genres.iter().take(2).cloned().collect());
        }
        let anime = genres.iter().any(|genre| genre.eq_ignore_ascii_case("anime") || genre.eq_ignore_ascii_case("animation"));
        if series && anime && self.set.fillers && !std::mem::replace(&mut film.asked_marks, true) {
            ask_marks(film);
        }
    }

    /// The names' faces, once somebody goes down the page.
    pub fn ask_faces(&mut self) {
        if !self.set.people || self.film.cast.is_empty() || std::mem::replace(&mut self.film.asked_faces, true) {
            return;
        }
        let (id, names) = (self.film.id.clone(), self.film.cast.clone());
        env::spawn(async move {
            for name in names {
                let found = crate::people_find::find(&name).await;
                let Some(person) = found.into_iter().find(|person| person.name.eq_ignore_ascii_case(&name) && !person.picture.is_empty()) else { continue };
                let (id, picture) = (id.clone(), larger(&person.picture));
                crate::app::later(move |tv| {
                    if tv.film.id == id {
                        tv.film.faces.insert(name, picture);
                    }
                });
            }
        });
    }

    // ------------------------------------------------------------ the remote

    pub fn press_film(&mut self, key: &str) {
        if self.trailer.full {
            return self.press_trailer(key);
        }
        let rows = self.film.rows();
        let film = &mut self.film;
        let seasons = film.seasons.len();
        // (A shelf that was here may be gone.)
        if let Spot::Shelf(place) = film.spot
            && place >= rows.len()
        {
            film.spot = Spot::Buttons;
        }
        match (film.spot, key) {
            (Spot::Buttons, "back") => self.leave_film(),
            (_, "back") => film.spot = Spot::Buttons,
            (Spot::Buttons, "left") => film.button = film.button.saturating_sub(1),
            (Spot::Buttons, "right") => film.button = (film.button + 1).min(film.buttons().len() - 1),
            (Spot::Buttons, "ok") => {
                let what = film.buttons().get(film.button).map(|(what, ..)| *what);
                self.press_button(what.unwrap_or(Do::Play));
            }
            (Spot::Buttons, "down") if !rows.is_empty() => {
                film.spot = if rows[0] == Row::Parts && seasons > 1 { Spot::Seasons } else { Spot::Shelf(0) };
                self.ask_faces();
            }
            (Spot::Seasons, "left" | "right") => {
                let to = if key == "left" { film.season.saturating_sub(1) } else { (film.season + 1).min(seasons.saturating_sub(1)) };
                if to != film.season {
                    film.season = to;
                    film.chose = true;
                    film.count_season();
                    let part = film.play_part();
                    film.cols.insert(Row::Parts, part);
                }
            }
            (Spot::Seasons, "up") => film.spot = Spot::Buttons,
            (Spot::Seasons, "down" | "ok") => film.spot = Spot::Shelf(0),
            (Spot::Shelf(0), "up") => film.spot = if rows[0] == Row::Parts && seasons > 1 { Spot::Seasons } else { Spot::Buttons },
            (Spot::Shelf(place), "up") => film.spot = Spot::Shelf(place - 1),
            (Spot::Shelf(place), "down") => film.spot = Spot::Shelf((place + 1).min(rows.len() - 1)),
            (Spot::Shelf(place), "left" | "right") => {
                let row = rows[place];
                let col = film.col(row);
                let to = if key == "left" { col.saturating_sub(1) } else { (col + 1).min(film.many(row).saturating_sub(1)) };
                film.cols.insert(row, to);
            }
            (Spot::Shelf(place), "ok") => self.press_shelf(rows[place]),
            _ => {}
        }
    }

    /// To the page before, or the rows.
    fn leave_film(&mut self) {
        self.auto = None;
        cancel("play");
        if let Some(before) = self.film.trail.pop() {
            let trail = std::mem::take(&mut self.film.trail);
            self.from = (W / 2., H / 2.);
            return self.show_title(&before, false, trail);
        }
        self.stop_trailer();
        self.page = Page::Rows;
        if !matches!(self.tab, Tab::Library | Tab::Live) && self.has_hero() && self.home.zone == Zone::Rows && self.home.row == 0 && !self.from_row() {
            self.home.zone = Zone::Top;
        }
        self.fill();
    }

    fn press_button(&mut self, what: Do) {
        match what {
            Do::Play => self.play_when_ready(),
            Do::Trailer => self.play_trailer(),
            Do::Sources => self.open_sources(),
            Do::Keep => {
                if let Some(preview) = self.film.preview.clone() {
                    let kept = self.is_kept(&preview.id);
                    core::keep(preview, !kept);
                    self.film.kept = !kept;
                    self.say(if kept { "Removed from Library" } else { "Added to Library" });
                }
            }
            Do::List => {
                let one = One::of(&self.film.item());
                self.into_list(draw::spot(), Grows::Beside, one);
            }
        }
    }

    fn press_shelf(&mut self, row: Row) {
        let col = self.film.col(row);
        match row {
            Row::Parts => {
                if let Some(id) = self.film.in_season.get(col).map(|place| self.film.parts[*place].id.clone()) {
                    self.play_part(&id);
                }
            }
            Row::Friends => {
                if let Some(said) = self.film.friends.get(col).filter(|said| !said.said.is_empty()) {
                    self.reader = Some(Reader { title: said.name.clone(), stars: said.stars, picture: said.picture.clone(), words: said.said.clone(), hidden: said.spoils, ..Reader::default() });
                }
            }
            Row::Related => {
                if let Some(item) = self.film.related.get(col).cloned() {
                    self.open(&item, false);
                }
            }
            Row::Cast => {
                if let Some(name) = self.film.cast.get(col).cloned() {
                    let picture = self.film.faces.get(&name).cloned().unwrap_or_default();
                    self.search_person(&name, &picture);
                }
            }
            Row::About => {
                self.reader = Some(Reader { title: self.film.name.clone(), line: self.film.line.clone(), words: self.film.words.clone(), ..Reader::default() });
            }
        }
    }

    /// This episode, whichever was next.
    pub fn play_part(&mut self, id: &str) {
        self.choose_part(id);
        self.play_when_ready();
    }

    fn choose_part(&mut self, id: &str) {
        if id != self.film.video {
            self.film.at = 0;
        }
        self.film.picked = true;
        self.sources_for = id.to_owned();
        self.film.video = id.to_owned();
        self.sources.clear();
        // (They are only asked for now.)
        self.loading = 1;
        core::load_film(&self.film.kind, &self.film.id, Some(id));
    }

    /// The remote's play button.
    pub fn play_of_film(&mut self) {
        let row = if let Spot::Shelf(place) = self.film.spot { self.film.rows().get(place).copied() } else { None };
        match row {
            Some(Row::Parts) => self.press_shelf(Row::Parts),
            Some(Row::Related) => {
                if let Some(item) = self.film.related.get(self.film.col(Row::Related)).cloned() {
                    self.open(&item, true);
                }
            }
            _ => self.play_when_ready(),
        }
    }

    pub fn film_held(&mut self) -> bool {
        if self.trailer.full {
            return false;
        }
        let rows = self.film.rows();
        match self.film.spot {
            Spot::Shelf(place) if rows.get(place) == Some(&Row::Parts) => {
                let Some(part) = self.film.in_season.get(self.film.col(Row::Parts)).map(|place| self.film.parts[*place].clone()) else { return false };
                let one = One { note: part.title.clone(), video: Some(part.id.clone()), season: part.season as i32, episode: part.episode as i32, ..One::of(&self.film.item()) };
                let spot = draw::spot();
                self.open_menu(&format!("Episode {}", part.episode), spot, Grows::Beside, move |_| part_rows(&part, &one, spot));
                true
            }
            Spot::Shelf(place) if rows.get(place) == Some(&Row::Related) => {
                let Some(item) = self.film.related.get(self.film.col(Row::Related)).cloned() else { return false };
                self.title_menu(&item, draw::spot());
                true
            }
            Spot::Buttons if self.film.button == 0 && self.film.answered => {
                self.open_menu("", draw::spot(), Grows::Beside, |tv| {
                    let mut rows = Vec::new();
                    if tv.film.at > 0 {
                        rows.push(
                            Entry::new("Play from the Beginning", |tv, _| {
                                tv.film.at = 0;
                                tv.play_when_ready();
                            })
                            .sign("again"),
                        );
                    }
                    rows.push(Entry::new("Choose a Source", |tv, _| tv.open_sources()).sign("list"));
                    let seen = core::read(|core| core.ctx.library.items.get(&tv.film.id).is_some_and(|item| item.watched())).unwrap_or(false);
                    rows.push(Entry::new(if seen { "Mark as Unwatched" } else { "Mark as Watched" }, move |_, _| core::film_seen(!seen)).sign(if seen { "again" } else { "tick" }));
                    rows
                });
                true
            }
            _ => false,
        }
    }
}

fn part_rows(part: &Part, one: &One, from: Rect) -> Vec<Entry> {
    let (id, video, seen, season) = (part.id.clone(), part.video.clone(), part.seen, part.season);
    let other = id.clone();
    let one = one.clone();
    vec![
        Entry::new("Play", move |tv, _| tv.play_part(&id)).sign("play"),
        Entry::new("Choose a Source", move |tv, _| {
            tv.choose_part(&other);
            tv.open_sources();
        })
        .sign("list"),
        Entry::new(if seen { "Mark as Unwatched" } else { "Mark as Watched" }, move |_, _| core::part_seen(video.clone(), !seen)).sign(if seen { "again" } else { "tick" }),
        Entry::new("Mark Season as Watched", move |_, _| core::season_seen(season, true)).sign("tick"),
        Entry::new("Add to Playlist", move |tv, _| tv.into_list(from, Grows::Beside, one.clone())).sign("lists").is(Is::Go),
    ]
}

/// Wikipedia's small picture, in a size it also has.
fn larger(link: &str) -> String {
    let Some((before, name)) = link.rsplit_once('/') else { return link.to_owned() };
    match name.split_once("px-") {
        Some((wide, rest)) if wide.chars().all(|c| c.is_ascii_digit()) => format!("{before}/330px-{rest}"),
        _ => link.to_owned(),
    }
}

/// Others of its genres, best known first.
fn ask_related(id: &str, kind: &str, genres: Vec<String>) {
    if genres.is_empty() || !matches!(kind, "movie" | "series") {
        return;
    }
    let Some(base) = core::read(|tv| {
        let mut addons = tv.ctx.profile.addons.iter();
        let has = |addon: &&stremio_core::types::addon::Descriptor| addon.manifest.catalogs.iter().any(|catalog| catalog.id == "top" && catalog.r#type == kind && catalog.extra.iter().any(|extra| extra.name == "genre"));
        addons.find(has).map(|addon| addon.transport_url.clone())
    })
    .flatten() else {
        return;
    };
    let (id, kind) = (id.to_owned(), kind.to_owned());
    env::spawn(async move {
        let asked = genres.into_iter().map(|genre| {
            TvEnv::addon_transport(&base).resource(&ResourcePath { resource: "catalog".into(), r#type: kind.clone(), id: "top".into(), extra: vec![ExtraValue { name: "genre".into(), value: genre }] })
        });
        let lists: Vec<Vec<MetaItemPreview>> = futures::future::join_all(asked)
            .await
            .into_iter()
            .map(|answer| match answer {
                Ok(ResourceResponse::Metas { metas }) => metas,
                _ => vec![],
            })
            .collect();
        let found: Vec<Item> = alike(&id, &lists).into_iter().map(from_preview).collect();
        crate::app::later(move |tv| {
            if tv.film.id == id {
                tv.film.related = found;
            }
        });
    });
}

/// Those in every list first, then the rest in turn; each once, never itself.
fn alike<'a>(id: &str, lists: &'a [Vec<MetaItemPreview>]) -> Vec<&'a MetaItemPreview> {
    let shared = |item: &MetaItemPreview| lists.len() > 1 && lists.iter().all(|list| list.iter().any(|other| other.id == item.id));
    let longest = lists.iter().map(Vec::len).max().unwrap_or_default();
    let in_turn = || (0..longest).flat_map(|row| lists.iter().filter_map(move |list| list.get(row)));
    let mut picked: Vec<&MetaItemPreview> = Vec::with_capacity(RELATED);
    for item in in_turn().filter(|item| shared(item)).chain(in_turn().filter(|item| !shared(item))) {
        if picked.len() == RELATED {
            break;
        }
        if item.id != id && !picked.iter().any(|other| other.id == item.id) {
            picked.push(item);
        }
    }
    picked
}

/// Which episodes of an anime are filler: a small mark on them, nothing more.
fn ask_marks(film: &Film) {
    let (id, name) = (film.id.clone(), film.name.clone());
    let parts: Vec<filler_list::Episode> = film.parts.iter().map(|part| filler_list::Episode { id: part.id.clone(), title: part.title.clone(), released: part.video.released }).collect();
    env::spawn(async move {
        if let Some(marks) = filler_list::marks(&id, &name, &parts).await {
            crate::app::later(move |tv| {
                if tv.film.id == id {
                    tv.film.marks = marks;
                }
            });
        }
    });
}

// ------------------------------------------------------------------------------- how it looks

const SAID: (f32, f32, f32) = (560., 226., 40.);
const ROUND: (f32, f32, f32) = (190., 190., 56.);

impl Row {
    /// How much room all of it takes.
    fn high(self) -> f32 {
        UNDER
            + match self {
                Self::Parts => WIDE.1 + 250.,
                Self::Friends => SAID.1 + 84.,
                Self::Related => TALL.1 + 98.,
                Self::Cast => ROUND.1 + 138.,
                Self::About => 370.,
            }
    }
}

pub fn draw(tv: &mut Tv, g: &mut Gfx) {
    let film = &tv.film;
    if fresh(&film.id) {
        g.put("come", 0, 0.);
    }
    let come = g.glide("come", 0, 1., 1.0);
    let below = film.spot != Spot::Buttons;
    let away = g.glide("film away", 0, if below { 1. } else { 0. }, 1.8);
    let trailer = g.glide("trailer", 0, if tv.trailer.on { 1. } else { 0. }, 0.9);
    let whole = g.glide("whole", 0, if tv.trailer.full { 1. } else { 0. }, 1.4);
    let link = if pictures::missing(&film.back, Size::Full) { &film.other } else { &film.back };
    backdrop(link, &film.other, g, away * 0.9, 0., 1. - trailer);
    if tv.trailer.full && !tv.trailer.on {
        g.rect(rect(0., 0., W, H), 0., black(0.45 * whole));
    }
    let shows = 1. - whole;
    if whole > 0.5 {
        if !tv.trailer.on {
            busy_or(g, whole);
        } else if tv.trailer.paused {
            g.look();
            let to = rect(W / 2. - 60., H / 2. - 60., 120., 120.);
            g.glass(to, Glass::default());
            g.sign("play", to.cx() + 4., to.cy(), 56., WHITE);
        }
    }
    if shows < 0.01 {
        return;
    }
    if let (Spot::Shelf(place), rows) = (film.spot, film.rows()) {
        // The colours of what is looked at.
        let picture = match rows.get(place) {
            Some(Row::Related) => film.related.get(film.col(Row::Related)).map(|item| item.card.as_str()),
            _ => Some(film.poster.as_str()),
        };
        ambient(g, picture.unwrap_or_default(), Size::Poster, away * 0.85);
    }
    g.gradient(rect(0., 0., 1250., H), 0., black(0.60 * (1. - away) * shows), black(0.), (1., 0.));
    // (Dark enough where the words are, whatever picture it is: from there on it goes on more slowly.)
    let dark = (1. - away * 0.6) * shows;
    g.gradient(rect(0., 300., W, 420.), 0., black(0.), black(0.56 * dark), (0., 1.));
    g.gradient(rect(0., 720., W, H - 720.), 0., black(0.56 * dark), black(0.88 * dark), (0., 1.));

    // Where each shelf is, and how far the page has gone up.
    let rows = film.rows();
    let mut y = FIRST;
    let tops: Vec<f32> = rows
        .iter()
        .map(|row| {
            let top = y;
            y += row.high();
            top
        })
        .collect();
    let end = (y - H).max(FIRST - 420.);
    let wanted = match film.spot {
        Spot::Buttons => 0.,
        Spot::Seasons => upto(FIRST),
        Spot::Shelf(place) => tops.get(place).map_or(0., |top| upto(*top)),
    };
    let up = g.glide("film scroll", 0, wanted.min(end), 1.9);
    top_part(tv, g, up, (1. - away) * shows, come);
    if shows < 0.5 {
        return;
    }
    for (place, (row, top)) in rows.iter().zip(&tops).enumerate() {
        let y = top - up + 40. * (1. - (come * 1.5 - 0.5).clamp(0., 1.));
        if y > H + 20. || y + row.high() < -40. {
            continue;
        }
        let here = tv.film.spot == Spot::Shelf(place) && !tv.out;
        match row {
            Row::Parts => parts(tv, g, y, here),
            Row::Friends => said(tv, g, y, here),
            Row::Related => related(tv, g, y, here),
            Row::Cast => cast(tv, g, y, here),
            Row::About => about_it(tv, g, y, here),
        }
    }
    if tv.film.busy && tv.film.rows().is_empty() {
        draw::waiting_row(g, FIRST, WIDE, 1.);
    }
}

fn busy_or(g: &mut Gfx, there: f32) {
    if there > 0.9 {
        draw::busy(g, W / 2., H / 2.);
    }
}

/// Another title than the last time.
fn fresh(id: &str) -> bool {
    thread_local!(static WHICH: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });
    WHICH.with_borrow_mut(|which| {
        let new = which != id;
        if new {
            id.clone_into(which);
        }
        new
    })
}

fn top_part(tv: &Tv, g: &mut Gfx, up: f32, there: f32, come: f32) {
    let film = &tv.film;
    let part = |place: f32| {
        let k = (come * 1.6 - place * 0.15).clamp(0., 1.);
        (k * (there * 1.3 - 0.3).max(0.), 30. * (1. - k))
    };
    let quiet = 1. - g.glide("quiet", 0, if tv.trailer.on { 1. } else { 0. }, 0.9);
    let y = |v: f32| v - up;
    let low = 104. * (1. - quiet);
    if there > 0.01 && y(716.) > -200. {
        let (alpha, down) = part(0.);
        title(g, &film.name, &film.logo, SIDE, y(520.) + down + low, alpha, (680., 210.));
        let (alpha, down) = part(1.);
        g.text(&film.line, SIDE, y(562.) + down + low, font(27., 600).color(white(0.88 * alpha)));
        let (alpha, down) = part(2.);
        g.text(&film.words, SIDE, y(606.) + down, font(27., 500).within(940., 3).color(white(0.84 * alpha * draw::told(quiet))));
        // On the right: who is in it, and what friends gave it.
        let (x, wide) = (1280., W - SIDE - 1280.);
        let mut line = y(673.) + down;
        let makers = film.makers.first().map(|(what, who)| (*what, who.clone()));
        let cast = (!film.cast.is_empty()).then(|| ("Starring", film.cast.iter().take(3).cloned().collect::<Vec<_>>().join(", ")));
        let words: Vec<_> = makers.into_iter().chain(cast).collect();
        for (what, who) in words {
            let place = g.text(what, x, line, font(24., 600).color(white(0.66 * alpha * quiet))) + 12.;
            g.text(&who, x + place, line, font(24., 600).within(wide - place, 1).color(white(0.95 * alpha * quiet)));
            line -= 40.;
        }
        let mut at = x;
        for said in film.friends.iter().take(4) {
            face(g, &said.picture, &said.name, rect(at, line - 34., 52., 52.), alpha * quiet);
            if said.stars > 0. {
                g.sign("star", at + 72., line - 8., 24., [1., 0.80, 0.28, alpha * quiet]);
                let wide = g.text(&format!("{}", said.stars), at + 88., line - 8., font(25., 700).color(white(alpha * quiet)));
                at += 118. + wide;
            } else {
                at += 76.;
            }
        }
    }
    let (alpha, down) = part(3.);
    if y(716.) > -100. && there > 0.3 {
        g.look();
        let y = y(716.) + down;
        let mut x = SIDE;
        for (i, (what, sign, words)) in film.buttons().into_iter().enumerate() {
            let wide = if what == Do::Play { button_wide(g, words).max(236.) } else { button_wide(g, words) };
            let on = film.spot == Spot::Buttons && film.button == i && !tv.out && alpha > 0.1;
            button(g, 11 + what as usize, rect(x, y, wide, 78.), on, sign, words);
            x += wide + 26.;
        }
    }
}

fn head(g: &mut Gfx, which: usize, words: &str, y: f32, here: bool) {
    let room = g.glide("room", which ^ 7919, if here { 1. } else { 0. }, 2.4);
    let y = y + 22. - 14. * room;
    g.text(words, SIDE, y, HEAD.color(white(draw::edge(y))));
}

fn slide(g: &mut Gfx, row: Row, col: usize, many: usize, size: (f32, f32, f32), before: usize) -> f32 {
    draw::slide(g, row as usize + 40, col, many, size, before)
}

fn parts(tv: &Tv, g: &mut Gfx, y: f32, here: bool) {
    let film = &tv.film;
    // The seasons.
    let names: Vec<String> = film.seasons.iter().map(|season| if *season == 0 { "Specials".to_owned() } else { format!("Season {season}") }).collect();
    let face = font(33., 700);
    let widths: Vec<f32> = names.iter().map(|name| g.wide(name, face) + 54.).collect();
    let to_here: f32 = widths[..film.season.min(widths.len())].iter().sum();
    let mut x = SIDE - g.glide("seasons", 0, (to_here - 900.).max(0.), 2.);
    let on = g.glide("on seasons", 0, if film.spot == Spot::Seasons { 1. } else { 0. }, 3.);
    let (at, wide) = (g.spring("season x", 0, to_here, 3., 0.85), g.spring("season w", 0, widths.get(film.season).copied().unwrap_or(0.), 3., 0.85));
    let line = y + 14.;
    let pill = rect(x - 27. + at + 3., line - 33., wide - 6., 66.).times(1. + 0.04 * on);
    g.shadow(pill.moved(0., 10.), 33., 40., 0.28 * on);
    g.rect(pill, 33., white(0.95 * on));
    for (i, name) in names.iter().enumerate() {
        let ink = if i == film.season { mix(WHITE, INK, on) } else { white(0.46) };
        if x < W && x + widths[i] > 0. {
            g.text(name, x, line, face.color(ink));
        }
        x += widths[i];
    }
    // The episodes.
    let size @ (w, h, gap) = WIDE;
    let col = film.col(Row::Parts);
    let many = film.in_season.len();
    let slide = draw::slide(g, 60 + film.season, col, many, size, 1);
    for c in over(many, col) {
        let to = rect(SIDE + c as f32 * (w + gap) - slide, y + UNDER, w, h);
        if to.x > W + 60. || to.x + w < -60. {
            continue;
        }
        let part = &film.parts[film.in_season[c]];
        let on = here && c == col;
        let which = hash(&part.id);
        let (now, k) = wide_card(g, which, to, on, tv.lean, &part.picture, &film.back, part.progress, part.veiled);
        if part.seen {
            let (x, y) = (now.x + now.w - 38. * k, now.y + 38. * k);
            g.rect(rect(x - 18., y - 18., 36., 36.), 18., white(0.94));
            g.sign("tick", x, y, 24., INK);
        }
        if let Some(mark) = film.marks.get(&part.id) {
            tag(g, mark.word(), now.x + 18. * k, now.y + 18. * k, k, 1.);
        }
        let down = g.glide("part down", which, if on { 14. } else { 0. }, 3.);
        let y = to.y + h + 38. + down;
        g.text(&format!("Episode {}", part.episode), to.x + 2., y, font(23., 600).color(white(0.62)));
        g.text(&part.title, to.x + 2., y + 35., font(27., 700).within(w, 1));
        g.text(if part.veiled { "" } else { &part.words }, to.x + 2., y + 71., font(23., 500).within(w, 3).color(white(0.62)));
    }
}

/// One who wrote something has a wider card than one who only gave stars.
fn said_wide(one: &Said) -> f32 {
    if one.said.is_empty() { 410. } else { SAID.0 }
}

fn said(tv: &Tv, g: &mut Gfx, y: f32, here: bool) {
    let film = &tv.film;
    head(g, 1, "Your Friends", y, here);
    let (_, h, gap) = SAID;
    let col = film.col(Row::Friends).min(film.friends.len() - 1);
    let left = |c: usize| film.friends[..c].iter().map(|one| said_wide(one) + gap).sum::<f32>();
    let whole = left(film.friends.len()) - gap;
    let most = (whole - (W - 2. * SIDE)).max(0.);
    let slide = g.glide("slide", Row::Friends as usize + 40, (left(col) - 300.).clamp(0., most), 2.);
    for c in over(film.friends.len(), col) {
        let one = &film.friends[c];
        let w = said_wide(one);
        let to = rect(SIDE + left(c) - slide, y + UNDER, w, h);
        if to.x > W + 60. || to.x + w < -60. {
            continue;
        }
        let lit = g.spring("said", c, if here && c == col { 1. } else { 0. }, 3., 0.78);
        let now = to.times(1. + 0.035 * lit);
        let on = lit.clamp(0., 1.);
        if here && c == col {
            draw::set_spot(now);
        }
        g.shadow(now.moved(0., 16. * lit), 28., 60., 0.34 * on);
        g.rect(now, 28., mix(white(0.12), white(0.96), on));
        let ink = mix(WHITE, INK, on);
        // (Who said nothing: in the middle of the card.)
        let y = now.y + if one.said.is_empty() { now.h / 2. - 34. } else { 26. };
        face(g, &one.picture, &one.name, rect(now.x + 28., y, 68., 68.), 1.);
        g.text(&one.name, now.x + 114., y + if one.stars > 0. { 20. } else { 34. }, font(27., 700).within(w - 150., 1).color(ink));
        if one.stars > 0. {
            stars_on(g, now.x + 113., y + 54., 24., one.stars, 1., on);
        }
        if one.said.is_empty() {
            continue;
        }
        let words = if one.spoils { "This review may contain spoilers." } else { &one.said };
        g.text(words, now.x + 28., now.y + 128., font(24., 500).within(w - 56., 3).color(fade(ink, if one.spoils { 0.5 } else { 0.78 })));
    }
}

fn related(tv: &Tv, g: &mut Gfx, y: f32, here: bool) {
    let film = &tv.film;
    head(g, 2, "Related", y, here);
    let size @ (w, h, gap) = TALL;
    let col = film.col(Row::Related);
    let slide = slide(g, Row::Related, col, film.related.len(), size, 2);
    for c in over(film.related.len(), col) {
        let to = rect(SIDE + c as f32 * (w + gap) - slide, y + UNDER, w, h);
        if to.x > W + 60. || to.x + w < -60. {
            continue;
        }
        let item = &film.related[c];
        let which = hash(&item.id) ^ 5;
        poster(g, which, to, here && c == col, tv.lean, item);
        draw::named(g, which, to, here && c == col, &item.name);
    }
}

fn cast(tv: &Tv, g: &mut Gfx, y: f32, here: bool) {
    let film = &tv.film;
    head(g, 3, "Cast", y, here);
    let size @ (w, h, gap) = ROUND;
    let col = film.col(Row::Cast);
    let slide = slide(g, Row::Cast, col, film.cast.len(), size, 3);
    for c in over(film.cast.len(), col) {
        let to = rect(SIDE + c as f32 * (w + gap) - slide, y + UNDER + 6., w, h);
        if to.x > W + 60. || to.x + w < -60. {
            continue;
        }
        let name = &film.cast[c];
        player_of(g, 9000 + c, to, here && c == col, name, film.faces.get(name).map_or("", String::as_str), 1.);
    }
}

/// Somebody who plays in it: a round picture that lifts, and the name.
pub fn player_of(g: &mut Gfx, which: usize, to: Rect, on: bool, name: &str, picture: &str, alpha: f32) {
    let lift = g.spring("lift", which, if on { 1. } else { 0. }, 2.6, 0.72);
    let press = g.glide("press", 0, 0., 5.) * if on { 1. } else { 0. };
    let now = to.times(1. + 0.10 * lift - 0.05 * press);
    if on {
        draw::set_spot(now);
    }
    g.shadow(now.moved(0., 20. * lift), now.w / 2., 60., 0.5 * lift.max(0.) * alpha);
    match pictures::get(g, picture, Size::Portrait) {
        Some((tex, there)) => {
            if there < 1. {
                face(g, "", name, now, (1. - there) * alpha);
            }
            g.picture(&tex, now, Look { radius: now.w / 2., tint: white(there * alpha), shine: lift.max(0.) * 0.7, ..Default::default() });
        }
        None => face(g, "", name, now, alpha),
    }
    g.text(name, to.cx(), to.y + to.h + 36. + 10. * lift.max(0.), font(24., 600).center().within(to.w + 44., 2).color(white((0.72 + 0.28 * lift.clamp(0., 1.)) * alpha)));
}

fn about_it(tv: &Tv, g: &mut Gfx, y: f32, here: bool) {
    let film = &tv.film;
    head(g, 4, "About", y, here);
    let lit = g.spring("about", 0, if here { 1. } else { 0. }, 3., 0.78);
    let on = lit.clamp(0., 1.);
    let to = rect(SIDE, y + UNDER, 1000., 244.);
    let now = to.times(1. + 0.02 * lit);
    if here {
        draw::set_spot(now);
    }
    g.shadow(now.moved(0., 16. * lit), 28., 60., 0.34 * on);
    g.rect(now, 28., mix(white(0.12), white(0.96), on));
    let ink = mix(WHITE, INK, on);
    g.text(&film.name, now.x + 36., now.y + 50., font(31., 700).within(900., 1).color(ink));
    g.text(&film.words, now.x + 36., now.y + 98., font(26., 500).within(928., 4).color(fade(ink, 0.78)));
    let (mut at, x) = (y + UNDER + 50., 1160.);
    for (what, is) in film.facts.iter().map(|(what, is)| (*what, is)).chain(film.makers.iter().map(|(what, who)| (*what, who))).take(4) {
        g.text(what, x, at, font(23., 600).color(white(0.62)));
        g.text(is, x, at + 31., font(25., 600).within(W - SIDE - x, 1));
        at += 76.;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_larger_face() {
        assert_eq!(larger("https://upload.wikimedia.org/a/60px-x.jpg"), "https://upload.wikimedia.org/a/330px-x.jpg");
        assert_eq!(larger("https://upload.wikimedia.org/a/whole.jpg"), "https://upload.wikimedia.org/a/whole.jpg");
        assert_eq!(larger(""), "");
    }

    #[test]
    fn alike_but_not_itself() {
        let one = |id: &str| -> MetaItemPreview { serde_json::from_value(serde_json::json!({"id": id, "type": "movie", "name": id})).unwrap() };
        let lists = [vec![one("a"), one("b"), one("c")], vec![one("d"), one("c"), one("a")]];
        assert_eq!(alike("a", &lists).iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["c", "d", "b"]);
    }
}
