//! What lies over a page for a moment: small glass menus, a sheet to read something on, and a line to type in.

use crate::{
    app::{Item, Tv, preview_of},
    core,
    draw::{self, stars},
    keys::{Key, Keys},
    lists::{self, One},
};
use std::rc::Rc;
use tvkit::*;

/// What choosing it does. (-1 and 1: left and right, where that changes something; OK is 0.)
pub type Act = Rc<dyn Fn(&mut Tv, i32)>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Is {
    /// Does something, and the menu is gone.
    Do,
    /// One of several: the one that is on has a tick.
    Chosen(bool),
    Switch(bool),
    /// Left and right change it.
    Turn,
    /// Leads to more.
    Go,
}

#[derive(Clone)]
pub struct Entry {
    pub sign: &'static str,
    pub words: String,
    pub value: String,
    pub is: Is,
    /// What it's for, where there is room to say it.
    pub hint: String,
    /// Another kind of thing than the ones over it.
    pub apart: bool,
    pub act: Act,
}

impl Entry {
    pub fn new(words: impl Into<String>, act: impl Fn(&mut Tv, i32) + 'static) -> Self {
        Self { sign: "", words: words.into(), value: String::new(), is: Is::Do, hint: String::new(), apart: false, act: Rc::new(act) }
    }
    pub fn sign(mut self, sign: &'static str) -> Self {
        self.sign = sign;
        self
    }
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }
    pub fn is(mut self, is: Is) -> Self {
        self.is = is;
        self
    }
    pub fn apart(mut self) -> Self {
        self.apart = true;
        self
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
}

type Make = Rc<dyn Fn(&Tv) -> Vec<Entry>>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grows {
    /// Beside a card, with the page darker behind it.
    Beside,
    /// Over a small sign, from its right end.
    Over,
}

pub struct Menu {
    pub title: String,
    make: Make,
    pub rows: Vec<Entry>,
    pub at: usize,
    from: Rect,
    /// How round the card is that it belongs to.
    round: f32,
    grows: Grows,
    /// Where Back leads.
    before: Option<Box<Menu>>,
}

thread_local! {
    /// The one that is just closing.
    static GONE: std::cell::RefCell<Option<Menu>> = const { std::cell::RefCell::new(None) };
}

const ROW: f32 = 70.;
const MOST: usize = 9;

impl Tv {
    pub fn open_menu(&mut self, title: &str, from: Rect, grows: Grows, make: impl Fn(&Tv) -> Vec<Entry> + 'static) {
        let rows = make(self);
        if rows.is_empty() {
            return;
        }
        let at = rows.iter().position(|row| row.is == Is::Chosen(true)).unwrap_or(0);
        self.menu = Some(Menu { title: title.to_owned(), make: Rc::new(make), rows, at, from, round: draw::spot_round(), grows, before: None });
    }

    /// What it says may be otherwise now.
    pub fn refresh_menu(&mut self) {
        if let Some(mut menu) = self.menu.take() {
            menu.rows = (menu.make)(self);
            menu.at = menu.at.min(menu.rows.len().saturating_sub(1));
            if !menu.rows.is_empty() {
                self.menu = Some(menu);
            }
        }
    }

    pub fn close_menu(&mut self) {
        if let Some(menu) = self.menu.take() {
            GONE.with_borrow_mut(|gone| *gone = Some(menu));
        }
    }

    pub fn press_menu(&mut self, key: &str) {
        let Some(menu) = &mut self.menu else { return };
        let Some(row) = menu.rows.get(menu.at).cloned() else { return self.close_menu() };
        match key {
            "up" => menu.at = menu.at.saturating_sub(1),
            "down" => menu.at = (menu.at + 1).min(menu.rows.len() - 1),
            "left" if row.is == Is::Turn => self.chosen(row, -1),
            "right" if row.is == Is::Turn => self.chosen(row, 1),
            "ok" => self.chosen(row, 0),
            "right" if row.is == Is::Go => self.chosen(row, 0),
            "back" | "left" => match menu.before.take() {
                Some(before) => {
                    self.menu = Some(*before);
                    self.refresh_menu();
                }
                None => self.close_menu(),
            },
            _ => {}
        }
    }

    fn chosen(&mut self, row: Entry, by: i32) {
        let old = self.menu.take();
        (row.act)(self, by);
        match (&mut self.menu, old) {
            // It opened the next one, which leads back here.
            (Some(new), Some(old)) if row.is == Is::Go => {
                (new.from, new.round, new.grows) = (old.from, old.round, old.grows);
                new.before = Some(Box::new(old));
            }
            (Some(_), _) | (None, None) => {}
            (None, Some(old)) if matches!(row.is, Is::Switch(_) | Is::Turn) => {
                self.menu = Some(old);
                self.refresh_menu();
            }
            (None, Some(old)) => GONE.with_borrow_mut(|gone| *gone = Some(old)),
        }
    }

    // ------------------------------------------------------------ what a title's menu has

    /// Everything that can be done with a card.
    pub fn title_menu(&mut self, item: &Item, from: Rect) {
        let item = item.clone();
        self.open_menu("", from, Grows::Beside, move |tv| title_rows(tv, &item));
    }

    /// Which list it should go into.
    pub fn into_list(&mut self, from: Rect, grows: Grows, one: One) {
        self.open_menu("Add to Playlist", from, grows, move |_| {
            let mut rows: Vec<Entry> = lists::all()
                .into_iter()
                .map(|list| {
                    let (one, id) = (one.clone(), list.id);
                    let many = list.items.len();
                    Entry::new(list.name, move |tv, _| tv.put_into(Some(&id), one.clone())).sign("lists").value(if many > 0 { many.to_string() } else { String::new() })
                })
                .collect();
            let one = one.clone();
            rows.push(Entry::new("New Playlist", move |tv, _| tv.put_into(None, one.clone())).sign("plus"));
            rows
        });
    }

    fn put_into(&mut self, list: Option<&str>, one: One) {
        if let Some(name) = lists::add(list, one) {
            self.say(&format!("Added to “{name}”"));
            self.fill();
        }
    }

    // ------------------------------------------------------------ typing

    pub fn type_words(&mut self, title: &str, hint: &str, words: &str, done: impl Fn(&mut Tv, String) + 'static) {
        self.typing = Some(Typing { title: title.to_owned(), hint: hint.to_owned(), words: words.to_owned(), keys: Keys::new(self.mic, true), done: Rc::new(done) });
    }

    pub fn press_typing(&mut self, key: &str) {
        let Some(typing) = &mut self.typing else { return };
        match key {
            "back" => self.typing = None,
            "ok" => match typing.keys.ok() {
                Some(Key::Letter(letter)) => typing.words.push(letter),
                Some(Key::Space) => typing.words.push(' '),
                Some(Key::Delete) => {
                    typing.words.pop();
                }
                Some(Key::Mic) => crate::player::tell(crate::player::Order::Listen),
                Some(Key::Done) => self.typing_done(),
                Some(Key::Other) | None => {}
            },
            _ => {
                typing.keys.go(key);
            }
        }
    }

    /// From a real keyboard.
    pub fn typed(&mut self, key: &str) {
        let Some(typing) = &mut self.typing else { return };
        match key {
            "delete" => {
                typing.words.pop();
            }
            _ => typing.words.extend(key.chars().next().filter(|c| c.is_alphanumeric() || " -_.".contains(*c))),
        }
    }

    pub fn typing_heard(&mut self, words: &str) {
        if let Some(typing) = &mut self.typing {
            words.clone_into(&mut typing.words);
        }
    }

    fn typing_done(&mut self) {
        if let Some(typing) = self.typing.take() {
            (typing.done)(self, typing.words.trim().to_owned());
        }
    }

    // ------------------------------------------------------------ reading

    pub fn press_reader(&mut self, key: &str) {
        let Some(reader) = &mut self.reader else { return };
        match key {
            "ok" if reader.hidden => reader.hidden = false,
            "down" => reader.down += 1,
            "up" => reader.down = reader.down.saturating_sub(1),
            "ok" | "back" => self.reader = None,
            _ => {}
        }
    }
}

fn title_rows(tv: &Tv, item: &Item) -> Vec<Entry> {
    let (known, kept, seen) = core::read(|core| {
        let there = core.ctx.library.items.get(&item.id);
        (there.is_some(), there.is_some_and(|there| !there.removed && !there.temp), there.is_some_and(|there| there.watched()))
    })
    .unwrap_or_default();
    let with = |act: fn(&mut Tv, &Item)| {
        let item = item.clone();
        move |tv: &mut Tv, _| act(tv, &item)
    };
    let mut rows = Vec::with_capacity(7);
    if item.goes_on {
        rows.push(Entry::new("Resume", with(|tv, item| tv.open(item, true))).sign("play"));
    }
    let go = match item.kind.as_str() {
        "movie" => "Go to Movie",
        "series" => "Go to Show",
        _ => "Open",
    };
    rows.push(Entry::new(go, with(|tv, item| tv.open(item, false))).sign("info"));
    if matches!(item.kind.as_str(), "movie" | "series") || known {
        rows.push(Entry::new(if kept { "Remove from Library" } else { "Add to Library" }, with(Tv::keep)).sign(if kept { "bin" } else { "plus" }));
        let act: fn(&mut Tv, &Item) = if seen { |tv, item| tv.seen(item, false) } else { |tv, item| tv.seen(item, true) };
        rows.push(Entry::new(if seen { "Mark as Unwatched" } else { "Mark as Watched" }, with(act)).sign(if seen { "again" } else { "tick" }));
        let one = One::of(item);
        let from = tv.menu.as_ref().map_or_else(Rect::default, |menu| menu.from);
        rows.push(Entry::new("Add to Playlist", move |tv, _| tv.into_list(from, Grows::Beside, one.clone())).sign("lists").is(Is::Go));
    }
    if item.goes_on {
        rows.push(Entry::new("Remove from Continue Watching", with(|_, item| core::put_away(item.id.clone()))).sign("cross"));
    }
    rows
}

impl Tv {
    pub fn seen(&mut self, item: &Item, seen: bool) {
        if let Some(preview) = preview_of(item) {
            core::seen(preview, seen);
            self.say(if seen { "Marked as Watched" } else { "Marked as Unwatched" });
        }
    }
}

/// Something longer to read.
#[derive(Clone, Default)]
pub struct Reader {
    pub title: String,
    pub line: String,
    pub stars: f32,
    pub picture: String,
    pub words: String,
    /// It gives something away, and nobody has said yet that they want to know.
    pub hidden: bool,
    pub down: usize,
}

/// A line to type in, and what happens then.
pub struct Typing {
    title: String,
    hint: String,
    words: String,
    keys: Keys,
    done: Rc<dyn Fn(&mut Tv, String)>,
}

// ------------------------------------------------------------------------------- how they look

pub fn draw(tv: &mut Tv, g: &mut Gfx) {
    let open = tv.menu.is_some();
    let k = g.spring("menu", 0, if open { 1. } else { 0. }, if open { 2.9 } else { 4.5 }, if open { 0.80 } else { 1. });
    if let Some(menu) = &tv.menu {
        GONE.with_borrow_mut(Option::take);
        draw_menu(menu, g, k);
    } else if k > 0.02 {
        GONE.with_borrow(|gone| {
            if let Some(gone) = gone {
                draw_menu(gone, g, k);
            }
        });
    } else {
        GONE.with_borrow_mut(Option::take);
    }
    draw_reader(tv, g);
    draw_typing(tv, g);
}

fn draw_menu(menu: &Menu, g: &mut Gfx, k: f32) {
    let there = k.clamp(0., 1.);
    let rows = menu.rows.len().min(MOST) as f32;
    let head = if menu.title.is_empty() { 16. } else { 70. };
    let face = font(29., 600);
    let widest = menu.rows.iter().map(|row| g.wide(&row.words, face) + if row.value.is_empty() { 0. } else { 28. + g.wide(&row.value, face) } + if matches!(row.is, Is::Switch(_)) { 84. } else { 0. }).fold(0., f32::max);
    // (Where some lead to more, the others' values keep that place free.)
    let arrows = menu.rows.iter().any(|row| matches!(row.is, Is::Go | Is::Turn));
    let signs = menu.rows.iter().any(|row| !row.sign.is_empty() || matches!(row.is, Is::Chosen(_)));
    let left = if signs { 88. } else { 36. };
    let wide = (widest + left + if arrows { 88. } else { 44. }).clamp(380., 720.);
    let tall = rows * ROW + head + 16.;
    let from = menu.from;
    let (whole, point) = match menu.grows {
        Grows::Beside => {
            if menu.round > 0. {
                g.dim_around(from, menu.round, 0.46 * there);
            } else {
                g.rect(rect(0., 0., W, H), 0., black(0.38 * there));
            }
            // On the side where there is room.
            let right = from.x + from.w + 28. + wide < W - 40.;
            let x = if right { from.x + from.w + 28. } else { from.x - 28. - wide }.clamp(40., W - 40. - wide);
            let y = from.y.clamp(48., (H - 48. - tall).max(48.));
            (rect(x, y, wide, tall), (if right { x } else { x + wide }, from.cy().clamp(y, y + tall)))
        }
        Grows::Over => {
            let y = (from.y - 22. - tall).max(48.);
            let x = (from.x + from.w - wide).max(40.);
            (rect(x, y, wide, tall), (from.cx(), y + tall))
        }
    };
    g.look();
    let s = lerp(0.62, 1., k);
    let to = rect(point.0 + (whole.x - point.0) * s, point.1 + (whole.y - point.1) * s, whole.w * s, whole.h * s);
    g.glass(to, Glass { menu: true, radius: 40., alpha: there, ..Default::default() });
    let ink_there = ((there - 0.35) / 0.65).clamp(0., 1.);
    if ink_there <= 0. {
        return;
    }
    if !menu.title.is_empty() {
        g.text(&menu.title, to.x + 36., to.y + 42., font(25., 600).within(wide - 60., 1).color(white(0.60 * ink_there)));
    }
    let top = to.y + head;
    let most = (menu.rows.len() as f32 - rows) * ROW;
    let slide = g.glide("menu slide", 0, ((menu.at as f32 - rows / 2. + 0.5) * ROW).clamp(0., most), 3.);
    let mark = g.spring("menu at", 0, menu.at as f32 * ROW, 3.6, 0.88) - slide + top;
    g.clip(Some(rect(to.x, top - 6., to.w, (rows * ROW + 12.).min(to.h - head))));
    let press = g.glide("press", 0, 0., 5.);
    g.rect(rect(to.x + 14., mark + 2., to.w - 28., ROW - 4.).times(1. - 0.02 * press), 26., white(0.95 * ink_there));
    for (i, row) in menu.rows.iter().enumerate() {
        let y = top + i as f32 * ROW - slide + ROW / 2.;
        if y < top - ROW || y > to.y + to.h + ROW {
            continue;
        }
        let near = (1. - (y - ROW / 2. - mark).abs() / 46.).clamp(0., 1.);
        let ink = fade(mix(WHITE, INK, near), ink_there);
        match row.is {
            Is::Chosen(true) => g.sign("tick", to.x + 50., y, 30., ink),
            Is::Chosen(false) => {}
            _ if !row.sign.is_empty() => g.sign(row.sign, to.x + 50., y, 32., ink),
            _ => {}
        }
        if row.apart {
            g.rect(rect(to.x + 34., y - ROW / 2. - 1., wide - 68., 2.), 0., white(0.13 * ink_there * (1. - near) * (1. - (1. - (y - ROW * 1.5 - mark).abs() / 46.).clamp(0., 1.))));
        }
        g.text(&row.words, to.x + left, y, face.within(wide - left - 40., 1).color(ink));
        values(g, row, to.x + wide - 34., y, near, ink, arrows);
    }
    g.clip(None);
}

/// What stands at the right end of a line: a value, or where it leads. (Settings has the same.) `arrows`: some of the
/// lines have one, and the values of all end before it.
pub fn values(g: &mut Gfx, row: &Entry, x: f32, y: f32, near: f32, ink: Color, arrows: bool) {
    let quiet = fade(ink, 0.62);
    let face = font(28., 600).right().color(quiet);
    let x_value = if arrows { x - 36. } else { x };
    match row.is {
        Is::Switch(on) => {
            g.text(if on { "On" } else { "Off" }, x_value, y, face);
        }
        Is::Turn => {
            let arrows = fade(ink, 0.8 * near);
            g.sign("right", x - 10., y, 24., arrows);
            let wide = g.text(&row.value, x_value, y, face);
            g.sign("left", x_value - wide - 22., y, 24., arrows);
        }
        Is::Go => {
            g.sign("right", x - 10., y, 24., fade(ink, 0.5));
            g.text(&row.value, x_value, y, face);
        }
        Is::Do | Is::Chosen(_) => {
            g.text(&row.value, x_value, y, face);
        }
    }
}

fn draw_reader(tv: &mut Tv, g: &mut Gfx) {
    thread_local!(static LAST: std::cell::RefCell<Reader> = std::cell::RefCell::default());
    let k = g.spring("reader", 0, if tv.reader.is_some() { 1. } else { 0. }, 2.6, 0.84);
    if k < 0.02 {
        return;
    }
    if let Some(reader) = &tv.reader {
        LAST.with_borrow_mut(|last| last.clone_from(reader));
    }
    let reader = LAST.with_borrow(Clone::clone);
    let there = k.clamp(0., 1.);
    let wide = 1120.;
    let face = font(29., 500).within(wide - 128., 60).color(white(0.92 * there));
    let line = 29. * 1.24;
    let lines = g.lines(&reader.words, face) as f32;
    let room = 13f32.min(lines.max(3.));
    let tall = 176. + room * line + 60.;
    g.rect(rect(0., 0., W, H), 0., black(0.55 * there));
    g.look();
    let to = rect(W / 2. - wide / 2., H / 2. - tall / 2. + 60. * (1. - k), wide, tall).times(lerp(0.94, 1., k));
    g.glass(to, Glass { menu: true, radius: 52., alpha: there, ..Default::default() });
    let mut x = to.x + 64.;
    if !reader.picture.is_empty() || reader.stars > 0. {
        crate::draw::face(g, &reader.picture, &reader.title, rect(x, to.y + 48., 84., 84.), there);
        x += 108.;
    }
    g.text(&reader.title, x, to.y + 72., font(38., 700).within(760., 1).color(white(there)));
    if reader.stars > 0. {
        stars(g, x + 2., to.y + 114., 26., reader.stars, there);
    } else {
        g.text(&reader.line, x, to.y + 114., font(25., 600).within(860., 1).color(white(0.6 * there)));
    }
    let top = to.y + 170.;
    if reader.hidden {
        g.text("This review may contain spoilers.", to.cx(), top + 40., font(31., 600).center().color(white(0.8 * there)));
        let button = rect(to.cx() - 130., top + 92., 260., 74.);
        crate::draw::button(g, 71, button, true, "eye", "Show");
        return;
    }
    let most = (lines - room).max(0.);
    if let Some(reader) = &mut tv.reader {
        reader.down = reader.down.min((most / 3.).ceil() as usize);
    }
    let down = g.glide("reader down", 0, (reader.down as f32 * 3.).min(most) * line, 2.6);
    g.clip(Some(rect(to.x, top - 26., to.w, room * line + 36.)));
    g.text(&reader.words, to.x + 64., top - down, face);
    g.clip(None);
    if most > 0. {
        // How far one has read.
        let rail = rect(to.x + to.w - 30., top, 6., room * line);
        g.rect(rail, 3., white(0.14 * there));
        g.rect(rect(rail.x, rail.y + rail.h * (down / line / lines), 6., rail.h * room / lines), 3., white(0.6 * there));
    }
}

fn draw_typing(tv: &Tv, g: &mut Gfx) {
    let k = g.glide("typing", 0, if tv.typing.is_some() { 1. } else { 0. }, 2.8);
    if k > 0.01 {
        // The page behind it is only a glimmer.
        g.look();
        g.glass(rect(-90., -90., W + 180., H + 180.), Glass { menu: true, radius: 0., alpha: k, ..Default::default() });
        g.rect(rect(0., 0., W, H), 0., black(0.52 * k));
    }
    let Some(typing) = tv.typing.as_ref().filter(|_| k > 0.01) else { return };
    g.look();
    let up = 30. * (1. - k);
    g.text(&typing.title, W / 2., 330. + up, font(54., 700).center().color(white(k)));
    let field = rect(W / 2. - 430., 408. + up, 860., 92.);
    g.glass(field, Glass { alpha: k, ..Default::default() });
    let empty = typing.words.is_empty();
    let wide = g.text(if empty { "Type a name" } else { &typing.words }, W / 2., field.cy(), font(36., 600).center().within(800., 1).color(white(if empty { 0.4 } else { 1. } * k)));
    if !empty {
        g.rect(rect(W / 2. + wide / 2. + 5., field.cy() - 21., 3., 42.), 1.5, white(0.9 * k));
    }
    typing.keys.draw(g, 590. + up, true, k);
    g.text(&typing.hint, W / 2., 690. + up, font(26., 500).center().within(1100., 3).color(white(0.62 * k)));
}
