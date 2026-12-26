//! How the home screen looks: tvOS on a television of 1920 × 1080 points.

use crate::app::{At, CONTROL, Home, Lean, MENU, Order, Over, Pic, SETTINGS, tell};
use std::rc::Rc;
use tvkit::*;

pub const LANDS: [(&str, Landscape); 8] = [
    ("Lake at Dusk", Landscape { kind: 1, sky: [0.10, 0.10, 0.30], horizon: [1.0, 0.62, 0.40], near: [0.05, 0.05, 0.14], sun: [0.64, 0.40], seed: 5. }),
    ("Winter Forest", Landscape { kind: 0, sky: [0.05, 0.16, 0.28], horizon: [0.62, 0.84, 0.88], near: [0.03, 0.09, 0.14], sun: [0.66, 0.36], seed: 11. }),
    ("City Night", Landscape { kind: 2, sky: [0.05, 0.05, 0.16], horizon: [0.78, 0.30, 0.42], near: [0.03, 0.03, 0.09], sun: [0.70, 0.38], seed: 3. }),
    ("Dunes", Landscape { kind: 3, sky: [0.20, 0.16, 0.34], horizon: [0.98, 0.66, 0.42], near: [0.30, 0.12, 0.10], sun: [0.30, 0.38], seed: 23. }),
    ("Moonlit Sea", Landscape { kind: 1, sky: [0.02, 0.06, 0.12], horizon: [0.22, 0.62, 0.66], near: [0.01, 0.05, 0.08], sun: [0.70, 0.28], seed: 17. }),
    ("Red Hills", Landscape { kind: 0, sky: [0.24, 0.05, 0.10], horizon: [1.0, 0.52, 0.28], near: [0.10, 0.02, 0.05], sun: [0.34, 0.40], seed: 29. }),
    ("Morning City", Landscape { kind: 2, sky: [0.12, 0.26, 0.46], horizon: [1.0, 0.80, 0.56], near: [0.07, 0.11, 0.22], sun: [0.74, 0.44], seed: 41. }),
    ("Violet Dunes", Landscape { kind: 3, sky: [0.06, 0.05, 0.20], horizon: [0.60, 0.42, 0.86], near: [0.10, 0.05, 0.22], sun: [0.68, 0.30], seed: 8. }),
];

const SIDE: f32 = 80.;
const DOCK_TOP: f32 = 798.;

struct Sizes {
    w: f32,
    h: f32,
    gap: f32,
    down: f32,
    radius: f32,
}

fn sizes(home: &Home) -> Sizes {
    if home.kept.large { Sizes { w: 312., h: 187., gap: 50., down: 86., radius: 40. } } else { Sizes { w: 256., h: 154., gap: 44.8, down: 78., radius: 33. } }
}

/// A picture that Java makes or fetches, when it is here.
fn pic(home: &mut Home, g: &mut Gfx, key: &str, from: &str) -> Option<(Rc<Tex>, f32)> {
    match home.pics.get(key) {
        Some(Pic::Here(tex)) => return Some((tex.clone(), g.glide("picture", hash(key), 1., 3.))),
        Some(Pic::Asked | Pic::Missing) => return None,
        Some(Pic::Came(..)) => {}
        None => {
            home.pics.insert(key.to_owned(), Pic::Asked);
            tell(&Order::Picture { key: key.to_owned(), from: from.to_owned() });
            return None;
        }
    }
    let Some(Pic::Came(w, h, bytes)) = home.pics.remove(key) else { return None };
    let tex = Rc::new(g.upload(w, h, &bytes, true));
    home.pics.insert(key.to_owned(), Pic::Here(tex.clone()));
    g.put("picture", hash(key), 0.);
    g.moving = true;
    Some((tex, 0.))
}

pub fn frame(home: &mut Home, g: &mut Gfx) {
    g.real_glass = home.kept.glass;
    if home.pushed {
        g.put("press", 0, 1.);
    }
    let size = sizes(home);
    let dock = home.kept.dock.len();
    let columns = home.columns();
    let place = match home.at {
        At::App(place) => place,
        _ => home.back as usize,
    };
    // In the dock the screen stands; below it the rows come up to the middle.
    let row_of = |place: usize| if place < dock { 0 } else { 1 + (place - dock) / columns };
    let row = if matches!(home.at, At::App(_)) { row_of(place) } else { 0 };
    let grid_top = DOCK_TOP + size.h + 150.;
    let step = size.h + size.down;
    let rows = (home.count() - dock).div_ceil(columns);
    let most = (grid_top + rows as f32 * step - 1010.).max(0.);
    let wanted = if row == 0 { 0. } else { (grid_top + (row - 1) as f32 * step - 400.).clamp(0., most.max(grid_top - 640.)) };
    let scroll = g.glide("scroll", 0, wanted, 1.9);
    let below = (scroll / 420.).clamp(0., 1.);

    wallpaper(home, g, below);
    let over = !matches!(home.over, Over::None | Over::Menu(_));
    let busy = g.glide("over", 0, if over { 1. } else { 0. }, 2.4);

    if below < 1. {
        shelf(home, g, scroll, 1. - below);
    }
    g.look();
    // The dock: a sheet of glass that the favourites lie on.
    let panel = rect(SIDE - 34., DOCK_TOP - 36. - scroll, W - 2. * SIDE + 68., size.h + 72.);
    if dock > 0 && panel.y + panel.h > -40. {
        g.glass(panel, Glass { radius: 58., clear: 0.4, scale: 2.4, ..Default::default() });
    }
    // The chosen one last, over its neighbours.
    let all = home.count();
    let chosen = matches!(home.at, At::App(_)).then_some(place);
    let spot = |place: usize| {
        if place < dock {
            // Few of them stand in the middle.
            let wide = dock as f32 * (size.w + size.gap) - size.gap;
            let from = if dock < columns { (W - wide) / 2. } else { SIDE };
            rect(from + place as f32 * (size.w + size.gap), DOCK_TOP, size.w, size.h)
        } else {
            let i = place - dock;
            rect(SIDE + (i % columns) as f32 * (size.w + size.gap), grid_top + (i / columns) as f32 * step, size.w, size.h)
        }
    };
    let mut where_chosen = rect(0., 0., 0., 0.);
    for i in (0..all).filter(|i| Some(*i) != chosen).chain(chosen.filter(|i| *i < all)) {
        let Some(id) = home.app(i).cloned() else { continue };
        let which = hash(&id);
        let to = spot(i);
        // Each glides to its new place when they are moved.
        let (x, y) = (g.glide("x", which, to.x, 2.4), g.glide("y", which, to.y, 2.4));
        let to = rect(x, y - scroll, to.w, to.h);
        if to.y > H + 60. || to.y + to.h < -90. {
            continue;
        }
        let on = Some(i) == chosen && !over;
        let now = icon(home, g, &id, which, to, on, &size, if i < dock { 26. } else { 0. });
        if Some(i) == chosen {
            where_chosen = now;
        }
    }
    status(home, g, scroll, busy);
    if let Over::Menu(at) = home.over {
        menu(home, g, at, where_chosen);
    } else {
        g.put("menu", 0, 0.);
    }
    if busy > 0.01 {
        g.rect(rect(0., 0., W, H), 0., black(if matches!(home.over, Over::Switcher(_)) { 0.72 } else { 0.36 } * busy));
    }
    match home.over {
        Over::Control(at) => control(home, g, at),
        Over::Switcher(at) => switcher(home, g, at, busy),
        Over::Settings(at) => settings(home, g, at, busy),
        _ => g.put("control", 0, 0.),
    }
    launch(home, g, where_chosen);
    let there = g.glide("note", 0, if home.note.is_empty() { 0. } else { 1. }, 3.);
    if there > 0.01 && !home.note.is_empty() {
        let face = font(29., 600);
        let wide = g.wide(&home.note, face) + 96.;
        let to = rect(960. - wide / 2., 60. - 40. * (1. - there), wide, 76.);
        g.look();
        g.glass(to, Glass { alpha: there, menu: true, ..Default::default() });
        g.text(&home.note, 960., to.cy(), face.center().color(white(there)));
    }
}

fn wallpaper(home: &mut Home, g: &mut Gfx, below: f32) {
    let which = home.kept.wallpaper % LANDS.len();
    let changed = home.land.as_ref().is_none_or(|(old, _)| *old != which);
    let due = home.kept.moving && home.shown && g.now - home.land_drawn > 0.075;
    if changed || due {
        // (A drifting one is drawn smaller: nobody sees it, and it's a quarter of the work.)
        let (w, h) = if home.kept.moving { (1280, 720) } else { (g.size.0.min(1920), g.size.1.min(1080)) };
        let tex = g.landscape(w, h, &LANDS[which].1, if home.kept.moving { g.now as f32 } else { 0. });
        home.land = Some((which, tex));
        home.land_drawn = g.now;
        if changed {
            g.put("land", 0, 0.);
        }
    }
    let there = g.glide("land", 0, 1., 1.6);
    if let Some((_, tex)) = &home.land {
        let to = rect(0., 0., W, H).times(1. + 0.05 * below).moved(0., -26. * below);
        let shade = 1. - 0.34 * below;
        g.land(tex, to, Look { tint: [shade, shade, shade, there], ..Default::default() });
    }
    g.gradient(rect(0., 560., W, 520.), 0., black(0.), black(0.30), (0., 1.));
    if below > 0. {
        g.rect(rect(0., 0., W, H), 0., black(0.20 * below));
    }
}

fn lean(g: &mut Gfx, which: usize, on: bool, from: Lean) -> (f32, f32) {
    if on && from.new {
        g.put("lean x", which, -from.x * 0.62);
        g.put("lean y", which, -from.y * 0.5);
    }
    (g.spring("lean x", which, 0., 1.5, 0.52), g.spring("lean y", which, 0., 1.5, 0.52))
}

/// One app. Returns where it is now, lifted.
fn icon(home: &mut Home, g: &mut Gfx, id: &str, which: usize, to: Rect, on: bool, size: &Sizes, low: f32) -> Rect {
    let carried = on && home.carried;
    let lift = g.spring("lift", which, if on { 1. } else { 0. }, 2.6, 0.68);
    let press = g.glide("press", 0, 0., 5.) * if on { 1. } else { 0. };
    let mut tilt = lean(g, which, on, home.lean);
    let k = 1. + (0.15 + if carried { 0.05 } else { 0. }) * lift - 0.06 * press;
    let mut to = to;
    if home.carried {
        // They tremble while one is moved.
        g.moving = true;
        let t = g.now as f32 * 11. + (which % 97) as f32;
        to = to.moved(t.sin() * 1.6, (t * 1.3).cos() * 1.6);
        tilt.0 += (t * 0.9).sin() * 0.05;
    }
    let now = to.times(k).moved(0., -6. * lift);
    if lift > 0.01 {
        g.shadow(now.moved(0., 24. * lift), size.radius * k, 72., 0.52 * lift);
    }
    let radius = size.radius * k;
    if id == SETTINGS {
        g.gradient(now, radius, [0.62, 0.63, 0.66, 1.], [0.34, 0.35, 0.38, 1.], (0., 1.));
        g.sign("cog", now.cx(), now.cy(), now.h * 0.64, white(0.96));
        g.gradient(rect(now.x, now.y, now.w, now.h * 0.6), radius, white(0.20 * lift), white(0.), (0., 1.));
    } else {
        match pic(home, g, &format!("app:{id}"), id) {
            Some((tex, there)) => {
                if there < 1. {
                    g.tilted_rect(now, radius, [0.2, 0.2, 0.23, 1. - there * 0.9], tilt);
                }
                g.picture(&tex, now, Look { radius, tint: white(there), tilt, shine: 0.25 + 0.75 * lift.max(0.), part: Gfx::cover(&tex, to), ..Default::default() });
            }
            None => {
                g.tilted_rect(now, radius, [0.24, 0.24, 0.27, 1.], tilt);
                g.text_at(home.name(id), now.cx(), now.cy(), font(27., 700).center().within(to.w - 30., 2), k, tilt, (now.cx(), now.cy()));
            }
        }
    }
    let named = g.glide("named", which, if on && !carried { 1. } else { 0. }, 2.8);
    if named > 0.01 {
        g.text(home.name(id), to.cx(), to.y + to.h + 35. + low + 6. * named, font(26., 600).center().within(to.w + 70., 1).color(white(named)));
    }
    now
}

/// What the app in the dock has to show, above it.
fn shelf(home: &mut Home, g: &mut Gfx, scroll: f32, there: f32) {
    let tips: Vec<_> = home.shelf().into_iter().cloned().collect();
    let whose = tips.first().map(|tip| tip.app.clone()).unwrap_or_default();
    let shown = g.glide("shelf", hash(&whose), if tips.is_empty() { 0. } else { 1. }, 2.) * there;
    if tips.is_empty() || shown < 0.01 {
        return;
    }
    let (w, h, gap) = (440., 248., 40.);
    let y = 440. - scroll * 0.9 + 30. * (1. - shown);
    let at = if let At::Shelf(at) = home.at { Some(at) } else { None };
    g.gradient(rect(0., 260., W, 540.), 0., black(0.), black(0.34 * shown), (0., 1.));
    g.text(home.name(&whose), SIDE, y - 42., font(33., 700).color(white(shown)));
    let most = (tips.len() as f32 * (w + gap) - gap - (W - 2. * SIDE)).max(0.);
    let slide = g.glide("shelf slide", hash(&whose), (at.unwrap_or(0).saturating_sub(1) as f32 * (w + gap)).min(most), 2.);
    let chosen = at.unwrap_or(0);
    for i in (0..tips.len()).filter(|i| *i != chosen).chain(Some(chosen).filter(|i| *i < tips.len())) {
        let tip = &tips[i];
        let to = rect(SIDE + i as f32 * (w + gap) - slide, y, w, h);
        if to.x > W + 60. || to.x + w < -60. {
            continue;
        }
        let on = at == Some(i);
        let which = hash(&tip.link) ^ i;
        let lift = g.spring("lift", which, if on { 1. } else { 0. }, 2.6, 0.7);
        let tilt = lean(g, which, on, home.lean);
        let k = 1. + 0.09 * lift;
        let now = to.times(k);
        if lift > 0.01 {
            g.shadow(now.moved(0., 24. * lift), 22. * k, 70., 0.5 * lift);
        }
        match pic(home, g, &format!("tip:{}", tip.picture), &tip.picture) {
            Some((tex, in_)) => g.picture(&tex, now, Look { radius: 22. * k, tint: white(shown * in_), tilt, shine: lift.max(0.), dim: if tip.progress > 0. { 0.6 } else { 0.35 * lift.clamp(0., 1.) }, part: Gfx::cover(&tex, to), ..Default::default() }),
            None => g.tilted_rect(now, 22. * k, [0.2, 0.2, 0.23, shown * 0.9], tilt),
        }
        if tip.progress > 0. {
            let bar = rect(now.x + 20. * k, now.y + now.h - 26. * k, now.w - 40. * k, 7. * k);
            g.tilted_rect(bar, 4., white(0.34 * shown), tilt);
            g.tilted_rect(rect(bar.x, bar.y, bar.w * tip.progress, bar.h), 4., white(shown), tilt);
        }
        let ink = white(shown * lerp(0.8, 1., lift.clamp(0., 1.)));
        g.text(&tip.title, to.x, to.y + h + 32. + 12. * lift.max(0.), font(25., 600).within(w, 1).color(ink));
    }
}

/// In the corner: the network and the time. A piece of glass once the remote is there.
fn status(home: &Home, g: &mut Gfx, scroll: f32, busy: f32) {
    let there = (1. - scroll / 200.).clamp(0., 1.) * (1. - busy);
    if there < 0.01 || home.time.is_empty() {
        return;
    }
    let on = home.at == At::Status && home.over == Over::None;
    let lit = g.spring("status", 0, if on { 1. } else { 0. }, 3., 0.75);
    let face = font(31., 600);
    let wide = g.wide(&home.time, face);
    let to = rect(W - 60. - wide - 112., 44. - scroll, wide + 112., 68.);
    let now = to.times(1. + 0.07 * lit);
    g.glass(now, Glass { cover: white(0.93 * lit.clamp(0., 1.)), alpha: there, ..Default::default() });
    let ink = fade(mix(WHITE, INK, lit.clamp(0., 1.)), there);
    g.sign(match home.net.as_str() { "cable" => "cable", "none" => "offline", _ => "wifi" }, now.x + 46., now.cy(), 34., ink);
    g.text(&home.time, now.x + now.w - 34., now.cy(), face.right().color(ink));
}

/// A list of glass that grows out of what it belongs to.
fn menu(home: &Home, g: &mut Gfx, at: usize, from: Rect) {
    let open = g.spring("menu", 0, 1., 2.8, 0.76);
    let is_settings = matches!(home.at, At::App(place) if home.app(place).is_some_and(|id| id == SETTINGS));
    let many = if is_settings { 4 } else { MENU.len() };
    let (w, row) = (430., 74.);
    let h = many as f32 * row + 32.;
    let right = from.x + from.w + 30. + w < W - 40.;
    let x = if right { from.x + from.w + 30. } else { from.x - 30. - w };
    let y = (from.cy() - h / 2.).clamp(40., H - 40. - h);
    g.rect(rect(0., 0., W, H), 0., black(0.22 * open.clamp(0., 1.)));
    g.look();
    let k = lerp(0.6, 1., open);
    let to = rect(if right { x } else { x + w * (1. - k) }, lerp(from.cy(), y, open), w * k, h * k);
    g.glass(to, Glass { menu: true, radius: 40., alpha: open.clamp(0., 1.), ..Default::default() });
    let there = ((open - 0.45) / 0.55).clamp(0., 1.);
    let mark = g.spring("menu at", 0, at as f32 * row, 3.6, 0.88) + to.y + 16.;
    g.rect(rect(to.x + 14., mark + 3., to.w - 28., row - 6.), 26., white(0.95 * there));
    for (i, (name, sign)) in MENU.iter().take(many).enumerate() {
        let y = to.y + 16. + (i as f32 + 0.5) * row;
        let near = (1. - (y - row / 2. - mark).abs() / 50.).clamp(0., 1.);
        let ink = if i == 5 { mix([1., 0.42, 0.40, 1.], [0.80, 0.10, 0.10, 1.], near) } else { mix(WHITE, INK, near) };
        let name = if i == 2 { if home.in_dock() { "Remove from Dock" } else { "Add to Dock" } } else { name };
        g.text(name, to.x + 42., y, font(30., 600).color(fade(ink, there)));
        g.sign(sign, to.x + to.w - 54., y, 34., fade(ink, there));
    }
}

fn control(home: &Home, g: &mut Gfx, at: usize) {
    let open = g.spring("control", 0, 1., 2.4, 0.8);
    let whole = rect(W - 60. - 700., 44., 700., 800.);
    let k = lerp(0.55, 1., open);
    let to = rect(whole.x + whole.w * (1. - k), whole.y, whole.w * k, whole.h * k);
    g.look();
    g.glass(to, Glass { menu: true, radius: 60., alpha: open.clamp(0., 1.), ..Default::default() });
    let there = ((open - 0.45) / 0.55).clamp(0., 1.);
    if there < 0.01 {
        return;
    }
    g.text(&home.time, to.x + 48., to.y + 84., font(82., 700).color(white(there)));
    g.text(&home.date, to.x + 50., to.y + 150., font(29., 600).color(white(0.72 * there)));
    let kind = match home.net.as_str() { "cable" => "Wired", "none" => "Offline", "wifi" => "Wi-Fi", _ => "" };
    let (w, h, gap) = (290., 122., 24.);
    for (i, (name, sign, what)) in CONTROL.iter().enumerate() {
        let on = i == at;
        let lit = g.spring("tile", i, if on { 1. } else { 0. }, 3.2, 0.72);
        let press = g.glide("press", 0, 0., 5.) * if on { 1. } else { 0. };
        let tile = rect(to.x + 48. + (i % 2) as f32 * (w + gap), to.y + 204. + (i / 2) as f32 * (h + gap), w, h).times(1. + 0.05 * lit - 0.04 * press);
        if lit > 0.02 {
            g.shadow(tile.moved(0., 10. * lit), 40., 40., 0.28 * lit * there);
        }
        let near = lit.clamp(0., 1.);
        g.rect(tile, 40., mix(white(0.13 * there), white(0.95 * there), near));
        let ink = fade(mix(WHITE, INK, near), there);
        let round = rect(tile.x + 22., tile.cy() - 33., 66., 66.);
        g.rect(round, 33., mix(white(0.16 * there), [0.06, 0.06, 0.07, 0.10 * there], near));
        let sign = if *what == "network" && home.net == "cable" { "cable" } else { sign };
        g.sign(sign, round.cx(), round.cy(), 36., ink);
        let sub = match *what {
            "network" => kind,
            _ => "",
        };
        let face = font(27., 700).within(w - 118., 2).color(ink);
        let y = if sub.is_empty() { tile.cy() - (g.lines(name, face) as f32 - 1.) * 16.7 } else { tile.cy() - 15. };
        g.text(name, round.x + 82., y, face);
        g.text(sub, round.x + 82., tile.cy() + 19., font(22., 500).color(fade(ink, 0.62)));
    }
}

/// Large cards side by side, the newest first.
fn switcher(home: &mut Home, g: &mut Gfx, at: usize, there: f32) {
    let slide = g.spring("switch", 0, at as f32, 2.2, 0.86);
    let (w, h) = (1000., 562.);
    let recent = home.kept.recent.clone();
    let mut order: Vec<usize> = (0..recent.len()).collect();
    order.sort_by(|a, b| (*b as f32 - slide).abs().total_cmp(&(*a as f32 - slide).abs()));
    for i in order {
        let off = i as f32 - slide;
        if off.abs() > 2.6 {
            continue;
        }
        let near = (1. - off.abs()).clamp(0., 1.);
        let k = 0.80 + 0.20 * near;
        let id = &recent[i];
        let to = rect(W / 2. - w / 2. + off * 900., 268. + 60. * (1. - there), w, h).times(k);
        let tilt = (-off.clamp(-1., 1.) * 0.16, 0.);
        g.shadow(to.moved(0., 30.), 40., 90., 0.5 * there);
        let shade = 0.62 + 0.38 * near;
        let look = Look { radius: 38. * k, tint: [shade, shade, shade, there], tilt, shine: near * 0.6, ..Default::default() };
        if let Some((tex, _)) = pic(home, g, &format!("screen:{id}"), &format!("screen:{id}")) {
            g.picture(&tex, to, Look { part: Gfx::cover(&tex, to), ..look });
        } else if let Some((tex, _)) = pic(home, g, &format!("app:{id}"), id) {
            // No picture of it: its icon, large and out of focus, and the icon itself.
            g.picture(&tex, to, Look { part: Gfx::cover(&tex, to), soft: 5.5, tint: [shade * 0.75, shade * 0.75, shade * 0.75, there], ..look });
            let small = rect(to.cx() - 150. * k, to.cy() - 90. * k, 300. * k, 180. * k);
            g.picture(&tex, small, Look { radius: 40. * k, tint: white(there), tilt, shine: 0.4, part: Gfx::cover(&tex, small), ..Default::default() });
        } else {
            g.tilted_rect(to, 38. * k, [0.2, 0.2, 0.23, there], tilt);
        }
        if near > 0.3 {
            let ink = white((near - 0.3) / 0.7 * there);
            g.text(home.name(id), W / 2. + off * 900., 206., font(36., 700).center().color(ink));
        }
    }
    g.sign("up", W / 2. - 122., 906., 30., white(0.7 * there));
    g.text("Up closes the app", W / 2. + 18., 906., font(27., 500).center().color(white(0.7 * there)));
}

fn settings(home: &Home, g: &mut Gfx, at: usize, there: f32) {
    g.look();
    let whole = rect(210., 90., 1500., 900.);
    g.glass(whole.times(0.94 + 0.06 * there), Glass { menu: true, radius: 64., alpha: there, ..Default::default() });
    if there < 0.3 {
        return;
    }
    let there = (there - 0.3) / 0.7;
    g.text("Home Screen", whole.x + 370., whole.y + 330., font(52., 700).center().color(white(there)));
    g.sign("grid", whole.x + 370., whole.y + 210., 130., white(0.92 * there));
    let all = home.settings();
    g.text(all[at.min(all.len() - 1)].2, whole.x + 370., whole.y + 420., font(27., 500).center().within(540., 4).color(white(0.70 * there)));
    g.text(concat!("Home ", env!("CARGO_PKG_VERSION")), whole.x + 370., whole.y + 830., font(22., 500).center().color(white(0.4 * there)));
    let top = whole.cy() - all.len() as f32 * 51.;
    for (i, (name, value, _)) in all.iter().enumerate() {
        let lit = g.spring("setting", i, if i == at { 1. } else { 0. }, 3.2, 0.8);
        let to = rect(whole.x + 730., top + i as f32 * 102., 700., 86.).times(1. + 0.025 * lit);
        g.rect(to, 26., mix(white(0.12 * there), white(0.96 * there), lit.clamp(0., 1.)));
        let ink = fade(mix(WHITE, INK, lit.clamp(0., 1.)), there);
        g.text(name, to.x + 34., to.cy(), font(30., 600).color(ink));
        g.text(value, to.x + to.w - 34., to.cy(), font(30., 500).right().color(fade(ink, 0.6)));
    }
}

/// The started app's picture grows over the screen until the app is there.
fn launch(home: &mut Home, g: &mut Gfx, from: Rect) {
    let going = g.glide("launch", 0, if home.starting.is_some() { 1. } else { 0. }, 2.1);
    let Some(id) = home.starting.clone() else {
        g.put("launch", 0, 0.);
        return;
    };
    if from.w < 1. {
        return;
    }
    let k = going * going * (3. - 2. * going);
    let to = rect(lerp(from.x, 0., k), lerp(from.y, 0., k), lerp(from.w, W, k), lerp(from.h, H, k));
    let radius = lerp(38., 0., k);
    if let Some((tex, _)) = pic(home, g, &format!("app:{id}"), &id) {
        g.picture(&tex, to, Look { radius, soft: 5. * k, tint: [1. - 0.5 * k, 1. - 0.5 * k, 1. - 0.5 * k, 1.], part: Gfx::cover(&tex, to), ..Default::default() });
        let small = rect(lerp(from.x, W / 2. - 190., k), lerp(from.y, H / 2. - 114., k), lerp(from.w, 380., k), lerp(from.h, 228., k));
        g.picture(&tex, small, Look { radius: lerp(38., 48., k), part: Gfx::cover(&tex, small), ..Default::default() });
    } else {
        g.rect(to, radius, [0.12, 0.12, 0.14, 1.]);
    }
}
