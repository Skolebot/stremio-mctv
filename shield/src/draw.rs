//! How it looks: Apple's TV app, on a television of 1920 × 1080 points.

use crate::{
    app::{At, Item, LETTERS, Lean, Page, SIDE_UPDATE, SIDE_WHO, TABS, Tab, Tv, Zone, clock, share},
    pictures::{self, Size},
};
use tvkit::*;

const SIDE: f32 = 80.;
const HEAD: Font = font(33., 700);

pub fn frame(tv: &mut Tv, g: &mut Gfx) {
    pictures::tick();
    g.real_glass = tv.set.glass;
    g.has_film = tv.page == Page::Playing;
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
    if tv.pushed {
        g.put("press", 0, 1.);
    }
    tv.turn_by_itself();
    // (Nobody sees the pages while the profiles lie over them.)
    let page = if tv.opening && tv.opened.is_none() { Page::Who } else { tv.page };
    match page {
        Page::Who => {}
        Page::SignIn => sign_in(tv, g),
        Page::Rows => rows(tv, g),
        Page::Film => film(tv, g),
        Page::Playing => playing(tv, g),
    }
    if page == Page::Rows {
        sidebar(tv, g);
    }
    if tv.out || g.glide("sources", 0, 0., 3.) > 0.01 {
        sources(tv, g);
    }
    if tv.who_seen() && !(tv.opening && tv.opened.is_none_or(|when| since(when).as_secs_f32() < 1.6)) {
        crate::who::frame(tv, g);
    }
    if tv.opening {
        match tv.opened {
            Some(when) => tv.opening = crate::who::opening(g, since(when).as_secs_f32()),
            None => {}
        }
    }
    let there = g.glide("note", 0, if tv.note.is_empty() { 0. } else { 1. }, 3.);
    if there > 0.01 && !tv.note.is_empty() {
        let wide = g.wide(&tv.note, font(29., 600)) + 96.;
        let to = rect(960. - wide / 2., 60. - 40. * (1. - there), wide, 76.);
        g.look();
        g.glass(to, Glass { alpha: there, menu: true, radius: 38., ..Default::default() });
        g.text(&tv.note, 960., to.cy(), font(29., 600).center().color(white(there)));
    }
}

// ------------------------------------------------------------------------------- pieces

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

/// A big picture over the whole screen, changing softly. `soft`: out of focus and dark, for rows to lie on.
fn behind(g: &mut Gfx, link: &str, other: &str, soft: f32, shift: f32) {
    let link = if pictures::missing(link, Size::Full) { other } else { link };
    let which = hash(link);
    let alpha = match pictures::get(g, link, Size::Full) {
        Some((tex, there)) => {
            let to = rect(0., shift, W, H).times(1. + 0.04 * soft);
            g.picture(&tex, to, Look { tint: [1. - 0.62 * soft, 1. - 0.62 * soft, 1. - 0.62 * soft, there], soft: soft * 4.5, part: Gfx::cover(&tex, to), ..Default::default() });
            there
        }
        None => 0.,
    };
    let _ = (which, alpha);
}

/// The one before stays below until the new one is there.
fn backdrop(tv_back: &str, other: &str, g: &mut Gfx, soft: f32, shift: f32) {
    thread_local!(static LAST: std::cell::RefCell<[(String, String); 2]> = std::cell::RefCell::default());
    let last = LAST.with_borrow_mut(|last| {
        if last[1].0 != tv_back {
            last[0] = std::mem::replace(&mut last[1], (tv_back.to_owned(), other.to_owned()));
        }
        last.clone()
    });
    behind(g, &last[0].0, &last[0].1, soft, shift);
    behind(g, &last[1].0, &last[1].1, soft, shift);
}

/// The drawn title, or its name in large letters. `y`: where it stands on.
fn title(g: &mut Gfx, name: &str, logo: &str, x: f32, y: f32, alpha: f32, most: (f32, f32)) {
    if let Some((tex, there)) = pictures::get(g, logo, Size::Logo) {
        let k = (most.0 / tex.w as f32).min(most.1 / tex.h as f32);
        let (w, h) = (tex.w as f32 * k, tex.h as f32 * k);
        g.picture(&tex, rect(x, y - h, w, h), Look { tint: white(alpha * there), ..Default::default() });
    } else if pictures::missing(logo, Size::Logo) {
        let size = if name.chars().count() > 22 { 66. } else { 92. };
        let font = font(size, 800).within(1000., 2).color(white(alpha));
        let lines = g.lines(name, font) as f32;
        g.text(name, x, y - size * 1.24 * (lines - 0.5), font);
    }
}

/// How a card leans when the remote comes to it: away from where it came from, then back.
pub fn lean(g: &mut Gfx, which: usize, on: bool, lean: Lean) -> (f32, f32) {
    if on && lean.new {
        g.put("lean x", which, -lean.x * 0.62);
        g.put("lean y", which, -lean.y * 0.46);
    }
    (g.spring("lean x", which, 0., 1.5, 0.55), g.spring("lean y", which, 0., 1.5, 0.55))
}

struct Card<'a> {
    link: &'a str,
    other: &'a str,
    size: Size,
    radius: f32,
    grow: f32,
}

/// A picture that lifts, leans and shines. Returns how large it is now, and its lean.
fn card(g: &mut Gfx, which: usize, to: Rect, on: bool, from: Lean, card: Card, dim: f32) -> (Rect, f32, (f32, f32)) {
    let lift = g.spring("lift", which, if on { 1. } else { 0. }, 2.6, 0.72);
    let press = g.glide("press", 0, 0., 5.) * if on { 1. } else { 0. };
    let tilt = lean(g, which, on, from);
    let k = 1. + (card.grow - 1.) * lift - 0.05 * press;
    let now = to.times(k);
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
            g.picture(&tex, now, Look { radius, tint: white(there), tilt, shine: lift.max(0.), dim, part: Gfx::cover(&tex, to), ..Default::default() });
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

fn progress(g: &mut Gfx, at: Rect, done: f32, alpha: f32, tilt: (f32, f32)) {
    g.tilted_rect(at, at.h / 2., white(0.34 * alpha), tilt);
    let full = rect(at.x, at.y, (at.w * done).max(at.h), at.h);
    g.tilted_rect(full, at.h / 2., white(alpha), tilt);
}

// ------------------------------------------------------------------------------- home, films, series, library, search

const TALL: (f32, f32, f32) = (250., 375., 42.);
const WIDE: (f32, f32, f32) = (404., 227., 40.);

fn rows(tv: &mut Tv, g: &mut Gfx) {
    let in_rows = tv.zone == Zone::Rows;
    let first = match tv.tab {
        Tab::Search => 396.,
        Tab::Library => 188.,
        _ => 850.,
    };
    let height = |wide: bool| if wide { WIDE.1 + 118. } else { TALL.1 + 128. };
    let mut tops = Vec::with_capacity(tv.lines.len());
    let mut y = first;
    for line in &tv.lines {
        tops.push(y);
        y += height(line.wide);
    }
    let wanted = match (in_rows, tops.get(tv.row)) {
        (true, Some(top)) if tv.row > 0 || tv.has_hero() => top - if tv.has_hero() { 300. } else { 188. },
        _ => 0.,
    };
    let scroll = g.glide("scroll", tv.tab as usize, wanted.max(0.), 1.9);

    if tv.has_hero() {
        let away = g.glide("away", 0, if in_rows { 1. } else { 0. }, 1.8);
        if let Some(item) = tv.hero().cloned() {
            backdrop(&item.back, &item.other, g, away, -scroll * 0.10);
        }
        g.gradient(rect(0., 0., 1150., H), 0., black(0.62 * (1. - away)), black(0.), (1., 0.));
        g.gradient(rect(0., 420., W, H - 420.), 0., black(0.), black(0.80 * (1. - away * 0.6)), (0., 1.));
        if away < 0.98 && let Some(item) = tv.hero().cloned() {
            hero(tv, g, &item, scroll, 1. - away);
        }
    } else {
        // Something calm: the picture of what is looked at, far out of focus.
        g.gradient(rect(0., 0., W, H), 0., [0.09, 0.10, 0.13, 1.], [0.03, 0.03, 0.04, 1.], (0., 1.));
        if let Some(item) = tv.lines.get(tv.row).and_then(|line| line.items.get(line.col)).filter(|_| in_rows) {
            let link = if pictures::missing(&item.card, Size::Poster) { &item.other } else { &item.card };
            if let Some((tex, there)) = pictures::get(g, link, Size::Poster) {
                g.picture(&tex, rect(-200., -300., W + 400., H + 600.), Look { tint: [0.42, 0.42, 0.42, there], soft: 6.4, ..Default::default() });
            }
        }
        if tv.tab == Tab::Search {
            search(tv, g, scroll);
        }
        if tv.tab == Tab::Library && !tv.lines.is_empty() {
            g.text("Library", W / 2., 86. - scroll, font(40., 700).center());
        }
        if tv.tab == Tab::Settings {
            settings(tv, g);
        }
    }

    let from = tv.lean;
    for (r, top) in tops.iter().enumerate() {
        let y = top - scroll;
        let line = &tv.lines[r];
        if y > H + 40. || y + height(line.wide) < -60. {
            // The next ones' pictures, before they are in sight.
            if y > H && y < H + 700. {
                let size = if line.wide { Size::Wide } else { Size::Poster };
                for item in line.items.iter().skip(line.col.saturating_sub(1)).take(7) {
                    pictures::soon(&item.card, size);
                }
            }
            continue;
        }
        let (w, h, gap) = if line.wide { WIDE } else { TALL };
        let here = in_rows && r == tv.row;
        // The heading makes room for the one that lifts.
        let room = g.glide("room", hash(&line.title) ^ tv.tab as usize, if here { 1. } else { 0. }, 2.4);
        g.text(&line.title, SIDE, y + 20. - 13. * room, HEAD);
        let most = (line.items.len() as f32 * (w + gap) - gap - (W - 2. * SIDE)).max(0.);
        let before = if line.wide { 1 } else { 2 };
        let slide = g.glide("slide", hash(&line.title) ^ tv.tab as usize, (line.col.saturating_sub(before) as f32 * (w + gap)).min(most), 2.);
        let place = |c: usize| rect(SIDE + c as f32 * (w + gap) - slide, y + 58., w, h);
        // The chosen one last, over its neighbours.
        let order = (0..line.items.len()).filter(|c| *c != line.col).chain(Some(line.col).filter(|c| *c < line.items.len()));
        for c in order {
            let to = place(c);
            if to.x > W + 60. || to.x + w < -60. {
                continue;
            }
            let item = &line.items[c];
            let which = hash(&item.id) ^ (r << 8) ^ tv.tab as usize;
            let on = here && c == line.col;
            if line.wide { going(g, which, to, on, from, item) } else { poster(g, which, to, on, from, item) }
        }
    }
    if tv.busy {
        busy(g, W / 2., if tv.tab == Tab::Search { 620. } else { 700. });
    }
    if !tv.empty.is_empty() {
        g.text(tv.empty, W / 2., 600., font(33., 500).center().within(1100., 2).color(white(0.65)));
    }
}

fn hero(tv: &Tv, g: &mut Gfx, item: &Item, scroll: f32, there: f32) {
    let turn = g.glide("turn", tv.turn + 1, 1., 2.);
    let _ = turn;
    let there = there * there;
    let up = -scroll * 0.6;
    title(g, &item.name, &item.logo, SIDE, 562. + up, there, (620., 190.));
    g.text(&item.line, SIDE, 604. + up, font(27., 600).color(white(0.86 * there)));
    g.text(&item.words, SIDE, 646. + up, font(27., 500).within(860., 2).color(white(0.80 * there)));
    if there > 0.3 {
        g.look();
        let on = |place: usize| tv.zone == Zone::Buttons && tv.button == place && tv.side.is_none();
        let shift = -scroll;
        button(g, 1, rect(SIDE, 726. + shift, 250., 78.), on(0), "play", "Play");
        button(g, 2, rect(SIDE + 278., 726. + shift, 78., 78.), on(1), if tv.hero_kept() { "tick" } else { "plus" }, "");
        // Which of them it is.
        if tv.featured.len() > 1 {
            let many = tv.featured.len() as f32;
            let wide = many * 26. + 34.;
            let to = rect(W / 2. - wide / 2., 751. + shift, wide, 30.);
            g.glass(to, Glass { ..Default::default() });
            for i in 0..tv.featured.len() {
                let on = g.glide("dot", i, if i == tv.turn { 1. } else { 0. }, 3.);
                g.rect(rect(to.x + 30. + i as f32 * 26. - 5. - 1.5 * on, to.cy() - 5. - 1.5 * on, 10. + 3. * on, 10. + 3. * on), 7., white(0.42 + 0.58 * on));
            }
        }
    }
}

fn poster(g: &mut Gfx, which: usize, to: Rect, on: bool, from: Lean, item: &Item) {
    let (now, k, tilt) = card(g, which, to, on, from, Card { link: &item.card, other: &item.other, size: Size::Poster, radius: 20., grow: 1.105 }, if item.progress > 0. { 0.45 } else { 0. });
    let middle = (now.cx(), now.cy());
    if pictures::missing(&item.card, Size::Poster) && pictures::missing(&item.other, Size::Poster) {
        g.text_at(&item.name, now.cx(), now.cy(), font(27., 700).center().within(to.w - 40., 3), k, tilt, middle);
    }
    if item.progress > 0. {
        progress(g, rect(now.x + 18. * k, now.y + now.h - 26. * k, now.w - 36. * k, 7. * k), item.progress, 1., tilt);
    }
    // Its name, only while it is looked at.
    let named = g.glide("named", which, if on { 1. } else { 0. }, 2.6);
    if named > 0.01 {
        g.text(&item.name, to.cx(), to.y + to.h + 42. + 6. * named, font(25., 600).center().within(to.w + 60., 1).color(white(named)));
    }
}

/// What is being watched: the picture, and on it how far.
fn going(g: &mut Gfx, which: usize, to: Rect, on: bool, from: Lean, item: &Item) {
    let (now, k, tilt) = card(g, which, to, on, from, Card { link: &item.card, other: &item.other, size: Size::Wide, radius: 22., grow: 1.095 }, 0.82);
    let middle = (now.cx(), now.cy());
    let left = now.x + 22. * k;
    g.text_at(&item.name, left, now.y + now.h - 74. * k, font(27., 700).within(to.w - 44., 1), k, tilt, middle);
    let y = now.y + now.h - 32. * k;
    let bar = 84. * k;
    progress(g, rect(left, y - 3.5 * k, bar, 7. * k), item.progress, 1., tilt);
    g.text_at(&item.sub, left + bar + 16. * k, y, font(22., 600).within(to.w - 150., 1).color(white(0.88)), k, tilt, middle);
}

fn search(tv: &Tv, g: &mut Gfx, scroll: f32) {
    let y = 132. - scroll;
    let empty = tv.words.is_empty();
    let words = if empty { "Films, Series and People" } else { &tv.words };
    let wide = g.text(words, W / 2., y, font(54., 700).center().color(white(if empty { 0.36 } else { 1. })));
    if !empty && tv.zone == Zone::Letters {
        g.rect(rect(W / 2. + wide / 2. + 8., y - 30., 4., 60.), 2., white(0.9));
    }
    // Apple's keyboard for the remote: all in one line.
    let many = LETTERS.chars().count();
    let step = 49.;
    let line = many as f32 * step + 2. * 128.;
    let from = W / 2. - line / 2.;
    let y = y + 118.;
    g.look();
    g.glass(rect(from - 34., y - 44., line + 68., 88.), Glass { ..Default::default() });
    let at = |i: usize| if i < many { (from + (i as f32 + 0.5) * step, 58.) } else { (from + many as f32 * step + (i - many) as f32 * 128. + 64., 122.) };
    let on = tv.zone == Zone::Letters;
    let (x, w) = at(tv.letter);
    let (x, w) = (g.spring("letter x", 0, x, 3.4, 0.85), g.spring("letter w", 0, w, 3.4, 0.85));
    let lit = g.glide("letter", 0, if on { 1. } else { 0. }, 3.);
    g.rect(rect(x - w / 2., y - 33., w, 66.), 22., white(lit * 0.96));
    for i in 0..many + 2 {
        let near = if i == tv.letter { lit } else { 0. };
        let ink = mix(white(0.86), INK, near);
        let (cx, _) = at(i);
        match LETTERS.chars().nth(i) {
            Some(letter) => g.text(&letter.to_string(), cx, y, font(33., 600).center().color(ink)),
            None => g.text(if i == many { "space" } else { "delete" }, cx, y, font(26., 600).center().color(ink)),
        };
    }
}

fn settings(tv: &Tv, g: &mut Gfx) {
    g.text("Settings", W / 2., 110., font(54., 700).center());
    // Left what it is about, right the list, as in Apple's.
    g.sign("gear", 470., 470., 230., white(0.9));
    let hints = [
        "Play starts the best source that is ready. Off: you choose each time.",
        "Glass that bends what is behind it. Off: plain and lighter.",
        "Which subtitles come on by themselves.",
        "Which sound a film starts with, when it has several.",
        "Asks GitHub now and then, and tells you in the sidebar. Off: it never asks.",
        if tv.account().is_empty() { "Your library and add-ons from your Stremio account." } else { "Your library stays in your account." },
    ];
    g.text(hints[tv.set_at], 470., 660., font(27., 500).center().within(560., 3).color(white(0.62)));
    let foot = format!("Stremio TV {}  ·  not made by Stremio", env!("CARGO_PKG_VERSION"));
    g.text(&foot, 470., 800., font(22., 500).center().color(white(0.38)));
    for (i, (name, value)) in tv.settings().iter().enumerate() {
        let on = tv.zone == Zone::Settings && tv.set_at == i && tv.side.is_none();
        let lit = g.spring("setting", i, if on { 1. } else { 0. }, 3.2, 0.8);
        let to = rect(930., 220. + i as f32 * 102., 850., 86.).times(1. + 0.025 * lit);
        if lit > 0.02 {
            g.shadow(to.moved(0., 10. * lit), 24., 44., 0.3 * lit);
        }
        g.rect(to, 24., mix(white(0.11), white(0.96), lit.clamp(0., 1.)));
        let ink = mix(WHITE, INK, lit.clamp(0., 1.));
        g.text(name, to.x + 36., to.cy(), font(31., 600).color(ink));
        g.text(value, to.x + to.w - 36., to.cy(), font(31., 500).right().color(fade(ink, 0.6)));
    }
}

// ------------------------------------------------------------------------------- the sidebar

/// A small piece of glass in the corner that says where you are, and grows into the sidebar.
fn sidebar(tv: &Tv, g: &mut Gfx) {
    let open = g.spring("side", 0, if tv.side.is_some() { 1. } else { 0. }, 2.3, 0.86);
    let now = open.clamp(0., 1.);
    let scrolled = tv.zone == Zone::Rows && tv.row > 0;
    let there = g.glide("side small", 0, if scrolled && tv.side.is_none() { 0. } else { 1. }, 3.);
    if there < 0.01 {
        return;
    }
    let (_, name, sign) = TABS.iter().find(|(tab, ..)| *tab == tv.tab).expect("every page has a place");
    let small = rect(48., 44., g.wide(name, font(29., 700)) + 118., 66.);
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
    let at = tv.side.unwrap_or_else(|| TABS.iter().position(|(tab, ..)| *tab == tv.tab).unwrap_or(0));
    let place = |i: usize| match i {
        SIDE_WHO => to.y + 82.,
        SIDE_UPDATE => to.y + to.h - 214.,
        i => to.y + 190. + i as f32 * 84. + if i == 5 { to.h - 190. - 6. * 84. - 40. } else { 0. },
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
    let round = rect(x - 34., y - 34., 68., 68.);
    match person.as_ref().and_then(|person| pictures::get(g, &person.picture(), Size::Face)) {
        Some((tex, there)) => g.picture(&tex, round, Look { radius: 34., tint: white(shown * there), ..Default::default() }),
        None => {
            g.gradient(round, 34., [0.55, 0.45, 0.95, shown], [0.30, 0.20, 0.72, shown], (0., 1.));
            let letter: String = who.chars().next().map_or(String::new(), |c| c.to_uppercase().collect());
            g.text(&letter, x, y, font(33., 700).center().color(white(shown)));
        }
    }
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
    for (i, (_, name, sign)) in TABS.iter().enumerate() {
        let y = place(i);
        let near = (1. - (y - mark).abs() / 60.).clamp(0., 1.);
        let ink = fade(mix(white(0.94), INK, near), shown);
        g.sign(sign, to.x + 74., y, 36., ink);
        g.text(name, to.x + 118., y, font(31., 600).color(ink));
    }
    g.clip(None);
}

// ------------------------------------------------------------------------------- a film

fn film(tv: &mut Tv, g: &mut Gfx) {
    let film = &tv.film;
    let below = matches!(tv.zone, Zone::Seasons | Zone::Parts);
    let away = g.glide("film away", 0, if below { 1. } else { 0. }, 1.8);
    let has_parts = !film.parts.is_empty();
    let up = away * 470.;
    let link = if pictures::missing(&film.back, Size::Full) { &film.other } else { &film.back };
    backdrop(link, &film.other, g, away * 0.9, 0.);
    g.gradient(rect(0., 0., 1250., H), 0., black(0.60 * (1. - away)), black(0.), (1., 0.));
    g.gradient(rect(0., 380., W, H - 380.), 0., black(0.), black(0.84 * (1. - away * 0.6)), (0., 1.));
    let low = if has_parts { 0. } else { 190. };
    let there = (1. - away * 1.4).max(0.);
    let y = low - up;
    if there > 0. {
        title(g, &film.name, &film.logo, SIDE, 468. + y, there, (680., 210.));
        g.text(&film.line, SIDE, 512. + y, font(27., 600).color(white(0.86 * there)));
        let words = font(27., 500).within(930., 3).color(white(0.84 * there));
        g.text(&film.words, SIDE, 556. + y, words);
    }
    g.look();
    let on = |place: usize| tv.zone == Zone::Buttons && tv.button == place && !tv.out;
    if y > -640. {
        let wide = (g.wide(&film.label, font(31., 700)) + 132.).max(250.);
        let y = 682. + y;
        button(g, 11, rect(SIDE, y, wide, 78.), on(0), "play", &film.label);
        button(g, 12, rect(SIDE + wide + 28., y, 228., 78.), on(1), "list", "Sources");
        button(g, 13, rect(SIDE + wide + 284., y, 78., 78.), on(2), if film.kept { "tick" } else { "plus" }, "");
    }
    if has_parts {
        let y = 826. - up;
        // The seasons.
        let mut x = SIDE;
        let names: Vec<String> = film.seasons.iter().map(|season| if *season == 0 { "Specials".to_owned() } else { format!("Season {season}") }).collect();
        let face = font(31., 700);
        let widths: Vec<f32> = names.iter().map(|name| g.wide(name, face) + 52.).collect();
        let to_here: f32 = widths[..film.season.min(widths.len())].iter().sum();
        x -= g.glide("seasons", 0, (to_here - 900.).max(0.), 2.);
        let on_seasons = g.glide("on seasons", 0, if tv.zone == Zone::Seasons { 1. } else { 0. }, 3.);
        let mark = (g.spring("season x", 0, to_here, 3., 0.85), g.spring("season w", 0, widths.get(film.season).copied().unwrap_or(0.), 3., 0.85));
        g.rect(rect(x - 26. + mark.0 + 4., y - 32., mark.1 - 8., 64.), 32., mix(white(0.0), white(0.95), on_seasons));
        for (i, name) in names.iter().enumerate() {
            let is = i == film.season;
            let ink = if is { mix(WHITE, INK, on_seasons) } else { white(0.5) };
            if x < W && x + widths[i] > 0. {
                g.text(name, x, y, face.color(ink));
            }
            x += widths[i];
        }
        // The episodes.
        let (w, h, gap) = (404., 227., 40.);
        let most = (film.in_season.len() as f32 * (w + gap) - gap - (W - 2. * SIDE)).max(0.);
        let slide = g.glide("parts", film.season, (film.part.saturating_sub(1) as f32 * (w + gap)).min(most), 2.);
        let order: Vec<usize> = (0..film.in_season.len()).filter(|c| *c != film.part).chain(Some(film.part).filter(|c| *c < film.in_season.len())).collect();
        for c in order {
            let to = rect(SIDE + c as f32 * (w + gap) - slide, y + 58., w, h);
            if to.x > W + 60. || to.x + w < -60. {
                continue;
            }
            let part = &film.parts[film.in_season[c]];
            let on = tv.zone == Zone::Parts && c == film.part;
            let which = hash(&part.id);
            let (now, k, tilt) = card(g, which, to, on, tv.lean, Card { link: &part.picture, other: &film.other, size: Size::Wide, radius: 22., grow: 1.08 }, if part.progress > 0. { 0.4 } else { 0. });
            if part.progress > 0. {
                progress(g, rect(now.x + 20. * k, now.y + now.h - 26. * k, now.w - 40. * k, 7. * k), part.progress, 1., tilt);
            }
            if part.seen {
                let (x, y) = (now.x + now.w - 36. * k, now.y + 36. * k);
                g.rect(rect(x - 18., y - 18., 36., 36.), 18., white(0.94));
                g.sign("tick", x, y, 24., INK);
            }
            let down = g.glide("part down", which, if on { 12. } else { 0. }, 3.);
            let y = to.y + h + 36. + down;
            g.text(&format!("Episode {}", part.episode), to.x, y, font(21., 600).color(white(0.55)));
            g.text(&part.title, to.x, y + 34., font(27., 700).within(w, 1));
            g.text(&part.words, to.x, y + 70., font(23., 500).within(w, 3).color(white(0.62)));
        }
    }
    if tv.busy {
        busy(g, W / 2., 880.);
    }
}

// ------------------------------------------------------------------------------- where it comes from

fn sources(tv: &Tv, g: &mut Gfx) {
    let out = g.spring("sources", 0, if tv.out { 1. } else { 0. }, 2.2, 0.88);
    if out < 0.01 {
        return;
    }
    g.rect(rect(0., 0., W, H), 0., black(0.42 * out.min(1.)));
    g.look();
    let to = rect(W - 940. * out, 40., 900., 1000.);
    g.glass(to, Glass { menu: true, radius: 52., ..Default::default() });
    g.text("Sources", to.x + 48., to.y + 62., font(40., 700));
    let say = match (tv.sources.len(), tv.loading) {
        (_, 1..) => "Still looking…".to_owned(),
        (0, _) => String::new(),
        (many, _) => format!("{many} found"),
    };
    g.text(&say, to.x + to.w - 48., to.y + 64., font(26., 500).right().color(white(0.6)));
    if tv.sources.is_empty() {
        busy(g, to.cx(), to.cy());
        return;
    }
    let (row, top) = (124., to.y + 112.);
    let tall = to.h - 136.;
    let most = (tv.sources.len() as f32 * row - tall).max(0.);
    let slide = g.glide("source slide", 0, (tv.source as f32 * row - tall / 2. + row / 2.).clamp(0., most), 2.6);
    let mark = g.spring("source at", 0, tv.source as f32 * row, 3.2, 0.88) - slide + top;
    g.clip(Some(rect(to.x, top - 6., to.w, tall + 6.)));
    let pill = rect(to.x + 24., mark + 4., to.w - 48., row - 8.);
    g.rect(pill, 28., white(0.95));
    for (i, source) in tv.sources.iter().enumerate() {
        let y = top + i as f32 * row - slide;
        if y > to.y + to.h || y + row < top {
            continue;
        }
        let near = (1. - (y - mark).abs() / 80.).clamp(0., 1.);
        let ink = mix(WHITE, INK, near);
        let badges = &source.badges;
        let res = if badges.resolution.is_empty() { "–" } else { &badges.resolution };
        g.text(res, to.x + 56., y + row / 2., font(35., 800).color(ink));
        let x = to.x + 190.;
        let name = if badges.plain || badges.quality.is_empty() { &source.words } else { &badges.quality };
        let mut at = x + g.text(name, x, y + 42., font(28., 700).within(300., 1).color(ink)) + 16.;
        for badge in badges.badges.iter().take(5) {
            let face = font(19., 700).color(fade(ink, 0.86));
            let wide = g.wide(badge, face) + 22.;
            if at + wide > to.x + to.w - 120. {
                break;
            }
            g.rect(rect(at, y + 26., wide, 33.), 9., fade(ink, 0.15));
            g.text(badge, at + 11., y + 42.5, face);
            at += wide + 9.;
        }
        g.text(&source.facts(), x, y + 84., font(23., 500).within(590., 1).color(fade(ink, 0.64)));
        let (sign, strong) = match badges.state {
            crate::stream_badges::State::Ready => ("bolt", 0.95),
            crate::stream_badges::State::Waiting => ("wait", 0.5),
            _ => continue,
        };
        g.sign(sign, to.x + to.w - 74., y + row / 2., 36., fade(ink, strong));
    }
    g.clip(None);
}

// ------------------------------------------------------------------------------- playing

fn playing(tv: &mut Tv, g: &mut Gfx) {
    tv.tick();
    let out = g.glide("playing", 0, if tv.shown { 1. } else { 0. }, 2.6);
    let info = g.spring("info", 0, if tv.info { 1. } else { 0. }, 2.3, 0.88);
    if out > 0.01 {
        g.gradient(rect(0., 560., W, 520.), 0., black(0.), black(0.72 * out), (0., 1.));
    }
    let words = tv.words_now();
    if !words.is_empty() {
        let face = font(50., 600).center().within(1500., 4);
        let lines = g.lines(&words, face) as f32;
        let y = 992. - 62. * (lines - 0.5) - 250. * out - 210. * info;
        for (dx, dy) in [(-2.5, 0.), (2.5, 0.), (0., -2.5), (0., 3.), (2., 2.), (-2., 2.), (2., -2.), (-2., -2.)] {
            g.text(&words, W / 2. + dx, y + dy, face.color(black(0.85)));
        }
        g.text(&words, W / 2., y, face);
    }
    if tv.waiting {
        busy(g, W / 2., H / 2.);
    }
    if tv.fast {
        g.look();
        let to = rect(W / 2. - 84., 54., 168., 62.);
        g.glass(to, Glass::default());
        g.text("1.5×", to.cx() - 16., to.cy(), font(29., 700).center());
        g.sign("ahead", to.cx() + 42., to.cy(), 28., WHITE);
    }
    if out < 0.01 {
        return;
    }
    let up = -34. * (1. - out) + 300. * info;
    let y = |v: f32| v - up;
    g.text(&tv.play_line, SIDE, y(790.), font(26., 600).within(1200., 1).color(white(0.78 * out)));
    g.text(&tv.film.name, SIDE, y(836.), font(48., 700).within(1200., 1).color(white(out)));
    g.look();
    // The signs, over the end of the line.
    let signs: &[&'static str] = if tv.has_next { &["words", "sound", "next"] } else { &["words", "sound"] };
    for (i, sign) in signs.iter().enumerate() {
        let to = rect(W - SIDE - (signs.len() - i) as f32 * 86. + 14., y(790.), 72., 72.);
        let on = tv.at == At::Sign(i) && tv.pick.is_empty();
        let lit = g.spring("play sign", i, if on { 1. } else { 0. }, 3.2, 0.75);
        let now = to.times(1. + 0.09 * lit);
        g.glass(now, Glass { cover: white(0.93 * lit.clamp(0., 1.)), alpha: out, clear: 1., ..Default::default() });
        g.sign(sign, now.cx(), now.cy(), 36., fade(mix(WHITE, INK, lit.clamp(0., 1.)), out));
    }
    // The line itself is glass, and fills with light.
    let on = g.glide("line", 0, if tv.at == At::Line { 1. } else { 0. }, 3.);
    let tall = lerp(12., 20., on);
    let line = rect(SIDE, y(900.) - tall / 2., W - 2. * SIDE, tall);
    g.glass(line, Glass { alpha: out, scale: 1., clear: 1., ..Default::default() });
    let now = tv.clock().min(tv.len.max(1));
    let done = share(now, tv.len);
    let done = g.glide("done", 0, done, 4.);
    g.rect(rect(line.x, line.y, line.w * share(tv.ready, tv.len), tall), tall / 2., white(0.20 * out));
    let full = rect(line.x, line.y, (line.w * done).max(tall), tall);
    g.rect(full, tall / 2., white(0.95 * out));
    let face = font(25., 600).color(white(0.92 * out));
    let time = clock(now);
    let wide = g.wide(&time, face);
    let end = if tv.len > 0 { format!("−{}", clock(tv.len.saturating_sub(now))) } else { String::new() };
    let last = g.text(&end, line.x + line.w, y(940.), face.right().color(white(0.72 * out)));
    let x = (line.x + line.w * done).clamp(line.x + wide / 2., line.x + line.w - last - wide / 2. - 24.);
    if tv.paused {
        g.sign("pause", x - wide / 2. - 20., y(940.), 24., white(out));
    }
    g.text(&time, x, y(940.), face.center());
    // Under it: what else there is to see.
    let mut x = SIDE;
    for (i, name) in tv.play_tabs().iter().enumerate() {
        let wide = g.wide(name, font(29., 700)) + 60.;
        let on = tv.at == At::Tab(i) && !tv.out;
        let lit = g.spring("play tab", i, if on { 1. } else { 0. }, 3.2, 0.78);
        let to = rect(x, y(978.), wide, 62.).times(1. + 0.06 * lit);
        g.glass(to, Glass { cover: white(0.93 * lit.clamp(0., 1.)), alpha: out, clear: 1., ..Default::default() });
        g.text(name, to.cx(), to.cy(), font(29., 700).center().color(fade(mix(WHITE, INK, lit.clamp(0., 1.)), out)));
        x += wide + 20.;
    }
    if info > 0.01 {
        let to = rect(SIDE, 1090. - 330. * info, W - 2. * SIDE, 290.);
        g.look();
        g.glass(to, Glass { menu: true, radius: 40., ..Default::default() });
        let film = &tv.film;
        let picture = rect(to.x + 30., to.y + 30., 153., 230.);
        if let Some((tex, there)) = pictures::get(g, &film.poster, Size::Poster) {
            g.picture(&tex, picture, Look { radius: 16., tint: white(there), part: Gfx::cover(&tex, picture), ..Default::default() });
        }
        let x = picture.x + picture.w + 36.;
        g.text(&film.name, x, to.y + 58., font(36., 700).within(1300., 1));
        g.text(&film.line, x, to.y + 104., font(25., 600).color(white(0.72)));
        g.text(&film.words, x, to.y + 150., font(26., 500).within(1420., 4).color(white(0.86)));
    }
    // Subtitles and sound to choose from.
    let picks = g.spring("pick", 0, if tv.pick.is_empty() { 0. } else { 1. }, 2.8, 0.82);
    if !tv.pick.is_empty() && picks > 0.01 {
        let rows = tv.pick.len().min(7) as f32;
        let tall = rows * 72. + 92.;
        let whole = rect(W - SIDE - 520., y(764.) - tall, 520., tall);
        let k = lerp(0.72, 1., picks);
        // It grows out of its sign.
        let to = rect(whole.x + whole.w * (1. - k), whole.y + whole.h * (1. - k), whole.w * k, whole.h * k);
        g.glass(to, Glass { menu: true, radius: 40., alpha: picks.clamp(0., 1.), ..Default::default() });
        let there = ((picks - 0.4) / 0.6).clamp(0., 1.);
        g.text(tv.pick_title, to.x + 40., to.y + 44., font(25., 600).color(white(0.62 * there)));
        let top = to.y + 78.;
        let most = (tv.pick.len() as f32 - rows) * 72.;
        let slide = g.glide("pick slide", 0, ((tv.pick_at as f32 - 3.) * 72.).clamp(0., most), 3.);
        let mark = g.spring("pick at", 0, tv.pick_at as f32 * 72., 3.4, 0.88) - slide + top;
        g.clip(Some(rect(to.x, top - 4., to.w, rows * 72. + 6.)));
        g.rect(rect(to.x + 14., mark + 2., to.w - 28., 66.), 26., white(0.95 * there));
        for (i, (name, _)) in tv.pick.iter().enumerate() {
            let y = top + i as f32 * 72. - slide + 35.;
            if y < top - 40. || y > to.y + to.h + 40. {
                continue;
            }
            let near = (1. - (y - 35. - mark).abs() / 50.).clamp(0., 1.);
            let ink = fade(mix(WHITE, INK, near), there);
            if tv.pick_is == i {
                g.sign("tick", to.x + 48., y, 30., ink);
            }
            g.text(name, to.x + 80., y, font(30., 600).within(to.w - 120., 1).color(ink));
        }
        g.clip(None);
    }
}

// ------------------------------------------------------------------------------- signing in

fn sign_in(tv: &mut Tv, g: &mut Gfx) {
    g.gradient(rect(0., 0., W, H), 0., [0.13, 0.15, 0.24, 1.], [0.02, 0.02, 0.04, 1.], (0., 1.));
    g.text("Sign In to Stremio", 170., 330., font(76., 800));
    g.text("Point your phone's camera at the square, or go to link.stremio.com and type this code.", 170., 424., font(33., 500).within(860., 3).color(white(0.75)));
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
    let to = rect(1230., 290., 500., 500.);
    g.shadow(to.moved(0., 30.), 48., 80., 0.4);
    g.rect(to, 48., WHITE);
    if let Some((wide, dark)) = &tv.square {
        if tv.square_tex.is_none() {
            // Large dots, sharp when it is drawn at its own size.
            let dot = 12usize;
            let side = wide * dot;
            let bytes: Vec<u8> = (0..side * side).flat_map(|i| {
                let shade = if dark[(i / side / dot) * wide + (i % side) / dot] { 0 } else { 255 };
                [shade, shade, shade, 255]
            }).collect();
            tv.square_tex = Some(g.upload(side as u32, side as u32, &bytes, true));
        }
        if let Some(tex) = &tv.square_tex {
            g.picture(tex, to.inset(44.), Look::default());
        }
    }
}
