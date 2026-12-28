//! The search: Apple's keyboard, titles and people while one types, and rows of what was found.

use crate::{
    app::{Item, Page, Tab, Tv, Zone, hub, kind_name},
    core,
    draw::{self, face},
    env,
    home::Home,
    keys::{Key, Keys},
    people_find::{self, Person},
    pictures::{self, Size},
    player::{self, Order},
};
use std::time::Duration;
use tvkit::*;

const IDEAS: usize = 6;
const BEFORE: usize = 6;
/// How long nobody types before it is asked.
const RESTS: Duration = Duration::from_millis(420);

#[derive(Clone, Debug, PartialEq)]
enum Idea {
    Title(Item, String),
    Person(Person),
    /// Looked for before.
    Before(String),
}

pub struct Search {
    pub words: String,
    pub keys: Keys,
    /// The remote is on what is suggested, not on the keyboard.
    low: bool,
    ideas: Vec<Idea>,
    at: usize,
    people: Vec<Person>,
    /// Whose films these are: a page of their own, without the keyboard.
    pub who: Option<Person>,
    /// What was typed before that.
    typed: String,
    /// The title whose page their name was on, the ones before that, and the page of rows under it all.
    came: Option<(Item, Vec<Item>, Tab, Home)>,
}

impl Default for Search {
    fn default() -> Self {
        Self { words: String::new(), keys: Keys::new(false, false), low: false, ideas: vec![], at: 0, people: vec![], who: None, typed: String::new(), came: None }
    }
}

impl Search {
    pub fn suggests(&self) -> bool {
        !self.ideas.is_empty() || !self.people.is_empty()
    }
}

/// The latest searches, without those that were only the way to a longer one.
fn latest(mut all: Vec<(String, chrono::DateTime<chrono::Utc>)>) -> Vec<String> {
    all.sort_by_key(|(_, when)| std::cmp::Reverse(*when));
    let mut out: Vec<String> = Vec::new();
    for (query, _) in all {
        let query = query.trim().to_owned();
        let small = query.to_lowercase();
        if !query.is_empty() && !out.iter().any(|other| other.to_lowercase().starts_with(&small)) {
            out.push(query);
        }
        if out.len() == BEFORE {
            break;
        }
    }
    out
}

impl Tv {
    pub fn open_search(&mut self) {
        self.search.came = None;
        if self.search.who.take().is_some() {
            self.search.words = std::mem::take(&mut self.search.typed);
        }
        self.search.keys = Keys::new(self.mic, false);
        self.search.low = false;
        // (The list of titles comes once: before the first letter, so that it is there for the second.)
        core::ideas("", 1);
        self.fill_ideas();
    }

    /// A letter from a real keyboard.
    pub fn search_typed(&mut self, key: &str) {
        if key == "delete" {
            self.search.words.pop();
        } else if let Some(c) = key.chars().next().filter(|c| c.is_alphanumeric() || " -'.:&".contains(*c)) {
            self.search.words.push(c);
        } else {
            return;
        }
        self.home.zone = Zone::Top;
        self.look();
    }

    /// Said into the remote.
    pub fn spoken(&mut self, words: &str) {
        let words = words.trim();
        if words.is_empty() {
            return self.say("Sorry, I didn’t catch that");
        }
        if self.typing.is_some() {
            return self.typing_heard(words);
        }
        if self.page == Page::Rows && self.tab == Tab::Search {
            words.clone_into(&mut self.search.words);
            self.look();
        }
    }

    /// The internet is back.
    pub fn search_again(&mut self) {
        let words = self.search.words.trim();
        if self.home.lines.is_empty() && words.chars().count() > 1 {
            core::act(Some(core::StremioField::Search), stremio_core::runtime::msg::Action::Unload);
            core::search(words);
        }
    }

    /// Something was typed: suggestions at once, and the search when nobody types any more.
    fn look(&mut self) {
        self.search.who = None;
        self.search.came = None;
        self.search.at = 0;
        let words = self.search.words.trim().to_owned();
        core::ideas(&words, IDEAS);
        self.fill_ideas();
        after("look", RESTS, move |tv: &mut Self| {
            let words = tv.search.words.trim().to_owned();
            let many = words.chars().count();
            if many > 1 {
                core::search(&words);
            }
            tv.leave_rows();
            tv.home.busy = many > 1;
            tv.fill();
            if many > 2 && tv.set.people {
                tv.look_for_people(words);
            } else {
                tv.search.people.clear();
                tv.fill_ideas();
            }
        });
    }

    fn look_for_people(&mut self, words: String) {
        env::spawn(async move {
            let found = people_find::find(&words).await;
            crate::app::later(move |tv| {
                if tv.search.words.trim() == words {
                    tv.search.people = found;
                    tv.fill_ideas();
                }
            });
        });
    }

    pub fn fill_ideas(&mut self) {
        if self.search.who.is_some() {
            self.search.ideas.clear();
            self.search.low = false;
            return;
        }
        let words = self.search.words.trim().to_owned();
        let small = words.to_lowercase();
        let mut ideas: Vec<Idea> = if words.is_empty() {
            let all = core::read(|tv| tv.ctx.search_history.items.iter().map(|(query, when)| (query.clone(), *when)).collect()).unwrap_or_default();
            latest(all).into_iter().map(Idea::Before).collect()
        } else {
            core::read(|tv| {
                tv.ideas
                    .search_results
                    .iter()
                    .filter(|_| !small.is_empty())
                    .map(|one| {
                        let poster = one.poster.as_ref().map(ToString::to_string).unwrap_or_else(|| hub(&one.id, "poster"));
                        let item = Item { kind: one.r#type.clone(), id: one.id.clone(), name: one.name.clone(), card: poster.clone(), other: poster, back: hub(&one.id, "background"), logo: hub(&one.id, "logo"), line: kind_name(&one.r#type), ..Item::default() };
                        Idea::Title(item, one.release_info.clone().unwrap_or_default())
                    })
                    .collect()
            })
            .unwrap_or_default()
        };
        // Somebody's name nearly typed out: then it's them that is looked for.
        for person in self.search.people.iter().filter(|_| !words.is_empty()).rev() {
            let first = small.contains(' ') && person.name.to_lowercase().starts_with(&small);
            let place = if first { 0 } else { ideas.len().min(3) };
            ideas.insert(place, Idea::Person(person.clone()));
        }
        ideas.truncate(IDEAS + 1);
        let search = &mut self.search;
        search.ideas = ideas;
        search.at = search.at.min(search.ideas.len().saturating_sub(1));
        search.low &= !search.ideas.is_empty();
    }

    /// Everything somebody was in.
    pub fn search_person(&mut self, name: &str, picture: &str) {
        self.stop_trailer();
        let before = std::mem::take(&mut self.film);
        let came = if self.page == Page::Title { Some((before.item(), before.trail, self.tab, std::mem::take(&mut self.home))) } else { self.search.came.take() };
        self.page = Page::Rows;
        if self.tab != Tab::Search {
            self.tab = Tab::Search;
            self.open_search();
            self.search.words.clear();
        }
        self.search.came = came;
        if self.search.who.is_none() {
            self.search.typed = std::mem::take(&mut self.search.words);
        }
        self.leave_rows();
        self.home.zone = Zone::Top;
        self.home.busy = true;
        self.search.words = name.to_owned();
        self.search.low = false;
        self.search.who = Some(Person { name: name.to_owned(), note: String::new(), picture: picture.to_owned() });
        self.fill_ideas();
        core::search(name);
        self.fill();
        let (name, wanted) = (name.to_owned(), self.set.people);
        env::spawn(async move {
            if !wanted {
                return;
            }
            let found = people_find::find(&name).await;
            let Some(person) = found.into_iter().find(|person| person.name.eq_ignore_ascii_case(&name)) else { return };
            crate::app::later(move |tv| {
                if let Some(who) = tv.search.who.as_mut().filter(|who| who.name == person.name) {
                    who.note = person.note;
                    if who.picture.is_empty() {
                        who.picture = person.picture;
                    }
                }
            });
        });
    }

    /// From somebody's films back to the title where their name was, or to what was typed.
    pub fn leave_person(&mut self) {
        self.search.who = None;
        let typed = std::mem::take(&mut self.search.typed);
        match self.search.came.take() {
            Some((item, trail, tab, home)) => {
                self.search.words.clear();
                (self.tab, self.home) = (tab, home);
                self.show_title(&item, false, trail);
            }
            None => {
                self.search.words = typed;
                self.leave_rows();
                self.home.zone = Zone::Top;
                self.look();
            }
        }
    }

    pub fn press_search(&mut self, key: &str) {
        let has_rows = !self.home.lines.is_empty();
        if self.search.who.is_some() {
            // (Nothing here to choose from until the rows are there.)
            match key {
                "down" | "ok" if has_rows => self.home.zone = Zone::Rows,
                "left" => self.open_side(),
                _ => {}
            }
            return;
        }
        let search = &mut self.search;
        if search.low {
            match key {
                "left" => search.at = search.at.saturating_sub(1),
                "right" => search.at = (search.at + 1).min(search.ideas.len().saturating_sub(1)),
                "up" | "back" => search.low = false,
                "down" if has_rows => {
                    self.home.zone = Zone::Rows;
                    self.home.row = 0;
                }
                "ok" => match search.ideas.get(search.at).cloned() {
                    Some(Idea::Title(item, _)) => self.open(&item, false),
                    Some(Idea::Person(person)) => self.search_person(&person.name, &person.picture),
                    Some(Idea::Before(words)) => {
                        search.words = words;
                        search.low = false;
                        self.look();
                    }
                    None => {}
                },
                _ => {}
            }
            return;
        }
        match key {
            "left" | "right" if search.keys.go(key) => {}
            "right" => {}
            "down" if !search.ideas.is_empty() => search.low = true,
            "down" if has_rows => {
                self.home.zone = Zone::Rows;
                self.home.row = 0;
            }
            "ok" => {
                match search.keys.ok() {
                    Some(Key::Letter(letter)) => search.words.push(letter),
                    Some(Key::Space) => search.words.push(' '),
                    Some(Key::Delete) => {
                        search.words.pop();
                    }
                    Some(Key::Mic) => return player::tell(Order::Listen),
                    Some(Key::Other | Key::Done) | None => return,
                }
                self.look();
            }
            // First what was typed goes, then one leaves.
            "back" if !search.words.is_empty() => {
                search.words.clear();
                self.look();
            }
            "up" | "back" | "left" => self.open_side(),
            _ => {}
        }
    }
}

/// Where the first row begins: under the suggestions, when there are some.
pub fn under(tv: &Tv, g: &mut Gfx) -> f32 {
    if tv.search.who.is_some() {
        return 300.;
    }
    g.glide("under ideas", 0, if tv.search.ideas.is_empty() { 344. } else { 436. }, 2.4)
}

/// Somebody, over the rows of what they were in.
fn person(g: &mut Gfx, who: &Person, y: f32) {
    let there = g.glide("person", hash(&who.name), 1., 2.);
    let (name, note) = (font(66., 700), font(27., 600));
    let wide = g.wide(&who.name, name).max(g.wide(&who.note, note));
    let x = W / 2. - (wide + 206.) / 2.;
    let to = rect(x, y - 85., 170., 170.);
    g.shadow(to.moved(0., 14.), 85., 50., 0.4);
    match pictures::get(g, &who.picture, Size::Portrait) {
        Some((tex, come)) => {
            if come < 1. {
                face(g, "", &who.name, to, 1.);
            }
            g.picture(&tex, to, Look { radius: 85., tint: white(come), ..Default::default() });
        }
        None => face(g, "", &who.name, to, 1.),
    }
    // (The words make room when it's known what they do.)
    let up = 24. * g.glide("person note", hash(&who.name), if who.note.is_empty() { 0. } else { 1. }, 2.4);
    g.text(&who.name, x + 206., y - up, name.color(white(there)));
    g.text(&who.note, x + 209., y + 32., note.color(white(0.66 * up / 24.)));
}

pub fn draw(tv: &Tv, g: &mut Gfx, scroll: f32) {
    let search = &tv.search;
    let y = 130. - scroll;
    // (Going up, it is gone before it would be cut.)
    let there = (1. - scroll / 130.).clamp(0., 1.);
    let on = tv.home.zone == Zone::Top && tv.side.is_none();
    if let Some(who) = &search.who {
        return person(g, who, 156. - scroll);
    }
    {
        let empty = search.words.is_empty();
        let words = if empty { "Movies, TV Shows, and People" } else { &search.words };
        let wide = g.text(words, W / 2., y, (if empty { font(48., 600) } else { font(57., 700) }).center().within(1500., 1).color(white(if empty { 0.40 } else { 1. } * there)));
        if !empty && on && !search.low {
            g.rect(rect(W / 2. + wide / 2. + 8., y - 30., 4., 60.), 2., white(0.9 * there));
        }
    }
    g.look();
    search.keys.draw(g, y + 118., on && !search.low, there);
    // What it could be.
    let there = there * g.glide("ideas", 0, if search.ideas.is_empty() { 0. } else { 1. }, 2.6);
    if there < 0.01 {
        return;
    }
    let y = y + 226.;
    let size = |g: &mut Gfx, idea: &Idea| {
        let face = font(27., 600);
        match idea {
            Idea::Title(item, year) => g.wide(&item.name, face).min(420.) + if year.is_empty() { 0. } else { g.wide(year, font(24., 600)) + 14. } + 52.,
            Idea::Person(person) => g.wide(&person.name, face).min(420.) + 104.,
            Idea::Before(words) => g.wide(words, face).min(420.) + 88.,
        }
    };
    let widths: Vec<f32> = search.ideas.iter().map(|idea| size(g, idea)).collect();
    let gap = 18.;
    let whole: f32 = widths.iter().sum::<f32>() + gap * (widths.len().saturating_sub(1)) as f32;
    let to_here: f32 = widths[..search.at.min(widths.len())].iter().map(|w| w + gap).sum();
    let from = ((W - whole) / 2.).max(draw::SIDE);
    let mut x = from - g.glide("ideas slide", 0, (to_here - 1100.).clamp(0., (whole - (W - 2. * draw::SIDE)).max(0.)), 2.4);
    for (i, (idea, wide)) in search.ideas.iter().zip(&widths).enumerate() {
        let on = on && search.low && i == search.at;
        let lit = g.spring("idea", i, if on { 1. } else { 0. }, 3.2, 0.78);
        let to = rect(x, y - 33., *wide, 66.).times(1. + 0.05 * lit);
        if on {
            draw::set_spot(to);
        }
        if lit > 0.02 {
            g.shadow(to.moved(0., 10. * lit), 33., 36., 0.28 * lit * there);
        }
        g.glass(to, Glass { cover: white(0.93 * lit.clamp(0., 1.)), alpha: there, ..Default::default() });
        let ink = fade(mix(WHITE, INK, lit.clamp(0., 1.)), there);
        let face_ = font(27., 600).within(420., 1).color(ink);
        match idea {
            Idea::Title(item, year) => {
                let wide = g.text(&item.name, to.x + 26., to.cy(), face_);
                g.text(year, to.x + 40. + wide, to.cy(), font(24., 600).color(fade(ink, 0.55)));
            }
            Idea::Person(person) => {
                face(g, &person.picture, &person.name, rect(to.x + 9., to.cy() - 24., 48., 48.), there);
                g.text(&person.name, to.x + 72., to.cy(), face_);
            }
            Idea::Before(words) => {
                g.sign("clock", to.x + 38., to.cy(), 28., fade(ink, 0.62));
                g.text(words, to.x + 62., to.cy(), face_);
            }
        }
        x += wide + gap;
    }
}

#[cfg(test)]
mod tests {
    use super::latest;
    use chrono::{TimeZone, Utc};

    #[test]
    fn only_whole_searches_are_remembered() {
        let at = |query: &str, second| (query.to_owned(), Utc.timestamp_opt(second, 0).unwrap());
        assert_eq!(latest(vec![at("har", 1), at("harb", 2), at("Harbor", 3), at("dune", 4), at(" ", 9)]), ["dune", "Harbor"]);
    }
}
