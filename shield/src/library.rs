//! The library: everything one has kept, and playlists.

use crate::{
    app::{Item, Page, Tv, from_library},
    core,
    draw::{self, SIDE, TALL, WIDE, ambient, button},
    home::cell,
    lists::{self, List, One},
    menu::{Entry, Grows},
    pictures::{self, Size},
};
use std::collections::VecDeque;
use stremio_core::types::library::LibraryItem;
use tvkit::*;

const ACROSS: usize = 6;
const LISTS_ACROSS: usize = 4;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Chip {
    #[default]
    All,
    Films,
    Series,
    Lists,
    Sort,
    Surprise,
}

const CHIPS: [(Chip, &str); 6] = [(Chip::All, "All"), (Chip::Films, "Movies"), (Chip::Series, "TV Shows"), (Chip::Lists, "Playlists"), (Chip::Sort, ""), (Chip::Surprise, "Surprise Me")];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Sort {
    /// Watched last, or added last.
    #[default]
    Latest,
    Name,
    /// Not seen yet, first.
    New,
}

impl Sort {
    fn name(self) -> &'static str {
        match self {
            Self::Latest => "Latest",
            Self::Name => "A to Z",
            Self::New => "Unwatched",
        }
    }
}

#[derive(Default)]
pub struct Shelf {
    chosen: Chip,
    /// The remote is on the chips, on this one.
    chip: Option<usize>,
    at: usize,
    items: Vec<Item>,
    sort: Sort,
    lists: Vec<List>,
    /// A playlist is open, and the remote is on its buttons or in it.
    open: Option<String>,
    on_buttons: bool,
    button: usize,
    /// What was picked by chance the last time.
    last: String,
}

/// Something not yet seen if there is any, and not the same as last time.
fn any<'a>(items: impl Iterator<Item = &'a LibraryItem>, last: &str) -> Option<&'a LibraryItem> {
    crate::people_find::any(items, last, lists::chance() / 97)
}

impl Shelf {
    /// The page has gone up.
    pub fn is_deep(&self) -> bool {
        self.chip.is_none() && self.open.is_none() && self.at >= if self.chosen == Chip::Lists { LISTS_ACROSS } else { ACROSS }
    }
}

impl Tv {
    pub fn open_library(&mut self) {
        let shelf = &mut self.shelf;
        shelf.chip = Some(CHIPS.iter().position(|(chip, _)| *chip == shelf.chosen).unwrap_or(0));
        shelf.at = 0;
        shelf.open = None;
        self.fill_library();
    }

    pub fn fill_library(&mut self) {
        let (chosen, sort) = (self.shelf.chosen, self.shelf.sort);
        let items = core::read(|tv| {
            let kind = match chosen {
                Chip::Films => "movie",
                Chip::Series => "series",
                _ => "",
            };
            let mut items: Vec<&LibraryItem> = tv.ctx.library.items.values().filter(|item| !item.removed && !item.temp && (kind.is_empty() || item.r#type == kind)).collect();
            items.sort_by_key(|item| std::cmp::Reverse(item.state.last_watched.unwrap_or(item.mtime)));
            match sort {
                Sort::Latest => {}
                Sort::Name => items.sort_by_key(|item| item.name.to_lowercase()),
                Sort::New => items.sort_by_key(|item| item.state.times_watched > 0 || item.state.flagged_watched > 0),
            }
            items.into_iter().map(from_library).collect::<Vec<Item>>()
        })
        .unwrap_or_default();
        let shelf = &mut self.shelf;
        let on = shelf.items.get(shelf.at).map(|item| item.id.clone());
        // (In a playlist, or among them, it is one of those that the remote is on.)
        if shelf.open.is_none() && shelf.chosen != Chip::Lists {
            shelf.at = on.and_then(|id| items.iter().position(|item| item.id == id)).unwrap_or(shelf.at);
        }
        shelf.items = items;
        shelf.lists = lists::all();
        if shelf.open.as_ref().is_some_and(|open| !shelf.lists.iter().any(|list| list.id == *open)) {
            shelf.open = None;
        }
        self.shelf.at = self.shelf.at.min(self.many_here().saturating_sub(1));
        if self.many_here() == 0 && self.shelf.open.is_none() && self.shelf.chip.is_none() {
            self.shelf.chip = Some(CHIPS.iter().position(|(chip, _)| *chip == self.shelf.chosen).unwrap_or(0));
        }
    }

    fn many_here(&self) -> usize {
        let shelf = &self.shelf;
        match &shelf.open {
            Some(open) => shelf.lists.iter().find(|list| list.id == *open).map_or(0, |list| list.items.len()),
            None if shelf.chosen == Chip::Lists => shelf.lists.len(),
            None => shelf.items.len(),
        }
    }

    pub fn press_library(&mut self, key: &str) {
        if let Some(open) = self.shelf.open.clone() {
            return self.press_list(&open, key);
        }
        let many = self.many_here();
        let across = if self.shelf.chosen == Chip::Lists { LISTS_ACROSS } else { ACROSS };
        let shelf = &mut self.shelf;
        if let Some(chip) = shelf.chip {
            match key {
                "left" if chip > 0 => shelf.chip = Some(chip - 1),
                "right" if chip + 1 < CHIPS.len() => shelf.chip = Some(chip + 1),
                "right" => {}
                "down" if many > 0 => {
                    shelf.chip = None;
                    shelf.at = shelf.at.min(many - 1);
                }
                "ok" => match CHIPS[chip].0 {
                    Chip::Sort => {
                        shelf.sort = match shelf.sort {
                            Sort::Latest => Sort::Name,
                            Sort::Name => Sort::New,
                            Sort::New => Sort::Latest,
                        };
                        shelf.at = 0;
                        shelf.items.clear();
                        self.fill_library();
                    }
                    Chip::Surprise => self.surprise(),
                    other => {
                        shelf.chosen = other;
                        shelf.at = 0;
                        shelf.items.clear();
                        self.fill_library();
                    }
                },
                "up" | "back" | "left" => self.open_side(),
                _ => {}
            }
            return;
        }
        let at = shelf.at;
        match key {
            "left" if at % across > 0 => shelf.at -= 1,
            "right" if at % across + 1 < across && at + 1 < many => shelf.at += 1,
            "right" => {}
            "down" if at + across < many => shelf.at += across,
            // (The last row may be shorter than the one above it.)
            "down" if at / across < (many - 1) / across => shelf.at = many - 1,
            "up" if at >= across => shelf.at -= across,
            "up" => shelf.chip = Some(CHIPS.iter().position(|(chip, _)| *chip == shelf.chosen).unwrap_or(0)),
            "back" => {
                shelf.at = 0;
                shelf.chip = Some(CHIPS.iter().position(|(chip, _)| *chip == shelf.chosen).unwrap_or(0));
            }
            "ok" if shelf.chosen == Chip::Lists => {
                if let Some(list) = shelf.lists.get(at) {
                    shelf.open = Some(list.id.clone());
                    shelf.on_buttons = true;
                    shelf.button = 0;
                    shelf.at = 0;
                }
            }
            "ok" => {
                if let Some(item) = shelf.items.get(at).cloned() {
                    self.open(&item, false);
                }
            }
            "left" => self.open_side(),
            _ => {}
        }
    }

    /// The remote's play button.
    pub fn play_of_library(&mut self) {
        let shelf = &self.shelf;
        if shelf.open.is_some() && !shelf.on_buttons {
            return self.press_library("ok");
        }
        if shelf.open.is_none() && shelf.chip.is_none() && shelf.chosen != Chip::Lists && let Some(item) = shelf.items.get(shelf.at).cloned() {
            self.open(&item, true);
        }
    }

    pub fn library_held(&mut self) -> bool {
        let spot = draw::spot();
        let shelf = &self.shelf;
        if let Some(open) = &shelf.open {
            if shelf.on_buttons {
                return false;
            }
            let (open, at) = (open.clone(), shelf.at);
            self.open_menu("", spot, Grows::Beside, move |_| entry_rows(&open, at));
            return true;
        }
        if shelf.chip.is_some() {
            return false;
        }
        if shelf.chosen == Chip::Lists {
            let Some(list) = shelf.lists.get(shelf.at).cloned() else { return false };
            self.open_menu(&list.name.clone(), spot, Grows::Beside, move |_| list_rows(&list));
            return true;
        }
        let Some(item) = shelf.items.get(shelf.at).cloned() else { return false };
        self.title_menu(&item, spot);
        true
    }

    /// Something to watch when nobody can decide.
    fn surprise(&mut self) {
        let (last, chosen) = (self.shelf.last.clone(), self.shelf.chosen);
        let picked = core::read(|tv| {
            let fits = |item: &&LibraryItem| match chosen {
                Chip::Films => item.r#type == "movie",
                Chip::Series => item.r#type == "series",
                _ => matches!(item.r#type.as_str(), "movie" | "series"),
            };
            any(tv.ctx.library.items.values().filter(fits), &last).map(from_library)
        })
        .flatten();
        match picked {
            Some(item) => {
                self.shelf.last.clone_from(&item.id);
                self.open(&item, false);
            }
            None => self.say("Your library is empty"),
        }
    }

    // ------------------------------------------------------------ a playlist

    fn press_list(&mut self, open: &str, key: &str) {
        let many = self.many_here();
        let shelf = &mut self.shelf;
        if shelf.on_buttons {
            match key {
                "up" => shelf.button = shelf.button.saturating_sub(1),
                "down" => shelf.button = (shelf.button + 1).min(3),
                "right" if many > 0 => shelf.on_buttons = false,
                "ok" => match shelf.button {
                    0 | 1 => {
                        let Some(list) = lists::get(open).filter(|list| !list.items.is_empty()) else { return self.say("This playlist is empty") };
                        let items = if self.shelf.button == 1 { lists::shuffled(list.items, lists::chance()) } else { list.items };
                        self.play_list(VecDeque::from(items));
                    }
                    2 => self.name_list(open),
                    _ => self.ask_remove(open),
                },
                "back" | "left" => self.close_list(),
                _ => {}
            }
            return;
        }
        match key {
            "up" if shelf.at > 0 => shelf.at -= 1,
            "down" => shelf.at = (shelf.at + 1).min(many.saturating_sub(1)),
            "left" | "back" => shelf.on_buttons = true,
            "ok" => {
                if let Some(list) = lists::get(open) {
                    // From this one on.
                    let items = list.items.into_iter().skip(shelf.at).collect();
                    self.play_list(items);
                }
            }
            _ => {}
        }
        if many == 0 {
            self.shelf.on_buttons = true;
        }
    }

    fn close_list(&mut self) {
        let shelf = &mut self.shelf;
        shelf.at = shelf.open.take().and_then(|open| shelf.lists.iter().position(|list| list.id == open)).unwrap_or(0);
    }

    fn name_list(&mut self, id: &str) {
        let (id, name) = (id.to_owned(), lists::get(id).map(|list| list.name).unwrap_or_default());
        self.type_words("Playlist Name", "", &name, move |tv, words| {
            lists::rename(&id, &words);
            tv.fill_library();
        });
    }

    fn ask_remove(&mut self, id: &str) {
        let id = id.to_owned();
        self.open_menu("Delete Playlist?", draw::spot(), Grows::Beside, move |_| {
            let id = id.clone();
            vec![
                Entry::new("Cancel", |_, _| {}),
                Entry::new("Remove", move |tv, _| {
                    lists::remove(&id);
                    tv.close_list();
                    tv.fill_library();
                })
                .sign("bin"),
            ]
        });
    }
}

fn list_rows(list: &List) -> Vec<Entry> {
    let play = |mixed: bool| {
        let items = list.items.clone();
        move |tv: &mut Tv, _: i32| {
            let items = if mixed { lists::shuffled(items.clone(), lists::chance()) } else { items.clone() };
            tv.play_list(VecDeque::from(items));
        }
    };
    let (one, other) = (list.id.clone(), list.id.clone());
    vec![
        Entry::new("Play", play(false)).sign("play"),
        Entry::new("Shuffle", play(true)).sign("shuffle"),
        Entry::new("Rename", move |tv, _| tv.name_list(&one)).sign("pencil"),
        Entry::new("Remove", move |tv, _| {
            lists::remove(&other);
            tv.fill_library();
        })
        .sign("bin"),
    ]
}

fn entry_rows(id: &str, at: usize) -> Vec<Entry> {
    let Some(list) = lists::get(id) else { return vec![] };
    let Some(one) = list.items.get(at).cloned() else { return vec![] };
    let shift = |by: isize| {
        let id = id.to_owned();
        move |tv: &mut Tv, _: i32| {
            lists::shift(&id, at, by);
            tv.fill_library();
            tv.shelf.at = at.saturating_add_signed(by);
        }
    };
    let mut rows = vec![Entry::new(if one.kind == "movie" { "Go to Movie" } else { "Go to Show" }, move |tv, _| tv.open(&one.shown(), false)).sign("info")];
    if at > 0 {
        rows.push(Entry::new("Move Up", shift(-1)).sign("up"));
    }
    if at + 1 < list.items.len() {
        rows.push(Entry::new("Move Down", shift(1)).sign("down"));
    }
    let id = id.to_owned();
    rows.push(
        Entry::new("Remove from Playlist", move |tv, _| {
            lists::take_out(&id, at);
            tv.fill_library();
            tv.shelf.at = tv.shelf.at.min(tv.many_here().saturating_sub(1));
            tv.shelf.on_buttons |= tv.many_here() == 0;
        })
        .sign("bin"),
    );
    rows
}

// ------------------------------------------------------------------------------- how it looks

pub fn draw(tv: &mut Tv, g: &mut Gfx) {
    g.gradient(rect(0., 0., W, H), 0., [0.09, 0.10, 0.13, 1.], [0.03, 0.03, 0.04, 1.], (0., 1.));
    let shelf = &tv.shelf;
    let link = match &shelf.open {
        Some(open) => shelf.lists.iter().find(|list| list.id == *open).and_then(|list| list.items.get(shelf.at)).map(|one| one.poster.as_str()),
        None if shelf.chip.is_some() || shelf.chosen == Chip::Lists => None,
        None => shelf.items.get(shelf.at).map(|item| item.card.as_str()),
    };
    if let Some(link) = link {
        ambient(g, link, Size::Poster, 0.9);
    }
    // One page goes as the other comes.
    thread_local!(static LAST: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) });
    if LAST.with_borrow_mut(|last| std::mem::replace(last, shelf.open.clone()) != shelf.open) {
        g.put("list", 0, 0.);
    }
    let come = g.glide("list", 0, 1., 2.);
    if let Some(list) = shelf.open.as_ref().and_then(|open| shelf.lists.iter().find(|list| list.id == *open)) {
        return one_list(tv, list, g, come);
    }
    let there = Page::Rows == tv.page && tv.side.is_none();
    let is_lists = shelf.chosen == Chip::Lists;
    let (across, size, below) = if is_lists { (LISTS_ACROSS, WIDE, 118.) } else { (ACROSS, TALL, 86.) };
    let step = size.1 + below;
    let row = shelf.at / across;
    let top = 176.;
    let wanted = if shelf.chip.is_some() || row == 0 { 0. } else { (top + row as f32 * step + size.1 / 2. - H / 2. - 10.).max(0.) };
    let up = g.glide("library scroll", shelf.chosen as usize, wanted, 1.9);
    let many = if is_lists { shelf.lists.len() } else { shelf.items.len() };
    let first = (((up - top - 40.) / step).floor().max(0.)) as usize * across;
    let last = (((up + H - top) / step).ceil() as usize + 1) * across;
    for i in draw::over(many, shelf.at).filter(|i| (first..last).contains(i)) {
        let to = rect(SIDE + (i % across) as f32 * (size.0 + size.2), top + (i / across) as f32 * step - up + 26. * (1. - come), size.0, size.1);
        let on = there && shelf.chip.is_none() && i == shelf.at;
        if is_lists {
            list_card(g, i, to, on, &shelf.lists[i]);
        } else {
            let item = &shelf.items[i];
            cell(g, hash(&item.id) ^ 77, to, on, tv.lean, item);
        }
    }
    if many == 0 {
        let words = match shelf.chosen {
            Chip::Lists => "No playlists yet. Press and hold OK on a movie, show or episode, then choose Add to Playlist.",
            _ => "Movies and shows you add with + appear here.",
        };
        g.text(words, W / 2., 560., font(33., 500).center().within(1000., 3).color(white(0.62)));
    }
    chips(tv, g, 48. - up, there);
}

fn chips(tv: &Tv, g: &mut Gfx, y: f32, there: bool) {
    let shelf = &tv.shelf;
    if y < -120. {
        return;
    }
    let face = font(29., 700);
    let names: Vec<String> = CHIPS.iter().map(|(chip, name)| if *chip == Chip::Sort { shelf.sort.name().to_owned() } else { (*name).to_owned() }).collect();
    let wide: Vec<f32> = names.iter().zip(CHIPS).map(|(name, (chip, _))| g.wide(name, face) + if matches!(chip, Chip::Sort | Chip::Surprise) { 104. } else { 60. }).collect();
    let tabs: f32 = wide[..4].iter().sum();
    let whole = tabs + 16. + 22. + wide[4] + 22. + wide[5];
    let mut x = W / 2. - whole / 2.;
    g.look();
    g.glass(rect(x, y, tabs + 16., 66.), Glass::default());
    let on = shelf.chip.filter(|_| there);
    // The one that is open is marked; where the remote is, it's white.
    let chosen = CHIPS.iter().position(|(chip, _)| *chip == shelf.chosen).unwrap_or(0);
    let place = |i: usize| x + 8. + wide[..i].iter().sum::<f32>();
    let mark = (g.spring("chip x", 0, place(chosen), 3., 0.86), g.spring("chip w", 0, wide[chosen], 3., 0.86));
    g.rect(rect(mark.0, y + 5., mark.1, 56.), 28., white(0.20));
    let lit = g.glide("chips", 0, if on.is_some_and(|on| on < 4) { 1. } else { 0. }, 3.);
    let at = on.filter(|on| *on < 4).unwrap_or(chosen);
    let pill = (g.spring("chip on x", 0, place(at), 3.4, 0.86), g.spring("chip on w", 0, wide[at], 3.4, 0.86));
    let press = g.glide("press", 0, 0., 5.);
    let pill = rect(pill.0, y + 5., pill.1, 56.).times(1. + 0.05 * lit - 0.04 * press * lit);
    g.shadow(pill.moved(0., 8.), 30., 30., 0.26 * lit);
    g.rect(pill, 30., white(0.95 * lit));
    for i in 0..4 {
        let to = rect(place(i), y + 2., wide[i], 60.);
        let near = if i == at { lit } else { 0. };
        if on == Some(i) {
            draw::set_spot(to);
        }
        g.text(&names[i], to.cx(), to.cy(), face.center().color(mix(white(if i == chosen { 1. } else { 0.72 }), INK, near)));
    }
    x += tabs + 16. + 22.;
    for i in 4..6 {
        let to = rect(x, y, wide[i], 66.);
        button(g, 40 + i, to, on == Some(i), if i == 4 { "down" } else { "shuffle" }, &names[i]);
        x += wide[i] + 22.;
    }
}

/// A playlist's own picture: what is in it, side by side.
fn mosaic(g: &mut Gfx, to: Rect, radius: f32, items: &[One], shine: f32) {
    let mut seen: Vec<&str> = Vec::new();
    for one in items {
        if !one.poster.is_empty() && !seen.contains(&one.poster.as_str()) {
            seen.push(&one.poster);
        }
        if seen.len() == 4 {
            break;
        }
    }
    g.rect(to, radius, [0.17, 0.17, 0.19, 1.]);
    if seen.is_empty() {
        g.sign("lists", to.cx(), to.cy(), to.h * 0.36, white(0.42));
        return;
    }
    // (Only the outer corners are round: each strip is cut out of a picture as large as the whole.)
    let strip = to.w / seen.len() as f32;
    for (i, link) in seen.iter().enumerate() {
        let Some((tex, there)) = pictures::get(g, link, Size::Poster) else { continue };
        let part = rect(to.x + i as f32 * strip, to.y, strip, to.h);
        let cover = Gfx::cover(&tex, part);
        g.clip(Some(rect(part.x, part.y, part.w + 0.5, part.h)));
        // The picture drawn over all of the card, moved so that its strip lies here.
        let look = rect(cover.x - i as f32 * cover.w, cover.y, cover.w * seen.len() as f32, cover.h);
        g.picture(&tex, to, Look { radius, tint: white(there), shine, part: look, ..Default::default() });
    }
    g.clip(None);
}

fn list_card(g: &mut Gfx, i: usize, to: Rect, on: bool, list: &List) {
    let lift = g.spring("lift", 5000 + i, if on { 1. } else { 0. }, 2.6, 0.72);
    let press = g.glide("press", 0, 0., 5.) * if on { 1. } else { 0. };
    let now = to.times(1. + 0.08 * lift - 0.05 * press);
    if on {
        draw::set_spot(now);
    }
    g.shadow(now.moved(0., 24. * lift), 24., 70., 0.5 * lift.max(0.));
    mosaic(g, now, 24., &list.items, lift.max(0.));
    let y = to.y + to.h + 38. + 12. * lift.max(0.);
    g.text(&list.name, to.x + 2., y, font(27., 700).within(to.w, 1));
    g.text(&count(list.items.len()), to.x + 2., y + 33., font(23., 600).color(white(0.58)));
}

fn count(many: usize) -> String {
    match many {
        0 => "Empty".to_owned(),
        1 => "1 title".to_owned(),
        many => format!("{many} titles"),
    }
}

fn one_list(tv: &Tv, list: &List, g: &mut Gfx, come: f32) {
    let shelf = &tv.shelf;
    let aside = 60. * (1. - come);
    let left = rect(SIDE + 40., 190., 520., 293.);
    g.shadow(left.moved(0., 26.), 30., 80., 0.4 * come);
    mosaic(g, left, 30., &list.items, 0.);
    g.text(&list.name, left.cx(), 540., font(45., 700).center().within(560., 1).color(white(come)));
    g.text(&count(list.items.len()), left.cx(), 592., font(26., 600).center().color(white(0.6 * come)));
    g.look();
    for (i, (sign, words)) in [("play", "Play"), ("shuffle", "Shuffle"), ("pencil", "Rename"), ("bin", "Remove")].into_iter().enumerate() {
        let to = rect(left.cx() - 160., 646. + i as f32 * 92., 320., 76.);
        button(g, 51 + i, to, shelf.on_buttons && shelf.button == i && tv.side.is_none(), sign, words);
    }
    if list.items.is_empty() {
        g.text("Press and hold OK on a movie, show or episode, then choose Add to Playlist.", 1260., 540., font(30., 500).center().within(760., 3).color(white(0.62)));
        return;
    }
    let step = 132.;
    let most = (list.items.len() as f32 * step - 900.).max(0.);
    let slide = g.glide("list slide", 0, ((shelf.at as f32 + 0.5) * step - 450.).clamp(0., most), 2.2);
    for (i, one) in list.items.iter().enumerate() {
        let to = rect(760. + aside, 96. + i as f32 * step - slide, 1080., step - 14.);
        if to.y > H || to.y + to.h < 0. {
            continue;
        }
        let on = !shelf.on_buttons && shelf.at == i && tv.side.is_none();
        let lit = g.spring("entry", i, if on { 1. } else { 0. }, 3.4, 0.82);
        let now = to.times(1. + 0.018 * lit);
        if on {
            draw::set_spot(now);
        }
        if lit > 0.02 {
            g.shadow(now.moved(0., 10. * lit), 26., 44., 0.3 * lit);
        }
        g.rect(now, 26., fade(mix(white(0.08), white(0.96), lit.clamp(0., 1.)), come));
        let ink = fade(mix(WHITE, INK, lit.clamp(0., 1.)), come);
        let picture = rect(now.x + 14., now.y + 12., 63., 94.);
        match pictures::get(g, &one.poster, Size::Poster) {
            Some((tex, there)) => g.picture(&tex, picture, Look { radius: 10., tint: white(there * come), part: Gfx::cover(&tex, picture), ..Default::default() }),
            None => g.rect(picture, 10., white(0.12 * come)),
        }
        g.text(&(i + 1).to_string(), now.x + now.w - 40., now.cy(), font(26., 600).right().color(fade(ink, 0.42)));
        g.text(&one.name, picture.x + 92., now.cy() - 18., font(31., 700).within(820., 1).color(ink));
        g.text(&one.line(), picture.x + 92., now.cy() + 22., font(24., 600).within(820., 1).color(fade(ink, 0.6)));
    }
}
