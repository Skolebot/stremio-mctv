//! With the window put away, small or beside the clock, there's nobody to see it. Then nothing
//! moves in it, and after a while the app gives back what it can make again: its copies of the
//! pictures, their place on the graphics card, and memory nobody uses any more.

use std::{cell::Cell, time::Duration};

use i_slint_core::window::WindowInner;
use slint::{
    ComponentHandle, Timer, TimerMode,
    winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent},
};

use crate::{MainWindow, Shown};

/// How often it looks, and after how many looks at a window that's away it lets go, once.
const LOOK: Duration = Duration::from_secs(30);
const LOOKS: u32 = 3;
const UPDATE: u32 = 20;

thread_local! {
    static CLOCK: Timer = Timer::default();
}

unsafe extern "C" {
    /// mimalloc's: pages this thread and ended ones have no use for go back to the system.
    fn mi_collect(force: bool);
}

pub(crate) fn setup(ui: &MainWindow) {
    let weak = ui.as_weak();
    crate::window_hooks::register(ui, move |_window, event| {
        if matches!(
            event,
            WindowEvent::Resized(_) | WindowEvent::Focused(_) | WindowEvent::Occluded(_)
        ) && let Some(ui) = weak.upgrade()
        {
            look(&ui);
        }
        EventResult::Propagate
    });

    let weak = ui.as_weak();
    let looks = Cell::new(0_u32);
    CLOCK.with(|clock| {
        clock.start(TimerMode::Repeated, LOOK, move || {
            let Some(ui) = weak.upgrade() else { return };
            // A film that goes on playing in a small window keeps what it has.
            let busy = ui.get_show_player() && !ui.get_player_paused();
            looks.set(if look(&ui) && !busy { looks.get().saturating_add(1) } else { 0 });
            if looks.get() == LOOKS {
                let_go(&ui);
            }
            // Beside the clock for ten minutes, and nothing is going on: a new version can go in unseen.
            if looks.get() >= UPDATE && !ui.window().is_visible() && !ui.get_show_player() && !crate::downloads::going_on() {
                crate::updater::while_away(&ui);
            }
        });
    });
}

/// Whether the window is away, and tells the look.
fn look(ui: &MainWindow) -> bool {
    let window = ui.window();
    let small = || window.with_winit_window(|window| window.is_minimized()).flatten();
    let away = !window.is_visible() || small().unwrap_or(false);
    let shown = ui.global::<Shown>();
    if shown.get_away() != away {
        shown.set_away(away);
        // (Nobody sees the corner then, and nobody asked for only its sound.)
        if away && ui.get_live_corner() {
            ui.invoke_player_close();
        }
        let stop = ui.get_settings_pause_on_minimize() || !ui.get_settings_play_in_background();
        if away && stop {
            pause(ui);
        }
    }
    away
}

pub(crate) fn pause(ui: &MainWindow) {
    if ui.get_show_player() && !ui.get_player_paused() {
        ui.invoke_player_toggle_pause();
    }
}

fn let_go(ui: &MainWindow) {
    crate::image_cache::sweep();
    WindowInner::from_pub(ui.window()).window_adapter().renderer().let_go();
    // SAFETY: may be called at any time, from any thread.
    unsafe { mi_collect(true) };
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        // Windows may use the rest for other programs until the window is back. Nothing is lost.
        // SAFETY: (-1, -1) is the documented way to ask for that, for this process.
        unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
    }
    tracing::info!("put away: gave back what can be made again");
}
