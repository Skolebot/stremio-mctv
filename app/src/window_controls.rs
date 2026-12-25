//! The window's own buttons, title bar and edges. The window has no Windows
//! frame: the interface draws a Mac's three buttons, and this does what they say.

use slint::{
    ComponentHandle,
    winit_030::{WinitWindowAccessor, winit},
};
use winit::window::ResizeDirection;

use std::sync::atomic::{AtomicBool, Ordering};

use crate::MainWindow;

pub fn setup(ui: &MainWindow) {
    ui.on_window_close({
        let ui = ui.as_weak();
        move || {
            if let Some(ui) = ui.upgrade() {
                // The same road as Alt+F4, so "quit on close" and the tray work.
                ui.window()
                    .dispatch_event(slint::platform::WindowEvent::CloseRequested);
            }
        }
    });
    ui.on_window_minimize({
        let ui = ui.as_weak();
        move || {
            if let Some(ui) = ui.upgrade() {
                ui.window().set_minimized(true);
            }
        }
    });
    ui.on_window_zoom({
        let ui = ui.as_weak();
        move || {
            if let Some(ui) = ui.upgrade() {
                let window = ui.window();
                window.set_maximized(!window.is_maximized());
            }
        }
    });
    ui.on_window_drag({
        let ui = ui.as_weak();
        move || {
            if let Some(ui) = ui.upgrade() {
                ui.window().with_winit_window(|window| {
                    if let Err(error) = window.drag_window() {
                        tracing::warn!(%error, "the window could not be dragged");
                    }
                });
            }
        }
    });
    ui.on_window_resize({
        let ui = ui.as_weak();
        move |edge| {
            let Some(direction) = direction(edge) else {
                return;
            };
            if let Some(ui) = ui.upgrade()
                && !ui.window().is_maximized()
            {
                ui.window().with_winit_window(|window| {
                    if let Err(error) = window.drag_resize_window(direction) {
                        tracing::warn!(%error, "the window could not be resized");
                    }
                });
            }
        }
    });
}

/// How many pixels one of a Mac's points is when the window fills the largest screen
/// (`ui-unit` in app.slint, times the screen's own scale).
pub fn card_scale(ui: &MainWindow) -> f32 {
    let window = ui.window();
    window
        .with_winit_window(|window| {
            window
                .available_monitors()
                .map(|screen| {
                    let scale = screen.scale_factor() as f32;
                    (screen.size().width as f32 / 1728.0).clamp(scale, 2.2 * scale)
                })
                .fold(0.0, f32::max)
        })
        .filter(|scale| *scale > 0.0)
        .unwrap_or(1.5)
}

/// It filled the screen before, and does so again afterwards.
static WAS_MAXIMIZED: AtomicBool = AtomicBool::new(false);

/// Asks the window itself: what the interface remembers is behind when the
/// small window or Windows changed it.
pub fn is_fullscreen(ui: &MainWindow) -> bool {
    ui.window()
        .with_winit_window(|window| window.fullscreen().is_some())
        .unwrap_or_else(|| ui.window().is_fullscreen())
}

/// Fullscreen on or off. A maximized window has to be let go first: Windows
/// keeps its inside within the desktop's free part otherwise, short of the
/// whole screen.
pub fn set_fullscreen(ui: &MainWindow, on: bool) {
    let done = ui.window().with_winit_window(|window| {
        if on == window.fullscreen().is_some() {
            return;
        }
        if on {
            let maximized = window.is_maximized();
            WAS_MAXIMIZED.store(maximized, Ordering::Relaxed);
            if maximized {
                window.set_maximized(false);
            }
            window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(
                window.current_monitor(),
            )));
        } else {
            window.set_fullscreen(None);
            // (Slint gives the window Windows' frame in fullscreen, and leaves it on.)
            window.set_decorations(false);
            if WAS_MAXIMIZED.swap(false, Ordering::Relaxed) {
                window.set_maximized(true);
            }
        }
        tracing::info!(
            on,
            width = window.inner_size().width,
            height = window.inner_size().height,
            "fullscreen changed"
        );
    });
    if done.is_none() {
        ui.window().set_fullscreen(on);
    }
    ui.set_is_fullscreen(on);
}

/// The edges as app.slint numbers them, clockwise from the top.
fn direction(edge: i32) -> Option<ResizeDirection> {
    Some(match edge {
        0 => ResizeDirection::North,
        1 => ResizeDirection::NorthEast,
        2 => ResizeDirection::East,
        3 => ResizeDirection::SouthEast,
        4 => ResizeDirection::South,
        5 => ResizeDirection::SouthWest,
        6 => ResizeDirection::West,
        7 => ResizeDirection::NorthWest,
        _ => return None,
    })
}
