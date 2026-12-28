//! A controller, for the sofa. The stick goes from one thing to the next, as on an Apple TV: what
//! can be clicked is read from the window itself, and the pointer is put on it, so every page works
//! without knowing about it.

use std::{cell::RefCell, time::{Duration, Instant}};

use i_slint_core::{
    api::LogicalPosition,
    item_tree::{ItemRc, ItemWeak},
    items::{BasicBorderRectangle, BorderRectangle, Clip, Flickable, PointerEventButton, TextInput, TouchArea},
    lengths::{LogicalPoint, LogicalRect, LogicalSize, LogicalVector},
    window::{PopupWindowLocation, WindowInner},
};
use slint::{ComponentHandle, Timer, TimerMode, platform::WindowEvent, winit_030::{EventResult, WinitWindowAccessor, winit}};

use crate::{MainWindow, Pad, shortcuts::{self, HotkeyAction}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Go(Way),
    Choose(bool),
    Back,
    More,
    Full,
    Page(i32),
    Guide,
    /// The right stick, as far as it's pushed: to the right and up.
    Turn(f32, f32),
}

const TABS: [i32; 8] = [0, 1, 12, 5, 2, 7, 13, 3];
const TICK: Duration = Duration::from_millis(16);
/// How long a page glides at most.
const SETTLED: Duration = Duration::from_millis(560);

/// Something that can be clicked.
#[derive(Clone)]
struct Target {
    item: ItemWeak,
    rect: LogicalRect,
    /// The part of it that is in the window now.
    seen: LogicalRect,
    /// What scrolls it, from the inside out.
    views: Vec<LogicalRect>,
    /// Its place in the drawing order, and that of the last thing inside it.
    order: usize,
    last: usize,
    clickable: bool,
    named: bool,
    /// How far the list it's in is from the window's corner.
    moved: LogicalVector,
}

#[derive(Default)]
struct State {
    focus: Option<ItemWeak>,
    at: Option<LogicalRect>,
    moved: LogicalVector,
    since: Option<Instant>,
    follow: Timer,
    /// In the player: the stick goes along its buttons, not through the film.
    buttons: bool,
    mouse: Option<winit::dpi::PhysicalPosition<f64>>,
    turned: Option<Instant>,
    /// The page it was last on, and where it was on the others.
    page: i32,
    pressed: Option<LogicalPosition>,
    left: std::collections::HashMap<i32, LogicalRect>,
    /// A page that has just come in may not be all there yet.
    again: Timer,
}

thread_local! { static STATE: RefCell<State> = RefCell::default(); }

fn inflate(rect: LogicalRect) -> LogicalRect {
    rect.inflate(rect.size.width, rect.size.height)
}

fn meet(a: &LogicalRect, b: &LogicalRect) -> LogicalRect {
    a.intersection(b).unwrap_or_default()
}

fn on_window(item: &ItemRc, moved: LogicalVector) -> LogicalRect {
    // (It takes places as its parent sees them.)
    let own = item.geometry();
    let (a, b) = (item.map_to_window(own.min()), item.map_to_window(own.max()));
    LogicalRect::new(a + moved, LogicalSize::new(b.x - a.x, b.y - a.y))
}

/// Whether it, or what it fills, says what it is.
fn named(item: &ItemRc) -> bool {
    let mut one = Some(item.clone());
    for _ in 0..3 {
        let Some(item) = one else { break };
        if item.accessible_role() != i_slint_core::items::AccessibleRole::None {
            return true;
        }
        one = item.parent_item(i_slint_core::item_tree::ParentItemTraversalMode::StopAtPopups);
    }
    false
}

struct Walk {
    order: usize,
    moved: LogicalVector,
    found: Vec<Target>,
}

impl Walk {
    fn go(&mut self, item: &ItemRc, clip: LogicalRect, reach: LogicalRect, views: &[LogicalRect]) {
        self.order += 1;
        let order = self.order;
        let (mut clip, mut reach) = (clip, reach);
        let mut inner = views.to_vec();
        let clips = item.borrow().as_ref().clips_children();
        if clips {
            let rect = on_window(item, self.moved);
            if item.downcast::<Flickable>().is_some() {
                reach = meet(&inflate(rect), &reach);
                clip = meet(&rect, &clip);
                inner.insert(0, clip);
            } else {
                reach = meet(&rect, &reach);
                clip = meet(&rect, &clip);
            }
            if reach.is_empty() {
                return;
            }
        }
        let touch = item.downcast::<TouchArea>();
        let text = item.downcast::<TextInput>().is_some();
        let mine = (touch.is_some() || text).then(|| {
            let rect = on_window(item, self.moved);
            let enabled = touch.as_ref().is_none_or(|area| area.as_pin_ref().enabled());
            self.found.push(Target {
                item: item.downgrade(),
                rect,
                seen: meet(&rect, &clip),
                views: inner.clone(),
                order,
                last: order,
                named: named(item),
                moved: self.moved,
                clickable: enabled && !text && !meet(&rect, &reach).is_empty(),
            });
            self.found.len() - 1
        });
        let mut child = item.first_child();
        while let Some(next) = child {
            self.go(&next, clip, reach, &inner);
            child = next.next_sibling();
        }
        if let Some(mine) = mine {
            self.found[mine].last = self.order;
        }
    }
}

/// How wide the sidebar is, if it's there.
fn sidebar(ui: &MainWindow) -> f32 {
    let there = ui.get_show_main_shell() && !ui.get_effective_show_details() && !ui.get_show_player() && !ui.get_show_stremio_picker();
    if there { ui.global::<Pad>().get_side() } else { 0.0 }
}

/// Everything there is to go to, and what covers what.
fn targets(ui: &MainWindow) -> Vec<Target> {
    let window = WindowInner::from_pub(ui.window());
    let size = ui.window().size().to_logical(ui.window().scale_factor());
    let whole = LogicalRect::from_size(LogicalSize::new(size.width, size.height));
    let popup = window.active_popups().last().map(|popup| {
        let moved = match &popup.location {
            PopupWindowLocation::ChildWindow(point) => point.to_vector(),
            PopupWindowLocation::TopLevel(_) => LogicalVector::default(),
        };
        (popup.component.clone(), moved)
    });
    let Some((tree, moved)) = popup.or_else(|| Some((window.try_component()?, LogicalVector::default()))) else {
        return Vec::new();
    };
    let mut walk = Walk { order: 0, moved, found: Vec::new() };
    walk.go(&ItemRc::new_root(tree), whole, whole, &[]);
    let player = ui.get_show_player();
    let side = sidebar(ui);
    let mut found = walk.found;
    let spots: Vec<bool> = found
        .iter()
        .map(|target| {
            // (The shades behind sheets, the band that moves the window, the film itself.)
            let (w, h) = (target.rect.size.width, target.rect.size.height);
            let huge = w > whole.size.width * if player { 0.4 } else { 0.72 } && (player || h > whole.size.height * 0.3 || h < 70.0 && target.rect.min_y() <= 0.0)
                || h > whole.size.height * 0.8;
            // (Something that wide without a name is a part of the page, not a button.)
            let unnamed = w > whole.size.width * 0.6 && !target.named;
            target.clickable && !huge && !unnamed && w >= 16.0 && h >= 16.0 && (target.seen.is_empty() || spot(&found, target, 0.0).is_some() || !target.views.is_empty() && target.rect.min_x() < side && spot(&found, target, side).is_some())
        })
        .collect();
    let mut spots = spots.into_iter();
    found.retain(|_| spots.next().unwrap_or(false));
    // (What holds several others is only their ground.)
    let menu = matches!(page(ui), OVER | -5 | -7);
    let many = if menu { 1 } else { 3 };
    let grounds: Vec<bool> = found
        .iter()
        .map(|target| !target.named && found.iter().filter(|other| other.order > target.order && target.rect.contains_rect(&other.rect)).take(many).count() == many)
        .collect();
    if menu && let Some(ground) = found.iter().zip(&grounds).filter(|(_, ground)| **ground).map(|(target, _)| target.order).max() {
        // Only what's on the menu.
        found.retain(|target| target.order > ground);
        return found;
    }
    let mut grounds = grounds.into_iter();
    found.retain(|_| !grounds.next().unwrap_or(false));
    found
}

/// Where a click on it reaches it, and not something over it.
/// (Without what is in a sidebar this wide: rows go on under it, and come out again.)
fn spot(all: &[Target], target: &Target, sidebar: f32) -> Option<LogicalPoint> {
    let seen = target.seen;
    // (In the middle of a large card is its own play button.)
    let first = if target.rect.size.height > 100.0 { (0.5, 0.8) } else { (0.5, 0.5) };
    [first, (0.5, 0.5), (0.3, 0.5), (0.7, 0.5), (0.5, 0.25), (0.5, 0.8)]
        .into_iter()
        .map(|(x, y)| LogicalPoint::new(seen.min_x() + seen.size.width * x, seen.min_y() + seen.size.height * y))
        .find(|point| !all.iter().any(|other| other.order > target.last && other.rect.max_x() > sidebar + 1.0 && other.seen.contains(*point)))
}

/// How far apart two stretches are, nought if they overlap.
fn gap(a: (f32, f32), b: (f32, f32)) -> f32 {
    (b.0 - a.1).max(a.0 - b.1).max(0.0)
}

/// The next thing that way. (A lower number is nearer; none if it isn't that way.)
fn distance(from: &LogicalRect, to: &LogicalRect, way: Way, loose: bool) -> Option<f32> {
    let (fx, fy) = ((from.min_x(), from.max_x()), (from.min_y(), from.max_y()));
    let (tx, ty) = ((to.min_x(), to.max_x()), (to.min_y(), to.max_y()));
    let (ahead, aside, shift) = match way {
        Way::Right => (tx.0 - fx.1, gap(fy, ty), to.center().y - from.center().y),
        Way::Left => (fx.0 - tx.1, gap(fy, ty), to.center().y - from.center().y),
        Way::Down => (ty.0 - fy.1, gap(fx, tx), to.min_x() - from.min_x()),
        Way::Up => (fy.0 - ty.1, gap(fx, tx), to.min_x() - from.min_x()),
    };
    // (Things may overlap a little.)
    let along = match way {
        Way::Left | Way::Right => from.size.width.min(to.size.width),
        Way::Up | Way::Down => from.size.height.min(to.size.height),
    };
    if ahead < -along * 0.4 {
        return None;
    }
    let sideways = matches!(way, Way::Left | Way::Right);
    if sideways && aside > 0.0 && !loose {
        return None;
    }
    Some(ahead.max(0.0) + aside * if sideways { 6.0 } else { 1.2 } + shift.abs().min(400.0) * 0.15)
}

/// (`side`: how wide the sidebar is, or nought.)
fn pick<'a>(all: &'a [Target], from: &LogicalRect, way: Way, side: f32) -> Option<&'a Target> {
    // Up and down stay in the sidebar, or in the page.
    let aside = |rect: &LogicalRect| rect.max_x() <= side + 1.0;
    let best = |loose: bool| {
        all.iter()
            .filter(|target| target.rect != *from)
            .filter(|target| matches!(way, Way::Left | Way::Right) || aside(&target.rect) == aside(from))
            .filter_map(|target| Some((distance(from, &target.rect, way, loose)?, target)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, target)| target)
    };
    // To and from the sidebar, the heights needn't match.
    let loose = side > 0.0 && way == Way::Left || aside(from);
    // What is in a wide row, past its middle: its own buttons.
    let within = || {
        let inside = |target: &&Target| from.contains_rect(&target.rect) && target.rect != *from && from.size.width > from.size.height * 4.0;
        (way == Way::Right).then(|| all.iter().filter(inside).min_by(|a, b| a.rect.min_x().total_cmp(&b.rect.min_x()))).flatten()
    };
    // And back to the row itself.
    let around = || {
        let around = |target: &&Target| target.rect.contains_rect(from) && target.rect != *from;
        (way == Way::Left).then(|| all.iter().find(around)).flatten()
    };
    within().or_else(|| best(false)).or_else(around).or_else(|| loose.then(|| best(true)).flatten())
}

/// How far its page has to move for it to be in sight, for each thing that scrolls it.
fn needed(target: &Target, window: LogicalSize, sidebar: f32) -> Vec<(LogicalPoint, f32, f32)> {
    let mut rect = target.rect;
    let mut moves = Vec::new();
    for view in &target.views {
        if view.is_empty() {
            continue;
        }
        // (Rows go on under the sidebar.)
        let covered = (sidebar - view.min_x()).clamp(0.0, view.size.width * 0.5);
        let view = &LogicalRect::new(LogicalPoint::new(view.min_x() + covered, view.min_y()), LogicalSize::new(view.size.width - covered, view.size.height));
        let page = view.size.height > window.height * 0.5;
        let (above, below) = if page { (110.0f32.min(view.size.height * 0.2), 44.0) } else { (0.0, 0.0) };
        let side = if view.size.width > window.width * 0.4 { 36.0 } else { 0.0 };
        let fit = |low: f32, high: f32, from: f32, to: f32, before: f32, after: f32| {
            if high - low + before + after >= to - from {
                // (Taller than the page: its beginning.)
                if low < from || low > to - (to - from) * 0.5 { from + before - low } else { 0.0 }
            } else if low < from + before {
                from + before - low
            } else if high > to - after {
                to - after - high
            } else {
                0.0
            }
        };
        let dx = if rect.min_x() < view.min_x() || rect.max_x() > view.max_x() {
            fit(rect.min_x(), rect.max_x(), view.min_x(), view.max_x(), side, side)
        } else {
            0.0
        };
        let dy = if page || rect.min_y() < view.min_y() || rect.max_y() > view.max_y() {
            fit(rect.min_y(), rect.max_y(), view.min_y(), view.max_y(), above, below)
        } else {
            0.0
        };
        if dx.abs() > 1.0 || dy.abs() > 1.0 {
            moves.push((view.center(), dx, dy));
            rect = rect.translate(LogicalVector::new(dx, dy));
        }
    }
    moves
}

fn position(point: LogicalPoint) -> LogicalPosition {
    LogicalPosition::new(point.x, point.y)
}

fn send(ui: &MainWindow, event: WindowEvent) {
    let _ = ui.window().try_dispatch_event(event);
}

/// How round it is, from what is drawn under it, and where that is.
fn shape(item: &ItemRc, rect: LogicalRect, moved: LogicalVector) -> (LogicalRect, f32) {
    let radius = |item: &ItemRc| {
        // (One that can't be seen has no shape.)
        item.downcast::<BasicBorderRectangle>()
            .filter(|drawn| !drawn.as_pin_ref().background().is_transparent())
            .map(|drawn| drawn.as_pin_ref().border_radius().get())
            .or_else(|| {
                item.downcast::<BorderRectangle>()
                    .filter(|drawn| !drawn.as_pin_ref().background().is_transparent())
                    .map(|drawn| drawn.as_pin_ref().border_radius().get())
            })
            .or_else(|| item.downcast::<Clip>().map(|drawn| drawn.as_pin_ref().border_top_left_radius().get()))
    };
    let mut above = item.parent_item(i_slint_core::item_tree::ParentItemTraversalMode::StopAtPopups);
    for _ in 0..4 {
        let Some(parent) = above else { break };
        let around = on_window(&parent, moved);
        if around.size.width > rect.size.width + 24.0 || around.size.height > rect.size.height + 24.0 {
            break;
        }
        if let Some(radius) = radius(&parent).filter(|radius| *radius > 0.0) {
            return (around, radius.min(around.size.height / 2.0));
        }
        above = parent.parent_item(i_slint_core::item_tree::ParentItemTraversalMode::StopAtPopups);
    }
    // Its picture, if it has one with its name under it.
    fn inside(item: &ItemRc, rect: &LogicalRect, moved: LogicalVector, deep: u8, best: &mut Option<(LogicalRect, f32)>, radius: &impl Fn(&ItemRc) -> Option<f32>) {
        if let Some(round) = radius(item).filter(|round| *round > 0.0) {
            let drawn = on_window(item, moved);
            let fits = drawn.size.width > rect.size.width * 0.55 && drawn.size.height > rect.size.height * 0.4 && drawn.size.width < rect.size.width + 24.0 && drawn.size.height < rect.size.height + 24.0;
            if fits && best.is_none_or(|(last, _)| drawn.area() > last.area() + 1.0) {
                *best = Some((drawn, round.min(drawn.size.height / 2.0)));
            }
        }
        if deep == 0 {
            return;
        }
        let mut child = item.first_child();
        while let Some(next) = child {
            inside(&next, rect, moved, deep - 1, best, radius);
            child = next.next_sibling();
        }
    }
    let mut best = None;
    // (From the outermost of what is as large as it.)
    let mut outer = item.clone();
    while let Some(parent) = outer.parent_item(i_slint_core::item_tree::ParentItemTraversalMode::StopAtPopups) {
        let around = on_window(&parent, moved);
        if around.size.width > rect.size.width + 24.0 || around.size.height > rect.size.height + 24.0 {
            break;
        }
        outer = parent;
    }
    inside(&outer, &rect, moved, 9, &mut best, &radius);
    best.unwrap_or((rect, 8.0f32.min(rect.size.height / 2.0)))
}

/// Puts the ring around it, and the pointer on it.
fn put(ui: &MainWindow, target: &Target, all: &[Target]) {
    let Some(item) = target.item.upgrade() else { return };
    let (rect, round) = shape(&item, target.rect, target.moved);
    let pad = ui.global::<Pad>();
    pad.set_ring_x(rect.min_x());
    pad.set_ring_y(rect.min_y());
    pad.set_ring_width(rect.size.width);
    pad.set_ring_height(rect.size.height);
    pad.set_round(round);
    pad.set_ring(!target.seen.is_empty());
    if let Some(point) = spot(all, target, 0.0) {
        send(ui, WindowEvent::PointerMoved { position: position(point) });
    }
}

fn begin(ui: &MainWindow) {
    let pad = ui.global::<Pad>();
    if !pad.get_on() {
        pad.set_on(true);
        ui.invoke_hover_preview_close();
    }
    let _ = ui.window().with_winit_window(|window| window.set_cursor_visible(false));
}

/// The mouse was moved: it's the mouse's again.
fn end(ui: &MainWindow) {
    let pad = ui.global::<Pad>();
    if pad.get_on() {
        pad.set_on(false);
        pad.set_ring(false);
        let _ = ui.window().with_winit_window(|window| window.set_cursor_visible(true));
    }
    STATE.with_borrow_mut(|state| {
        state.focus = None;
        state.at = None;
        state.follow.stop();
    });
}

fn whole(ui: &MainWindow) -> LogicalSize {
    let size = ui.window().size().to_logical(ui.window().scale_factor());
    LogicalSize::new(size.width, size.height)
}

/// From here on down, what lies over a page: a menu, a list or a sheet.
const OVER: i32 = -4;

/// Which page is in front: a title's own, or one of the sidebar's.
fn page(ui: &MainWindow) -> i32 {
    if !WindowInner::from_pub(ui.window()).active_popups().is_empty() {
        OVER
    } else if ui.get_menu_out() {
        OVER - 1
    } else if ui.get_sheet_open() || ui.get_gamepad_modal_open() {
        OVER - 2
    } else if ui.get_show_player() && ui.get_player_menu_open() {
        OVER - 3
    } else if ui.get_show_player() {
        -3
    } else if ui.get_show_stremio_picker() {
        -2
    } else if ui.get_effective_show_details() {
        -1
    } else {
        ui.get_active_tab()
    }
}

/// A new page begins at its start, one that was left where it was.
fn turned_page(ui: &MainWindow) -> bool {
    let now = page(ui);
    STATE.with_borrow_mut(|state| {
        if state.page == now {
            return false;
        }
        if let Some(at) = state.at.take() {
            state.left.insert(state.page, at);
        }
        state.focus = None;
        // (A title's page and the player are new each time, unless it was only a menu that went.)
        state.at = (now >= 0 || state.page <= OVER && now > OVER).then(|| state.left.get(&now).copied()).flatten();
        state.page = now;
        true
    })
}

/// Goes along with what it's on while the page glides, and looks again when that is over.
fn follow(ui: &MainWindow) {
    let weak = ui.as_weak();
    STATE.with_borrow_mut(|state| {
        state.since = Some(Instant::now());
        state.follow.start(TimerMode::Repeated, TICK, move || {
            let Some(ui) = weak.upgrade() else { return };
            let (focus, moved, over) = STATE.with_borrow(|state| (state.focus.clone(), state.moved, state.since.is_none_or(|since| since.elapsed() > SETTLED)));
            if over {
                STATE.with_borrow(|state| state.follow.stop());
                settle(&ui);
                return;
            }
            if let Some(item) = focus.and_then(|focus| focus.upgrade()) {
                let (rect, round) = shape(&item, on_window(&item, moved), moved);
                let pad = ui.global::<Pad>();
                pad.set_ring_x(rect.min_x());
                pad.set_ring_y(rect.min_y());
                pad.set_ring_width(rect.size.width);
                pad.set_ring_height(rect.size.height);
                pad.set_round(round);
            }
        });
    });
}

/// What it's on after a page has moved or changed: the same thing, or what is nearest to it.
fn settle(ui: &MainWindow) {
    if !ui.global::<Pad>().get_on() {
        return;
    }
    if ui.get_show_player() && !STATE.with_borrow(|state| state.buttons) && !ui.get_player_menu_open() {
        ui.global::<Pad>().set_ring(false);
        return;
    }
    if turned_page(ui) {
        let weak = ui.as_weak();
        STATE.with_borrow(|state| {
            state.again.start(TimerMode::SingleShot, Duration::from_millis(1100), move || {
                if let Some(ui) = weak.upgrade() {
                    STATE.with_borrow_mut(|state| {
                        state.focus = None;
                        if state.page < 0 {
                            state.at = None;
                        }
                    });
                    settle(&ui);
                }
            });
        });
    }
    let all = targets(ui);
    let (focus, at) = STATE.with_borrow(|state| (state.focus.clone(), state.at));
    let still = focus.and_then(|focus| all.iter().find(|target| target.item == focus && !target.seen.is_empty()));
    // A menu begins with its first line.
    let first = || {
        let (page, button) = STATE.with_borrow(|state| (state.page, state.left.get(&-3).copied()));
        // (The player's come up out of their buttons: from there upwards.)
        if let Some(button) = button.filter(|_| page == OVER - 3) {
            return pick(&all, &button, Way::Up, 0.0);
        }
        let menu = page <= OVER && page != OVER - 2;
        menu.then(|| all.iter().filter(|target| !target.seen.is_empty() && target.seen.size.width > 60.0).min_by_key(|target| target.order)).flatten()
    };
    let target = still.or_else(|| at.is_none().then(first).flatten()).or_else(|| nearest(&all, at.map_or_else(|| start(ui), |at| at.center())));
    let Some(target) = target else {
        ui.global::<Pad>().set_ring(false);
        return;
    };
    STATE.with_borrow_mut(|state| {
        state.focus = Some(target.item.clone());
        state.at = Some(target.rect);
        state.moved = target.moved;
    });
    put(ui, target, &all);
}

/// Where it begins on a page: past the sidebar, or among the player's buttons.
fn start(ui: &MainWindow) -> LogicalPoint {
    let size = whole(ui);
    let (x, y) = if ui.get_show_player() {
        (0.5, 0.9)
    } else if ui.get_effective_show_details() {
        (0.12, 0.5)
    } else {
        (0.32, 0.62)
    };
    LogicalPoint::new(size.width * x, size.height * y)
}

fn nearest(all: &[Target], point: LogicalPoint) -> Option<&Target> {
    let far = |target: &Target| {
        let (dx, dy) = (gap((point.x, point.x), (target.seen.min_x(), target.seen.max_x())), gap((point.y, point.y), (target.seen.min_y(), target.seen.max_y())));
        dx.hypot(dy) + (target.seen.center() - point).length() * 0.05
    };
    all.iter().filter(|target| !target.seen.is_empty()).min_by(|a, b| far(a).total_cmp(&far(b)))
}

fn go(ui: &MainWindow, way: Way) {
    if turned_page(ui) {
        return settle(ui);
    }
    let all = targets(ui);
    let size = whole(ui);
    let focus = STATE.with_borrow(|state| state.focus.clone());
    let from = focus.and_then(|focus| all.iter().find(|target| target.item == focus && !target.seen.is_empty())).map(|target| target.rect);
    let Some(from) = from else {
        // The first push only shows where it is.
        settle(ui);
        return;
    };
    let side = sidebar(ui);
    let Some(target) = pick(&all, &from, way, side) else {
        // Nothing that way yet: the page goes on, and what comes in is next.
        if let (Way::Up | Way::Down, false) = (way, ui.get_show_player() || from.max_x() <= side || matches!(page(ui), OVER | -5)) {
            let delta = size.height * if way == Way::Down { -0.45 } else { 0.45 };
            send(ui, WindowEvent::PointerScrolled { position: position(from.center()), delta_x: 0.0, delta_y: delta });
            follow(ui);
        }
        return;
    };
    STATE.with_borrow_mut(|state| {
        state.focus = Some(target.item.clone());
        state.at = Some(target.rect);
        state.moved = target.moved;
    });
    put(ui, target, &all);
    let moves = needed(target, size, side);
    for (point, dx, dy) in &moves {
        for (delta_x, delta_y) in [(*dx, 0.0), (0.0, *dy)] {
            if delta_x != 0.0 || delta_y != 0.0 {
                send(ui, WindowEvent::PointerScrolled { position: position(*point), delta_x, delta_y });
            }
        }
    }
    // (The wheel moved the pointer to where it turned.)
    if !moves.is_empty() {
        put(ui, target, &all);
    }
    follow(ui);
}

fn click(ui: &MainWindow, button: PointerEventButton, down: bool) {
    if !down {
        // (Where it was pressed, whatever is there now.)
        if let Some(position) = STATE.with_borrow_mut(|state| state.pressed.take()) {
            send(ui, WindowEvent::PointerReleased { position, button });
        }
        // What it opened may be somewhere else, or over this.
        return follow(ui);
    }
    let all = targets(ui);
    let focus = STATE.with_borrow(|state| state.focus.clone());
    let target = focus.and_then(|focus| all.iter().find(|target| target.item == focus && !target.seen.is_empty()));
    let Some(target) = target else { return settle(ui) };
    let Some(point) = spot(&all, target, 0.0) else { return };
    let position = position(point);
    STATE.with_borrow_mut(|state| state.pressed = Some(position));
    send(ui, WindowEvent::PointerMoved { position });
    send(ui, WindowEvent::PointerPressed { position, button });
}

fn back(ui: &MainWindow) {
    if !WindowInner::from_pub(ui.window()).active_popups().is_empty() {
        let text: slint::SharedString = slint::platform::Key::Escape.into();
        send(ui, WindowEvent::KeyPressed { text: text.clone() });
        send(ui, WindowEvent::KeyReleased { text });
    } else if ui.get_show_player() {
        shortcuts::invoke_action(ui, HotkeyAction::CloseOverlayOrPlayer, &mut 0);
    } else {
        ui.invoke_pad_back();
    }
    follow(ui);
}

fn turn(ui: &MainWindow, x: f32, y: f32) {
    if ui.get_show_player() {
        let action = if y.abs() > x.abs() {
            if y > 0.0 { HotkeyAction::VolumeUp } else { HotkeyAction::VolumeDown }
        } else if x > 0.0 {
            HotkeyAction::SeekForward
        } else {
            HotkeyAction::SeekBackward
        };
        let wait = if y.abs() > x.abs() { 110 } else { 320 };
        let ready = STATE.with_borrow_mut(|state| {
            let ready = state.turned.is_none_or(|turned| turned.elapsed() > Duration::from_millis(wait));
            if ready {
                state.turned = Some(Instant::now());
            }
            ready
        });
        if ready {
            shortcuts::invoke_action(ui, action, &mut 0);
        }
        return;
    }
    let size = whole(ui);
    let at = STATE.with_borrow(|state| state.at.map_or_else(|| start(ui), |at| at.center()));
    let at = LogicalPoint::new(at.x.clamp(size.width * 0.3, size.width - 1.0), at.y.clamp(1.0, size.height - 1.0));
    send(ui, WindowEvent::PointerScrolled { position: position(at), delta_x: -x * 26.0, delta_y: y * 26.0 });
    follow(ui);
}

pub fn press(ui: &MainWindow, press: Press) {
    crate::pin_timer::seen();
    begin(ui);
    STATE.with_borrow(|state| state.again.stop());
    let player = ui.get_show_player();
    // The film itself: the stick goes through it, a push up or down brings the buttons.
    if player && !ui.get_player_menu_open() {
        let buttons = STATE.with_borrow_mut(|state| {
            state.buttons &= ui.get_player_controls_visible();
            state.buttons
        });
        if !buttons {
            match press {
                Press::Go(way @ (Way::Left | Way::Right)) => {
                    let action = if way == Way::Left { HotkeyAction::SeekBackward } else { HotkeyAction::SeekForward };
                    return shortcuts::invoke_action(ui, action, &mut 0);
                }
                Press::Go(_) => {
                    STATE.with_borrow_mut(|state| {
                        state.buttons = true;
                        state.focus = None;
                        state.at = None;
                    });
                    ui.invoke_player_activity();
                    return follow(ui);
                }
                Press::Choose(true) => return ui.invoke_player_toggle_pause(),
                Press::Choose(false) => return,
                _ => {}
            }
        } else if press == Press::Back {
            STATE.with_borrow_mut(|state| state.buttons = false);
            ui.global::<Pad>().set_ring(false);
            return;
        }
    }
    if player {
        ui.invoke_player_activity();
    }
    match press {
        Press::Go(way) => go(ui, way),
        Press::Choose(down) => click(ui, PointerEventButton::Left, down),
        Press::Back => back(ui),
        Press::More if player => ui.invoke_player_toggle_pause(),
        Press::More => {
            click(ui, PointerEventButton::Right, true);
            click(ui, PointerEventButton::Right, false);
        }
        Press::Full => shortcuts::invoke_action(ui, HotkeyAction::ToggleFullscreen, &mut 0),
        Press::Page(step) if player => {
            let action = if step < 0 { HotkeyAction::SeekBackwardShort } else { HotkeyAction::SeekForwardShort };
            shortcuts::invoke_action(ui, action, &mut 0);
        }
        Press::Page(step) => {
            if ui.get_show_main_shell() && !ui.get_show_stremio_picker() && !ui.get_sheet_open() && !ui.get_effective_show_details() {
                let now = TABS.iter().position(|tab| *tab == ui.get_active_tab()).unwrap_or(0) as i32;
                ui.invoke_tab_changed(TABS[(now + step).rem_euclid(TABS.len() as i32) as usize]);
                follow(ui);
            }
        }
        Press::Guide => {
            if !player {
                ui.set_gamepad_modal_open(!ui.get_gamepad_modal_open());
                follow(ui);
            }
        }
        Press::Turn(x, y) => turn(ui, x, y),
    }
}

/// The mouse takes over as soon as it's really moved.
pub fn setup(ui: &MainWindow) {
    let weak = ui.as_weak();
    crate::window_hooks::register(ui, move |_, event| {
        if let winit::event::WindowEvent::CursorMoved { position, .. } = event {
            let moved = STATE.with_borrow_mut(|state| {
                let last = *state.mouse.get_or_insert(*position);
                let moved = (last.x - position.x).hypot(last.y - position.y) > 4.0;
                if moved {
                    state.mouse = Some(*position);
                }
                moved
            });
            if let Some(ui) = weak.upgrade().filter(|ui| ui.global::<Pad>().get_on()) {
                if moved {
                    end(&ui);
                } else {
                    return EventResult::PreventDefault;
                }
            }
        }
        EventResult::Propagate
    });
    #[cfg(all(debug_assertions, not(windows)))]
    lab(ui);
}

/// Listens to controllers, or stops.
pub fn switch(ui: &MainWindow, on: bool) {
    #[cfg(windows)]
    listen::switch(ui, on);
    #[cfg(not(windows))]
    let _ = (ui, on);
}

#[cfg(windows)]
mod listen {
    use std::{
        sync::atomic::{AtomicU32, Ordering::SeqCst},
        time::{Duration, Instant},
    };

    use gilrs::{Axis, Button, EventType, Gilrs};
    use slint::ComponentHandle;

    use super::{Press, Way};
    use crate::MainWindow;

    /// Counted up at each change: a listener that isn't the last one ends.
    static TURN: AtomicU32 = AtomicU32::new(0);
    const PUSHED: f32 = 0.55;
    const RIGHT: f32 = 0.35;

    pub fn switch(ui: &MainWindow, on: bool) {
        // (Odd: someone listens.)
        let now = TURN.load(SeqCst);
        if on == (now % 2 == 1) {
            return;
        }
        let mine = TURN.fetch_add(1, SeqCst) + 1;
        if on {
            let weak = ui.as_weak();
            let _ = std::thread::Builder::new().name("controller".into()).spawn(move || listen(&weak, mine));
        }
    }

    fn way(x: f32, y: f32) -> Option<Way> {
        if x.abs().max(y.abs()) < PUSHED {
            None
        } else if x.abs() > y.abs() {
            Some(if x > 0.0 { Way::Right } else { Way::Left })
        } else {
            Some(if y > 0.0 { Way::Up } else { Way::Down })
        }
    }

    fn listen(weak: &slint::Weak<MainWindow>, mine: u32) {
        let mut pads = match Gilrs::new() {
            Ok(pads) => pads,
            Err(error) => {
                tracing::warn!(%error, "controllers can't be listened to");
                return;
            }
        };
        tracing::info!(there = pads.gamepads().count(), "listening to controllers");
        let send = |press: Press| {
            let _ = weak.upgrade_in_event_loop(move |ui| super::press(&ui, press));
        };
        let (mut left, mut right) = ((0.0f32, 0.0f32), (0.0f32, 0.0f32));
        // The cross on it, and what is held since when.
        let mut cross: Option<Way> = None;
        let mut held: Option<(Way, Instant)> = None;
        let mut turned = Instant::now();
        while TURN.load(SeqCst) == mine {
            let busy = held.is_some() || right.0.hypot(right.1) > RIGHT;
            let event = pads.next_event_blocking(Some(Duration::from_millis(if busy { 16 } else { 500 })));
            match event.map(|event| event.event) {
                Some(EventType::ButtonPressed(button, _)) => match button {
                    Button::South => send(Press::Choose(true)),
                    Button::East => send(Press::Back),
                    Button::West => send(Press::More),
                    Button::North => send(Press::Full),
                    Button::LeftTrigger => send(Press::Page(-1)),
                    Button::RightTrigger => send(Press::Page(1)),
                    Button::Start => send(Press::Guide),
                    Button::DPadUp => cross = Some(Way::Up),
                    Button::DPadDown => cross = Some(Way::Down),
                    Button::DPadLeft => cross = Some(Way::Left),
                    Button::DPadRight => cross = Some(Way::Right),
                    _ => {}
                },
                Some(EventType::ButtonReleased(button, _)) => match button {
                    Button::South => send(Press::Choose(false)),
                    Button::DPadUp | Button::DPadDown | Button::DPadLeft | Button::DPadRight => cross = None,
                    _ => {}
                },
                Some(EventType::AxisChanged(axis, value, _)) => match axis {
                    Axis::LeftStickX => left.0 = value,
                    Axis::LeftStickY => left.1 = value,
                    Axis::RightStickX => right.0 = value,
                    Axis::RightStickY => right.1 = value,
                    _ => {}
                },
                Some(EventType::Connected) => tracing::info!("a controller is there"),
                Some(EventType::Disconnected) => {
                    (left, right, cross) = ((0.0, 0.0), (0.0, 0.0), None);
                    tracing::info!("a controller is gone");
                }
                _ => {}
            }
            let now = Instant::now();
            match (cross.or_else(|| way(left.0, left.1)), held) {
                (Some(way), Some((last, next))) if way == last => {
                    if now >= next {
                        send(Press::Go(way));
                        held = Some((way, now + Duration::from_millis(130)));
                    }
                }
                (Some(way), _) => {
                    send(Press::Go(way));
                    held = Some((way, now + Duration::from_millis(420)));
                }
                (None, _) => held = None,
            }
            if right.0.hypot(right.1) > RIGHT && now.duration_since(turned) >= Duration::from_millis(15) {
                turned = now;
                send(Press::Turn(right.0, right.1));
            }
        }
        tracing::info!("no longer listening to controllers");
    }
}

/// For trying it without one: a line in the file that STREMIO_TV_PAD names is a press.
#[cfg(all(debug_assertions, not(windows)))]
fn lab(ui: &MainWindow) {
    let Ok(file) = std::env::var("STREMIO_TV_PAD") else { return };
    let weak = ui.as_weak();
    std::thread::spawn(move || loop {
        if let Ok(words) = std::fs::read_to_string(&file) {
            let _ = std::fs::remove_file(&file);
            for word in words.split_whitespace() {
                let presses: &[Press] = match word {
                    "up" => &[Press::Go(Way::Up)],
                    "down" => &[Press::Go(Way::Down)],
                    "left" => &[Press::Go(Way::Left)],
                    "right" => &[Press::Go(Way::Right)],
                    "a" => &[Press::Choose(true), Press::Choose(false)],
                    "b" => &[Press::Back],
                    "x" => &[Press::More],
                    "y" => &[Press::Full],
                    "l" => &[Press::Page(-1)],
                    "r" => &[Press::Page(1)],
                    "start" => &[Press::Guide],
                    "turn" => &[Press::Turn(0.0, -1.0)],
                    _ => &[],
                };
                for one in presses.iter().copied() {
                    let _ = weak.upgrade_in_event_loop(move |ui| press(&ui, one));
                    std::thread::sleep(Duration::from_millis(90));
                }
                std::thread::sleep(Duration::from_millis(600));
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> LogicalRect {
        LogicalRect::new(LogicalPoint::new(x, y), LogicalSize::new(w, h))
    }

    fn target(rect: LogicalRect) -> Target {
        Target { item: ItemWeak::default(), rect, seen: rect, views: Vec::new(), order: 0, last: 0, clickable: true, named: true, moved: LogicalVector::default() }
    }

    #[test]
    fn goes_along_a_row_and_to_the_next_one() {
        let all: Vec<_> = [(250., 100.), (450., 100.), (650., 100.), (250., 300.), (450., 300.)]
            .map(|(x, y)| target(rect(x, y, 180., 120.)))
            .into_iter()
            .chain([target(rect(10., 90., 190., 30.)), target(rect(10., 130., 190., 30.))])
            .collect();
        let go = |from: usize, way| pick(&all, &all[from].rect.clone(), way, 212.).map(|to| to.rect.origin);
        assert_eq!(go(0, Way::Right), Some(LogicalPoint::new(450., 100.)));
        assert_eq!(go(1, Way::Down), Some(LogicalPoint::new(450., 300.)));
        assert_eq!(go(4, Way::Up), Some(LogicalPoint::new(450., 100.)));
        assert_eq!(go(0, Way::Left), Some(LogicalPoint::new(10., 130.)));
        // The end of a row is the end.
        assert_eq!(go(4, Way::Right), None);
        // And from the second row there is a way to the sidebar.
        assert_eq!(go(3, Way::Left).map(|to| to.x), Some(10.));
        assert_eq!(go(5, Way::Down), Some(LogicalPoint::new(10., 130.)));
        assert_eq!(go(5, Way::Right).map(|to| to.x), Some(250.));
    }

    #[test]
    fn what_is_over_something_takes_the_click() {
        let mut under = target(rect(0., 0., 100., 100.));
        let mut over = target(rect(0., 0., 400., 400.));
        (under.order, under.last, over.order, over.last) = (1, 1, 2, 2);
        assert!(spot(&[under.clone(), over.clone()], &under, 0.).is_none());
        // Something inside it isn't in its way.
        under.last = 2;
        assert!(spot(&[under.clone(), over], &under, 0.).is_some());
    }

    #[test]
    fn a_page_moves_as_far_as_it_has_to() {
        let mut low = target(rect(300., 700., 180., 120.));
        low.views = vec![rect(200., 0., 800., 640.)];
        let moves = needed(&low, LogicalSize::new(1000., 640.), 0.);
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].2, 640. - 44. - 820.);
        assert_eq!(moves[0].1, 0.);
    }
}
