//! How it looks: Apple's TV app, on a television of 1920 × 1080 points. Here are the pieces that every page is made of.

use crate::{
    app::{Item, Lean, Page, SIDE_UPDATE, SIDE_WHO, Tab, Tv, Zone},
    pictures::{self, Size},
};
use std::cell::{Cell, RefCell};
use tvkit::*;

/// What stands beside the edge of the screen keeps this far from it, as Apple says.
pub const SIDE: f32 = 80.;
pub const HEAD: Font = font(36., 700);
pub const TALL: (f32, f32, f32) = (260., 390., 40.);
pub const WIDE: (f32, f32, f32) = (410., 231., 40.);
/// From the middle of a heading to the cards under it is a little less than this from its top.
pub const UNDER: f32 = 62.;

pub fn frame(tv: &mut Tv, g: &mut Gfx) {
    pictures::tick();
    g.real_glass = tv.set.glass;
    tv.mind_trailer();
    g.has_film = tv.shows_film();
    if let Some((w, h, bytes)) = tv.copy.take() {
        match &g.film {
            Some(film) if (film.w, film.h) == (w, h) => {
                let film = g.film.take().expect("just seen");
                g.refill(&film, &bytes);
                g.film = Some(film);
            }
            _ => g.film = Some(g.upload(w, h, &bytes, false)),
        }
    }
    if !g.has_film && g.film.is_some() {
        g.film = None;
    }
    // (A little deeper as long as OK is held.)
    if tv.holding || tv.pushed {
        g.put("press", 0, 1.);
    }
    tv.turn_by_itself();
    // (Nobody sees the pages while the profiles lie over them.)
    let page = if tv.opening && tv.opened.is_none() { Page::Who } else { tv.page };
    leaves(tv, g, page);
    match page {
        Page::Who => {}
        Page::SignIn => sign_in(tv, g),
        Page::Rows => match tv.tab {
            Tab::Library => crate::library::draw(tv, g),
            Tab::Settings => crate::settings::draw(tv, g),
            Tab::Live => crate::live::draw(tv, g),
            _ => crate::home::draw(tv, g),
        },
        Page::Title => crate::title::draw(tv, g),
        Page::Playing => crate::play::draw(tv, g),
    }
    // (A page that was opened from another one has no place in the sidebar.)
    let deep = tv.tab == Tab::Genre || (tv.tab == Tab::Search && tv.search.who.is_some());
    if page == Page::Rows && (!deep || tv.side.is_some()) {
        sidebar(tv, g);
    }
    if tv.out || g.glide("sources", 0, 0., 3.) > 0.01 {
        crate::sources::draw(tv, g);
    }
    crate::menu::draw(tv, g);
    // The page before goes away over the new one.
    let left = g.glide("left", 0, 0., if page == Page::Playing { 1.1 } else { 1.9 });
    if left > 0.01 {
        let near = 1. - left;
        let from = tv.from;
        // It goes out of focus, and the new one comes into it: the words of both never stand on each other.
        let soft = |from: f32, to: f32| {
            let k = ((left - from) / (to - from)).clamp(0., 1.);
            k * k * (3. - 2. * k)
        };
        if page != Page::Playing {
            g.soften(soft(0.12, 0.62));
        }
        g.leaving(left * left, soft(0.60, 1.), if DEEPER.get() { 1. + 0.10 * near } else { 1. }, from);
    }
    if tv.who_seen() && !(tv.opening && tv.opened.is_none_or(|when| since(when).as_secs_f32() < 1.6)) {
        crate::who::frame(tv, g);
    }
    if tv.opening
        && let Some(when) = tv.opened
    {
        tv.opening = crate::who::opening(g, since(when).as_secs_f32());
    }
    let there = g.glide("note", 0, if tv.note.is_empty() { 0. } else { 1. }, 3.);
    if there > 0.01 {
        thread_local!(static WORDS: RefCell<String> = const { RefCell::new(String::new()) });
        WORDS.with_borrow_mut(|words| {
            if !tv.note.is_empty() {
                words.clone_from(&tv.note);
            }
            let face = font(27., 600).center();
            let wide = g.wide(words, face) + 84.;
            // (Over a film the clock is at the right.)
            let x = if page == Page::Playing { W / 2. } else { W - 48. - wide / 2. };
            let to = rect(x - wide / 2., 44. - 40. * (1. - there), wide, 72.);
            g.look();
            g.glass(to, Glass { alpha: there, menu: true, radius: 36., ..Default::default() });
            g.text(words, x, to.cy(), face.color(white(there)));
        });
    }
}

thread_local! {
    static DEEPER: Cell<bool> = const { Cell::new(true) };
    static SPOT: Cell<Rect> = const { Cell::new(rect(760., 400., 400., 280.)) };
    /// How round it is, if it is a card (that stays lit while its menu is open).
    static SPOT_ROUND: Cell<f32> = const { Cell::new(0.) };
}

/// Where the card is that the remote is on.
pub fn spot() -> Rect {
    SPOT.get()
}

pub fn spot_round() -> f32 {
    SPOT_ROUND.get()
}

pub fn set_spot(to: Rect) {
    SPOT.set(to);
    SPOT_ROUND.set(0.);
}

pub fn set_spot_card(to: Rect, round: f32) {
    SPOT.set(to);
    SPOT_ROUND.set(round);
}

/// Words near the upper or the lower edge of the screen are gone before they would be cut. `y`: their middle.
pub fn edge(y: f32) -> f32 {
    ((y - 26.) / 36.).clamp(0., 1.) * ((H - 20. - y) / 36.).clamp(0., 1.)
}

/// Another page than the last time: that one is put aside, to go away softly.
fn leaves(tv: &mut Tv, g: &mut Gfx, page: Page) {
    let now = (page, if page == Page::Rows { tv.tab } else { Tab::Home });
    let Some(before) = tv.drawn.replace(now).filter(|before| *before != now) else { return };
    if before.0 == Page::Who || page == Page::Who {
        return;
    }
    let depth = |page: Page| match page {
        Page::Who | Page::SignIn | Page::Rows => 0,
        Page::Title => 1,
        Page::Playing => 2,
    };
    DEEPER.set(depth(page) > depth(before.0));
    if depth(page) == depth(before.0) {
        tv.from = (W / 2., H / 2.);
    }
    g.keep();
    g.put("left", 0, 1.);
}

// ------------------------------------------------------------------------------- pieces

/// How much is left of the words below a title that moves down over them while a trailer begins.
pub fn told(quiet: f32) -> f32 {
    ((quiet - 0.7) / 0.3).clamp(0., 1.)
}

/// Eight dots, the light going round.
pub fn busy(g: &mut Gfx, x: f32, y: f32) {
    g.moving = true;
    let turn = (g.now % 1.) as f32;
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::FRAC_PI_4;
        let light = 0.22 + 0.7 * (1. - (turn - i as f32 / 8. + 1.).fract());
        g.rect(rect(x + 25. * a.sin() - 5.5, y - 25. * a.cos() - 5.5, 11., 11.), 5.5, white(light));
    }
}

/// Where cards will be, with a light that goes over them now and then.
pub fn waiting_row(g: &mut Gfx, y: f32, (w, h, gap): (f32, f32, f32), there: f32) {
    if there < 0.01 {
        return;
    }
    g.moving = true;
    let sweep = (g.now % 2.2) as f32 / 2.2 * (W + 900.) - 450.;
    g.rect(rect(SIDE, y + 8., 250., 26.), 13., white(0.10 * there));
    for i in 0..8 {
        let to = rect(SIDE + i as f32 * (w + gap), y + UNDER, w, h);
        if to.x > W {
            break;
        }
        let near = (1. - (to.cx() - sweep).abs() / 420.).clamp(0., 1.);
        g.rect(to, 22., white((0.065 + 0.05 * near * near) * there));
    }
}

/// A big picture over the whole screen, changing softly. `soft`: out of focus and dark, for rows to lie on.
fn behind(g: &mut Gfx, link: &str, other: &str, soft: f32, shift: f32, alpha: f32) {
    let link = if pictures::missing(link, Size::Full) { other } else { link };
    if let Some((tex, there)) = pictures::get(g, link, Size::Full) {
        let to = rect(0., shift, W, H).times(1. + 0.04 * soft);
        let light = 1. - 0.62 * soft;
        g.picture(&tex, to, Look { tint: [light, light, light, there * alpha], soft: soft * 4.5, part: Gfx::cover(&tex, to), ..Default::default() });
    }
}

/// The one before stays below until the new one is there.
pub fn backdrop(link: &str, other: &str, g: &mut Gfx, soft: f32, shift: f32, alpha: f32) {
    thread_local!(static LAST: RefCell<[(String, String); 2]> = RefCell::default());
    let last = LAST.with_borrow_mut(|last| {
        if last[1].0 != link {
            last[0] = std::mem::replace(&mut last[1], (link.to_owned(), other.to_owned()));
        }
        last.clone()
    });
    behind(g, &last[0].0, &last[0].1, soft, shift, alpha);
    behind(g, &last[1].0, &last[1].1, soft, shift, alpha);
}

/// The colours of what is looked at, far out of focus over the whole screen. They follow slowly.
pub fn ambient(g: &mut Gfx, link: &str, size: Size, alpha: f32) {
    #[derive(Default)]
    struct Light {
        now: String,
        before: String,
        wanted: String,
        since: f64,
        turn: usize,
    }
    thread_local!(static LIGHT: RefCell<Light> = RefCell::default());
    if alpha < 0.01 {
        return;
    }
    let (now, before, turn, resting) = LIGHT.with_borrow_mut(|light| {
        if light.wanted != link {
            light.wanted = link.to_owned();
            light.since = g.now;
        }
        // (Not for every card that is only passed by.)
        let rests = light.now.is_empty() || g.now - light.since > 0.28;
        if rests && light.now != light.wanted && !pictures::missing(link, size) {
            light.before = std::mem::replace(&mut light.now, light.wanted.clone());
            light.turn += 1;
        }
        (light.now.clone(), light.before.clone(), light.turn, light.now == light.wanted)
    });
    if !resting {
        g.moving = true;
    }
    thread_local!(static SEEN: Cell<usize> = const { Cell::new(0) });
    if SEEN.replace(turn) != turn {
        g.put("ambient", 0, 0.);
    }
    let come = g.glide("ambient", 0, 1., 0.62);
    for (link, share) in [(before, 1.), (now, come)] {
        if let Some((tex, there)) = pictures::get(g, &link, size) {
            g.picture(&tex, rect(-200., -300., W + 400., H + 600.), Look { tint: [0.40, 0.40, 0.40, there * share * alpha], soft: 6.4, ..Default::default() });
        }
    }
}

/// The drawn title, or its name in large letters. `y`: where it stands on. How high it is.
pub fn title(g: &mut Gfx, name: &str, logo: &str, x: f32, y: f32, alpha: f32, most: (f32, f32)) -> f32 {
    if let Some((tex, there)) = pictures::get(g, logo, Size::Logo) {
        let k = (most.0 / tex.w as f32).min(most.1 / tex.h as f32);
        let (w, h) = (tex.w as f32 * k, tex.h as f32 * k);
        g.picture(&tex, rect(x, y - h, w, h), Look { tint: white(alpha * there), ..Default::default() });
        return h;
    }
    if !pictures::missing(logo, Size::Logo) {
        return 0.;
    }
    let size = (if name.chars().count() > 22 { 66f32 } else { 92. }).min(most.1 * 0.55);
    let font = font(size, 800).within(1000., 2).color(white(alpha));
    let lines = g.lines(name, font) as f32;
    g.text(name, x, y - size * 1.24 * (lines - 0.5), font);
    size * 1.24 * lines
}

/// How a card leans when the remote comes to it: away from where it came from, then back.
pub fn lean(g: &mut Gfx, which: usize, on: bool, lean: Lean) -> (f32, f32) {
    if on && lean.new {
        g.put("lean x", which, -lean.x * 0.62);
        g.put("lean y", which, -lean.y * 0.46);
    }
    (g.spring("lean x", which, 0., 1.5, 0.55), g.spring("lean y", which, 0., 1.5, 0.55))
}

pub struct Card<'a> {
    /// Out of focus: it would give something away.
    pub veiled: bool,
    pub link: &'a str,
    pub other: &'a str,
    pub size: Size,
    pub radius: f32,
    pub grow: f32,
}

/// A picture that lifts, leans and shines. Returns how large it is now, and its lean.
pub fn card(g: &mut Gfx, which: usize, to: Rect, on: bool, from: Lean, card: Card, dim: f32) -> (Rect, f32, (f32, f32)) {
    let lift = g.spring("lift", which, if on { 1. } else { 0. }, 2.6, 0.72);
    let press = g.glide("press", 0, 0., 5.) * if on { 1. } else { 0. };
    let tilt = lean(g, which, on, from);
    let k = 1. + (card.grow - 1.) * lift - 0.05 * press;
    let now = to.times(k);
    if on {
        set_spot_card(to.times(card.grow), card.radius * card.grow);
    }
    if lift > 0.01 {
        g.shadow(now.moved(0., 26. * lift), card.radius * k, 74., 0.55 * lift);
    }
    let link = if pictures::missing(card.link, card.size) { card.other } else { card.link };
    let radius = card.radius * k;
    match pictures::get(g, link, card.size) {
        Some((tex, there)) => {
            if there < 1. {
                g.tilted_rect(now, radius, [0.17, 0.17, 0.19, 1. - there * 0.9], tilt);
            }
            g.picture(&tex, now, Look { radius, tint: white(there), tilt, shine: lift.max(0.), dim, soft: if card.veiled { 4.6 } else { 0. }, part: Gfx::cover(&tex, to), ..Default::default() });
        }
        None => g.tilted_rect(now, radius, mix([0.17, 0.17, 0.19, 1.], [0.27, 0.27, 0.30, 1.], lift.clamp(0., 1.)), tilt),
    }
    (now, k, tilt)
}

/// A button of glass that turns white where the remote is.
pub fn button(g: &mut Gfx, which: usize, to: Rect, on: bool, sign: &'static str, words: &str) {
    let lit = g.spring("button", which, if on { 1. } else { 0. }, 3.2, 0.75);
    let press = g.glide("press", 0, 0., 5.) * if on { 1. } else { 0. };
    let now = to.times(1. + 0.075 * lit - 0.05 * press);
    if on {
        set_spot(to);
    }
    if lit > 0.02 {
        g.shadow(now.moved(0., 14. * lit), f32::MAX, 46., 0.32 * lit);
    }
    g.glass(now, Glass { cover: white(0.93 * lit.clamp(0., 1.)), ..Default::default() });
    let ink = mix(WHITE, INK, lit.clamp(0., 1.));
    if words.is_empty() {
        g.sign(sign, now.cx(), now.cy(), to.h * 0.48, ink);
        return;
    }
    let face = font(31., 700).color(ink);
    let wide = g.wide(words, face);
    let room = if sign.is_empty() { 0. } else { 50. };
    let from = now.cx() - (wide + room) / 2.;
    if !sign.is_empty() {
        g.sign(sign, from + 18., now.cy(), 36., ink);
    }
    g.text(words, from + room, now.cy(), face);
}

/// How wide such a button is with these words.
pub fn button_wide(g: &mut Gfx, words: &str) -> f32 {
    if words.is_empty() { 78. } else { g.wide(words, font(31., 700)) + 126. }
}

pub fn progress(g: &mut Gfx, at: Rect, done: f32, alpha: f32, tilt: (f32, f32)) {
    g.tilted_rect(at, at.h / 2., white(0.34 * alpha), tilt);
    let full = rect(at.x, at.y, (at.w * done).max(at.h), at.h);
    g.tilted_rect(full, at.h / 2., white(alpha), tilt);
}

/// Up to five stars, half ones too. How wide they are.
pub fn stars(g: &mut Gfx, x: f32, y: f32, size: f32, many: f32, alpha: f32) -> f32 {
    stars_on(g, x, y, size, many, alpha, 0.)
}

/// `lit`: they lie on white.
pub fn stars_on(g: &mut Gfx, x: f32, y: f32, size: f32, many: f32, alpha: f32, lit: f32) -> f32 {
    let gold = fade(mix([1., 0.80, 0.28, 1.], [0.90, 0.62, 0.02, 1.], lit), alpha);
    let empty = fade(mix(white(0.22), black(0.16), lit), alpha);
    let step = size * 1.08;
    for i in 0..5 {
        let left = many - i as f32;
        let at = x + (i as f32 + 0.5) * step;
        g.sign("star", at, y, size, empty);
        if left >= 0.75 {
            g.sign("star", at, y, size, gold);
        } else if left >= 0.25 {
            g.sign("half", at, y, size, gold);
        }
    }
    step * 5.
}

/// Somebody's picture in a circle, or the first letter of the name.
pub fn face(g: &mut Gfx, link: &str, name: &str, to: Rect, alpha: f32) {
    if let Some((tex, there)) = pictures::get(g, link, Size::Face) {
        g.picture(&tex, to, Look { radius: to.w / 2., tint: white(alpha * there), part: Gfx::cover(&tex, to), ..Default::default() });
        if there >= 1. {
            return;
        }
        letter(g, name, to, alpha * (1. - there));
    } else {
        letter(g, name, to, alpha);
    }
}

fn letter(g: &mut Gfx, name: &str, to: Rect, alpha: f32) {
    // (Everybody has a colour of their own, and keeps it.)
    const TONES: [[f32; 3]; 6] = [[0.36, 0.44, 0.72], [0.60, 0.38, 0.62], [0.28, 0.54, 0.56], [0.70, 0.44, 0.34], [0.40, 0.54, 0.36], [0.62, 0.36, 0.44]];
    let [r, gr, b] = TONES[hash(name) % TONES.len()];
    g.gradient(to, to.w / 2., [r * 1.18, gr * 1.18, b * 1.18, alpha], [r * 0.72, gr * 0.72, b * 0.72, alpha], (0., 1.));
    let mut words = name.split_whitespace();
    let first = words.next().and_then(|word| word.chars().next());
    let last = words.last().and_then(|word| word.chars().next());
    let letters: String = first.into_iter().chain(last).flat_map(char::to_uppercase).collect();
    g.text(&letters, to.cx(), to.cy(), font(to.w * if letters.chars().count() > 1 { 0.34 } else { 0.44 }, 700).center().color(white(0.96 * alpha)));
}

/// A small dark pill with a word in it, on a picture. How wide it is.
pub fn tag(g: &mut Gfx, words: &str, x: f32, y: f32, k: f32, alpha: f32) -> f32 {
    let face = font(21., 700).color(white(0.96 * alpha));
    let wide = (g.wide(words, face) + 26.) * k;
    g.rect(rect(x, y, wide, 36. * k), 18. * k, [0.05, 0.05, 0.07, 0.72 * alpha]);
    let (cx, cy) = (x + wide / 2., y + 18. * k);
    g.text_at(words, cx, cy, face.center(), k, (0., 0.), (cx, cy));
    wide
}

/// The order cards are drawn in: the chosen one last, over its neighbours.
pub fn over(many: usize, chosen: usize) -> impl Iterator<Item = usize> {
    (0..many).filter(move |i| *i != chosen).chain(Some(chosen).filter(move |i| *i < many))
}

/// How far a row has slid, so that the chosen one has some before it.
pub fn slide(g: &mut Gfx, which: usize, col: usize, many: usize, (w, _, gap): (f32, f32, f32), before: usize) -> f32 {
    let most = (many as f32 * (w + gap) - gap - (W - 2. * SIDE)).max(0.);
    g.glide("slide", which, (col.saturating_sub(before) as f32 * (w + gap)).min(most), 2.)
}

pub fn poster(g: &mut Gfx, which: usize, to: Rect, on: bool, from: Lean, item: &Item) -> (Rect, f32) {
    let (now, k, tilt) = card(g, which, to, on, from, Card { veiled: false, link: &item.card, other: &item.other, size: Size::Poster, radius: 22., grow: 1.10 }, if item.progress > 0. { -0.62 } else { 0. });
    let middle = (now.cx(), now.cy());
    if pictures::missing(&item.card, Size::Poster) && pictures::missing(&item.other, Size::Poster) {
        g.text_at(&item.name, now.cx(), now.cy(), font(27., 700).center().within(to.w - 40., 3), k, tilt, middle);
    }
    if item.progress > 0. {
        progress(g, rect(now.x + 18. * k, now.y + now.h - 20. * k, now.w - 36. * k, 6. * k), item.progress, 1., tilt);
    }
    (now, k)
}

/// Its name, only while it is looked at.
pub fn named(g: &mut Gfx, which: usize, to: Rect, on: bool, name: &str) {
    let named = g.glide("named", which, if on { 1. } else { 0. }, 2.6);
    if named > 0.01 {
        let y = to.y + to.h + 40. + 8. * named;
        g.text(name, to.cx(), y, font(26., 600).center().within(to.w + 72., 1).color(white(named * edge(y))));
    }
}

/// What is being watched: the picture, and on it how far.
pub fn going(g: &mut Gfx, which: usize, to: Rect, on: bool, from: Lean, item: &Item) {
    let (now, k, tilt) = card(g, which, to, on, from, Card { veiled: false, link: &item.card, other: &item.other, size: Size::Wide, radius: 24., grow: 1.09 }, 0.82);
    let middle = (now.cx(), now.cy());
    if !item.chip.is_empty() {
        tag(g, &item.chip, now.x + 18. * k, now.y + 18. * k, k, 1.);
    }
    let left = now.x + 24. * k;
    let y = now.y + now.h - 32. * k;
    // (Only looking up from below the edge, it is a picture and nothing else.)
    let there = edge(y);
    g.text_at(&item.name, left, now.y + now.h - 74. * k, font(27., 700).within(to.w - 48., 1).color(white(there)), k, tilt, middle);
    // (Without a picture it's its name.)
    if there < 1. && pictures::missing(&item.card, Size::Wide) && pictures::missing(&item.other, Size::Wide) {
        g.text_at(&item.name, left, now.y + 44. * k, font(27., 700).within(to.w - 48., 1).color(white(0.8 * (1. - there))), k, tilt, middle);
    }
    // (What comes next hasn't begun.)
    let begun = item.goes_on && item.progress > 0.;
    let bar = if begun { 100. * k } else { 0. };
    if begun {
        progress(g, rect(left, y - 3.5 * k, 84. * k, 7. * k), item.progress, there, tilt);
    }
    g.text_at(&item.sub, left + bar, y, font(23., 600).within(to.w - if begun { 150. } else { 48. }, 1).color(white(0.88 * there)), k, tilt, middle);
}

/// Letters that stand on a film: white, with a dark edge all round.
pub fn on_film(g: &mut Gfx, words: &str, x: f32, y: f32, face: Font, alpha: f32) {
    let e = face.size * 0.05;
    for (dx, dy) in [(-1., 0.), (1., 0.), (0., -1.), (0., 1.2), (0.8, 0.8), (-0.8, 0.8), (0.8, -0.8), (-0.8, -0.8)] {
        g.text(words, x + dx * e, y + dy * e, face.color(black(0.85 * alpha)));
    }
    g.text(words, x, y, face.color(white(alpha)));
}

// ------------------------------------------------------------------------------- the sidebar

/// A small piece of glass in the corner that says where you are, and grows into the sidebar.
fn sidebar(tv: &Tv, g: &mut Gfx) {
    let open = g.spring("side", 0, if tv.side.is_some() { 1. } else { 0. }, 2.3, 0.86);
    let now = open.clamp(0., 1.);
    let scrolled = match tv.tab {
        Tab::Live => tv.live.is_deep(),
        Tab::Library => tv.shelf.is_deep(),
        Tab::Settings => false,
        _ => tv.home.zone == Zone::Rows && (tv.home.row > 0 || tv.has_hero()),
    };
    let there = g.glide("side small", 0, if scrolled && tv.side.is_none() { 0. } else { 1. }, 3.);
    if there < 0.01 {
        return;
    }
    let tabs = tv.tabs();
    let (name, sign) = (tv.tab.name(), tv.tab.sign());
    let small = rect(SIDE, 48., g.wide(name, font(29., 700)) + 118., 66.);
    let large = rect(40., 40., 440., 1000.);
    let to = rect(lerp(small.x, large.x, open), lerp(small.y, large.y, open) - 30. * (1. - there), lerp(small.w, large.w, open), lerp(small.h, large.h, open));
    if now > 0.01 {
        g.rect(rect(0., 0., W, H), 0., black(0.34 * now));
    }
    g.look();
    g.glass(to, Glass { menu: open > 0.12, radius: lerp(33., 52., open), alpha: there, ..Default::default() });
    let closed = (1. - now * 3.).max(0.) * there;
    if closed > 0. {
        g.sign(sign, to.x + 44., to.y + 33., 32., white(closed));
        g.text(name, to.x + 76., to.y + 33., font(29., 700).color(white(closed)));
    }
    let shown = ((now - 0.35) / 0.65).max(0.);
    if shown <= 0. {
        return;
    }
    g.clip(Some(to));
    let last = tabs.len() - 1;
    let at = tv.side.unwrap_or_else(|| tabs.iter().position(|tab| *tab == tv.tab).unwrap_or(0));
    let place = |i: usize| match i {
        SIDE_WHO => to.y + 82.,
        SIDE_UPDATE => to.y + to.h - 214.,
        i if i == last => to.y + to.h - 82.,
        i => to.y + 190. + i as f32 * 84.,
    };
    let mark = g.spring("side at", 0, place(at) - to.y, 3.2, 0.86) + to.y;
    let tall = g.spring("side tall", 0, if at == SIDE_WHO { 92. } else { 72. }, 3.2, 0.86);
    let pill = rect(to.x + 22., mark - tall / 2., to.w - 44., tall);
    g.shadow(pill.moved(0., 8.), tall / 2., 36., 0.22 * shown);
    g.rect(pill, tall / 2., white(0.95 * shown));
    // Who is watching.
    let person = tv.person();
    let who = person.as_ref().map_or_else(|| tv.account().split('@').next().unwrap_or_default().to_owned(), |person| person.name.clone());
    let who = if who.is_empty() { "Stremio".to_owned() } else { who };
    let near = (1. - (place(SIDE_WHO) - mark).abs() / 60.).clamp(0., 1.);
    let (x, y) = (to.x + 74., place(SIDE_WHO));
    face(g, &person.as_ref().map(crate::profiles::Person::picture).unwrap_or_default(), &who, rect(x - 34., y - 34., 68., 68.), shown);
    let ink = fade(mix(white(0.94), INK, near), shown);
    let switch = crate::profiles::can_switch();
    g.text(&who, x + 54., y - if switch { 13. } else { 0. }, font(29., 700).within(260., 1).color(ink));
    if switch {
        g.text("Switch Profile", x + 54., y + 19., font(21., 600).color(fade(ink, 0.6)));
    }
    if let Some((name, _)) = &tv.update {
        let y = place(SIDE_UPDATE);
        let near = (1. - (y - mark).abs() / 60.).clamp(0., 1.);
        g.rect(rect(to.x + 22., y - 36., to.w - 44., 72.), 36., white(0.10 * shown * (1. - near)));
        g.rect(rect(to.x + 74. - 23., y - 23., 46., 46.), 23., [0.04, 0.52, 1., shown]);
        g.sign("wait", to.x + 74., y - 1., 28., white(shown));
        g.text("Update", to.x + 118., y - 13., font(28., 600).color(fade(mix(white(0.94), INK, near), shown)));
        g.text(&format!("Version {name} is ready"), to.x + 118., y + 17., font(20., 600).color(fade(mix(white(0.94), INK, near), 0.6 * shown)));
    }
    for (i, tab) in tabs.iter().enumerate() {
        let y = place(i);
        let near = (1. - (y - mark).abs() / 60.).clamp(0., 1.);
        let ink = fade(mix(white(0.94), INK, near), shown);
        g.sign(tab.sign(), to.x + 74., y, 36., ink);
        g.text(tab.name(), to.x + 118., y, font(31., 600).color(ink));
    }
    g.clip(None);
}

// ------------------------------------------------------------------------------- signing in

fn sign_in(tv: &mut Tv, g: &mut Gfx) {
    g.gradient(rect(0., 0., W, H), 0., [0.13, 0.15, 0.24, 1.], [0.02, 0.02, 0.04, 1.], (0., 1.));
    g.text("Sign In to Stremio", 170., 330., font(76., 800));
    g.text("Scan the code with your phone’s camera, or go to link.stremio.com and enter this code:", 170., 424., font(33., 500).within(860., 3).color(white(0.75)));
    if tv.code.is_empty() {
        busy(g, 200., 600.);
    } else {
        let mut x = 170.;
        let code = tv.code.clone();
        for letter in code.chars() {
            x += g.text(&letter.to_string(), x, 600., font(124., 800)) + 24.;
        }
    }
    g.look();
    button(g, 21, rect(170., 736., 250., 78.), true, "", "Not Now");
    // (An empty card would look broken: it comes with its code.)
    let there = g.spring("square", 0, if tv.square.is_some() { 1. } else { 0. }, 2.2, 0.8);
    if let Some((wide, dark)) = &tv.square {
        let alpha = there.clamp(0., 1.);
        let to = rect(1230., 290., 500., 500.).times(0.92 + 0.08 * there);
        g.shadow(to.moved(0., 30.), 48., 80., 0.4 * alpha);
        g.rect(to, 48., white(alpha));
        if tv.square_tex.is_none() {
            // Large dots, sharp when it is drawn at its own size.
            let dot = 12usize;
            let side = wide * dot;
            let bytes: Vec<u8> = (0..side * side)
                .flat_map(|i| {
                    let shade = if dark[(i / side / dot) * wide + (i % side) / dot] { 0 } else { 255 };
                    [shade, shade, shade, 255]
                })
                .collect();
            tv.square_tex = Some(g.upload(side as u32, side as u32, &bytes, true));
        }
        if let Some(tex) = &tv.square_tex {
            g.picture(tex, to.inset(44.), Look { tint: white(alpha), ..Default::default() });
        }
    }
}
