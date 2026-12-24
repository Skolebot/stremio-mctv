//! The window's own buttons, title bar and edges. The window has no Windows
//! frame: the interface draws a Mac's three buttons, and this does what they say.

use slint::{
    ComponentHandle,
    winit_030::{WinitWindowAccessor, winit},
};
use winit::window::ResizeDirection;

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
