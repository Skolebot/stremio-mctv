//! When a Stremio profile with a PIN asks for it again, with the same choices as in Stremio's own apps: each time the
//! app starts, after so long without anybody there, or never. Kept on this PC, as they do.

use crate::{MainWindow, profiles};
use slint::{ComponentHandle, winit_030::{EventResult, winit::event::WindowEvent}};
use std::{
    sync::atomic::{AtomicI64, Ordering::Relaxed},
    time::Duration,
};

const WAIT: &str = "stremio-pin-wait";
const LAST: &str = "stremio-pin-last";
/// In minutes. 0: when the app starts; -1: never.
const CHOICES: [(i64, &str); 8] =
    [(0, "When the App Opens"), (5, "After 5 Minutes"), (10, "After 10 Minutes"), (15, "After 15 Minutes"), (30, "After 30 Minutes"), (60, "After 1 Hour"), (24 * 60, "After 24 Hours"), (-1, "Never")];

static CHOSEN: AtomicI64 = AtomicI64::new(0);
/// The last time that somebody was there, in seconds.
static SEEN: AtomicI64 = AtomicI64::new(0);
static KEPT: AtomicI64 = AtomicI64::new(0);

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn open_still(wait: i64, last: i64, now: i64) -> bool {
    wait < 0 || (wait > 0 && last > 0 && (0..wait * 60).contains(&(now - last)))
}

async fn number(key: &str) -> i64 {
    let Ok(local) = profiles::active_profile_id().await else { return 0 };
    profiles::setting(&local, key).await.ok().flatten().and_then(|text| text.parse().ok()).unwrap_or(0)
}

async fn keep(key: &'static str, value: i64) {
    if let Ok(local) = profiles::active_profile_id().await {
        let _ = profiles::set_setting(&local, key, &value.to_string()).await;
    }
}

/// At the start: whether whoever was here last can go on without the PIN.
pub async fn still_open() -> bool {
    let wait = number(WAIT).await;
    CHOSEN.store(wait, Relaxed);
    let open = open_still(wait, number(LAST).await, now());
    seen();
    open
}

pub fn seen() {
    SEEN.store(now(), Relaxed);
}

/// The profile was locked, or the PIN was typed.
pub fn restart(locked: bool) {
    let at = if locked { 0 } else { now() };
    seen();
    KEPT.store(at, Relaxed);
    tokio::spawn(keep(LAST, at));
}

fn name(wait: i64) -> &'static str {
    CHOICES.iter().find(|(minutes, _)| *minutes == wait).map_or(CHOICES[0].1, |(_, name)| name)
}

pub fn setup(ui: &MainWindow, lock: impl Fn(&MainWindow) -> bool + 'static) {
    let names: Vec<slint::SharedString> = CHOICES.iter().map(|(_, name)| (*name).into()).collect();
    ui.set_pin_waits(slint::ModelRc::new(slint::VecModel::from(names)));
    let weak = ui.as_weak();
    ui.on_pin_wait_chosen(move |chosen| {
        let Some((minutes, _)) = CHOICES.iter().find(|(_, name)| *name == chosen.as_str()) else { return };
        CHOSEN.store(*minutes, Relaxed);
        if let Some(ui) = weak.upgrade() {
            ui.set_pin_wait(chosen);
        }
        tokio::spawn(keep(WAIT, *minutes));
        restart(false);
    });
    crate::window_hooks::register(ui, |_, event| {
        if matches!(event, WindowEvent::CursorMoved { .. } | WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::KeyboardInput { .. } | WindowEvent::Focused(true)) {
            seen();
        }
        EventResult::Propagate
    });
    thread_local! { static CLOCK: slint::Timer = slint::Timer::default(); }
    let weak = ui.as_weak();
    CLOCK.with(|clock| {
        clock.start(slint::TimerMode::Repeated, Duration::from_secs(20), move || {
            let Some(ui) = weak.upgrade() else { return };
            let wait = CHOSEN.load(Relaxed);
            if ui.get_pin_wait().as_str() != name(wait) {
                ui.set_pin_wait(name(wait).into());
            }
            if wait <= 0 || ui.get_show_stremio_picker() {
                return;
            }
            // Watching is being there.
            if ui.get_show_player() && !ui.get_player_paused() {
                seen();
            }
            let last = SEEN.load(Relaxed);
            if !open_still(wait, last, now()) {
                if lock(&ui) {
                    tracing::info!("the profile asks for its PIN again");
                    restart(true);
                }
            } else if last - KEPT.swap(last, Relaxed) > 0 {
                tokio::spawn(keep(LAST, last));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_when_it_should() {
        assert!(!open_still(0, 1000, 1001));
        assert!(open_still(-1, 0, 1001));
        assert!(open_still(5, 1000, 1000 + 299));
        assert!(!open_still(5, 1000, 1000 + 300));
        assert!(!open_still(5, 0, 100));
        // (A clock that was set back doesn't open it.)
        assert!(!open_still(5, 1000, 900));
        assert_eq!((name(-1), name(7)), ("Never", "When the App Opens"));
    }
}
