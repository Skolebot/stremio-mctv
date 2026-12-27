//! What an app is, and work that comes from elsewhere or later.

use crate::gfx::Gfx;
use std::{
    any::Any,
    cell::RefCell,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Press {
    Down,
    Again,
    Up,
}

pub trait App: 'static {
    /// `key`: up down left right ok back, or a letter from a keyboard. Whether it was for the app.
    fn key(&mut self, key: &str, press: Press) -> bool;
    /// Draws everything. It isn't called again until something changed or [`Gfx::moving`] was set.
    fn frame(&mut self, g: &mut Gfx);
    fn any(&mut self) -> &mut dyn Any;
    /// How long until it should be drawn again though nothing happens (a clock, the line of a film).
    fn rest(&self) -> Option<Duration> {
        None
    }
    /// Whether the app is in front.
    fn shown(&mut self, _shown: bool) {}
}

static FILMED: Mutex<Option<Instant>> = Mutex::new(None);

/// The time as the app sees it. (While it is filmed without a screen each picture takes just as long as it should.)
pub fn now() -> Instant {
    FILMED.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or_else(Instant::now)
}

pub fn since(when: Instant) -> Duration {
    now().saturating_duration_since(when)
}

#[cfg(not(target_os = "android"))]
pub(crate) fn film(step: Duration) {
    let next = now() + step;
    *FILMED.lock().unwrap_or_else(|e| e.into_inner()) = Some(next);
}

type Work = Box<dyn FnOnce(&mut dyn Any) + Send>;
type Own = Box<dyn FnOnce(&mut dyn Any)>;
static QUEUE: Mutex<Vec<Work>> = Mutex::new(Vec::new());
static WAKE: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);

thread_local! {
    static TIMERS: RefCell<Vec<(Instant, &'static str, Own)>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn on_wake(wake: impl Fn() + Send + 'static) {
    *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(wake));
}

/// From any thread: `work` runs on the screen's, and what it changed is drawn.
pub fn later<A: App>(work: impl FnOnce(&mut A) + Send + 'static) {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push(Box::new(move |app| {
        if let Some(app) = app.downcast_mut::<A>() {
            work(app);
        }
    }));
    if let Some(wake) = &*WAKE.lock().unwrap_or_else(|e| e.into_inner()) {
        wake();
    }
}

/// Once, after a while. A new one of the same name takes the old one's place.
pub fn after<A: App>(name: &'static str, wait: Duration, work: impl FnOnce(&mut A) + 'static) {
    cancel(name);
    TIMERS.with_borrow_mut(|timers| {
        timers.push((
            now() + wait,
            name,
            Box::new(move |app| {
                if let Some(app) = app.downcast_mut::<A>() {
                    work(app);
                }
            }),
        ));
    });
}

pub fn cancel(name: &'static str) {
    TIMERS.with_borrow_mut(|timers| timers.retain(|(_, other, _)| *other != name));
}

/// Does what is waiting. Whether there was anything.
pub(crate) fn work(app: &mut dyn App) -> bool {
    let mut did = false;
    let queue = std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()));
    for work in queue {
        work(app.any());
        did = true;
    }
    let now = now();
    loop {
        let due = TIMERS.with_borrow_mut(|timers| {
            let place = timers.iter().position(|(when, ..)| *when <= now)?;
            Some(timers.swap_remove(place).2)
        });
        let Some(due) = due else { return did };
        due(app.any());
        did = true;
    }
}

/// How long nothing has to be done.
pub(crate) fn idle(rest: Option<Duration>) -> Option<Duration> {
    let timer = TIMERS.with_borrow(|timers| timers.iter().map(|(when, ..)| when.saturating_duration_since(now())).min());
    match (timer, rest) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}
