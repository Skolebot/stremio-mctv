//! The window comes back where it was and as big as it was, as on a Mac. That's kept in a small
//! file of its own: the window is there long before the database.

use std::{cell::Cell, path::PathBuf, time::Duration};

use serde::{Deserialize, Serialize};
use slint::{
    ComponentHandle,
    winit_030::{EventResult, WinitWindowAccessor, winit},
};

use crate::MainWindow;

/// The smallest it can be (`min-width` and `min-height` in app.slint).
const LEAST: (f32, f32) = (1000.0, 600.0);
/// How much of its upper edge has to be on the screen, in pixels: it's dragged by that.
const REACH: i32 = 120;
/// The part of the screen it takes the first time.
const USUAL: f32 = 0.72;

/// Its upper left corner in the screen's pixels; its size without the screen's scale.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Place {
    x: i32,
    y: i32,
    width: f32,
    height: f32,
    maximized: bool,
}

/// What a screen has free for windows, in its pixels, and its scale.
#[derive(Clone, Copy)]
struct Room {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    scale: f32,
}

thread_local! {
    static LAST: Cell<Option<Place>> = const { Cell::new(None) };
    static REST: slint::Timer = slint::Timer::default();
}

impl Room {
    fn size(&self) -> (f32, f32) {
        (
            (self.right - self.left) as f32 / self.scale,
            (self.bottom - self.top) as f32 / self.scale,
        )
    }

    /// In the middle, with some room round it.
    fn usual(&self) -> Place {
        let (wide, high) = self.size();
        let width = (wide * USUAL).max(LEAST.0).min(wide.max(LEAST.0)).round();
        let height = (high * USUAL).max(LEAST.1).min(high.max(LEAST.1)).round();
        Place {
            x: self.left + ((wide - width) / 2.0 * self.scale) as i32,
            y: (self.top + ((high - height) / 2.0 * self.scale) as i32).max(self.top),
            width,
            height,
            maximized: false,
        }
    }

    /// The same place, unless the screen has become smaller or is another one.
    fn fit(&self, place: Place) -> Place {
        let (wide, high) = self.size();
        let width = place.width.clamp(LEAST.0, wide.max(LEAST.0));
        let height = place.height.clamp(LEAST.1, high.max(LEAST.1));
        let across = (width * self.scale) as i32;
        Place {
            x: place
                .x
                .clamp(self.left + REACH - across, self.right - REACH),
            y: place.y.clamp(self.top, (self.bottom - REACH).max(self.top)),
            width,
            height,
            ..place
        }
    }
}

/// The screen a place is on, or else the one with the pointer.
#[cfg(windows)]
fn room(place: Option<&Place>) -> Option<Room> {
    use windows::Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
            MonitorFromRect,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::GetCursorPos,
        },
    };
    // SAFETY: everything asked for is written into variables of the right size here.
    unsafe {
        let monitor = if let Some(place) = place {
            MonitorFromRect(
                &RECT {
                    left: place.x,
                    top: place.y,
                    right: place.x + place.width as i32,
                    bottom: place.y + place.height as i32,
                },
                MONITOR_DEFAULTTONEAREST,
            )
        } else {
            let mut pointer = POINT::default();
            let _ = GetCursorPos(&mut pointer);
            MonitorFromPoint(pointer, MONITOR_DEFAULTTONEAREST)
        };
        let mut about = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut about).as_bool() {
            return None;
        }
        let (mut dpi, mut same) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        let free = about.rcWork;
        Some(Room {
            left: free.left,
            top: free.top,
            right: free.right,
            bottom: free.bottom,
            scale: dpi.max(96) as f32 / 96.0,
        })
    }
}

#[cfg(not(windows))]
fn room(_place: Option<&Place>) -> Option<Room> {
    None
}

fn file() -> PathBuf {
    crate::paths::get().root().join("window.json")
}

/// Before the window is shown; from then on its place is kept.
pub fn restore(ui: &MainWindow) {
    let saved = std::fs::read(file())
        .ok()
        .and_then(|text| serde_json::from_slice::<Place>(&text).ok());
    let place = match (saved, room(saved.as_ref())) {
        (Some(place), Some(room)) => Some(room.fit(place)),
        (Some(place), None) => Some(place),
        (None, Some(room)) => Some(room.usual()),
        (None, None) => None,
    };
    if let Some(place) = place {
        let window = ui.window();
        window.set_size(slint::LogicalSize::new(place.width, place.height));
        window.set_position(slint::PhysicalPosition::new(place.x, place.y));
        window.set_maximized(place.maximized);
        LAST.set(Some(place));
    }

    let weak = ui.as_weak();
    let fill = Cell::new(place.is_some_and(|place| place.maximized));
    crate::window_hooks::register(ui, move |_, event| {
        if fill.replace(false) {
            // (Not every system listens to that before the window is there.)
            let weak = weak.clone();
            slint::Timer::single_shot(Duration::ZERO, move || {
                if let Some(ui) = weak.upgrade() {
                    ui.window().with_winit_window(|window| {
                        if !window.is_maximized() {
                            window.set_maximized(true);
                        }
                    });
                }
            });
        }
        if matches!(
            event,
            winit::event::WindowEvent::Moved(_) | winit::event::WindowEvent::Resized(_)
        ) {
            // (Only when it has come to rest.)
            let weak = weak.clone();
            REST.with(|timer| {
                timer.start(
                    slint::TimerMode::SingleShot,
                    Duration::from_millis(600),
                    move || {
                        if let Some(ui) = weak.upgrade() {
                            keep(&ui);
                        }
                    },
                );
            });
        }
        EventResult::Propagate
    });
}

fn keep(ui: &MainWindow) {
    if ui.get_player_pip_active() {
        return;
    }
    let last = LAST.get();
    let now = ui.window().with_winit_window(|window| {
        if window.fullscreen().is_some() || window.is_minimized() == Some(true) {
            return None;
        }
        if window.is_maximized() {
            // Where it goes back to is what it was before.
            return last.map(|last| Place {
                maximized: true,
                ..last
            });
        }
        let at = window.outer_position().ok()?;
        let size = window.inner_size().to_logical::<f32>(window.scale_factor());
        (size.width >= 1.0 && size.height >= 1.0).then_some(Place {
            x: at.x,
            y: at.y,
            width: size.width,
            height: size.height,
            maximized: false,
        })
    });
    let Some(place) = now.flatten().filter(|place| last != Some(*place)) else {
        return;
    };
    LAST.set(Some(place));
    tokio::task::spawn_blocking(move || {
        let file = file();
        let new = file.with_extension("new");
        let written = serde_json::to_vec(&place)
            .map_err(std::io::Error::from)
            .and_then(|text| std::fs::write(&new, text))
            .and_then(|()| std::fs::rename(&new, &file));
        if let Err(error) = written {
            tracing::warn!(%error, "the window's place couldn't be kept");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Room = Room {
        left: 0,
        top: 0,
        right: 2560,
        bottom: 1600,
        scale: 1.0,
    };

    fn place(x: i32, y: i32, width: f32, height: f32) -> Place {
        Place {
            x,
            y,
            width,
            height,
            maximized: false,
        }
    }

    #[test]
    fn the_first_time_it_is_in_the_middle() {
        assert_eq!(SCREEN.usual(), place(358, 224, 1843.0, 1152.0));
        let half = Room {
            left: -2560,
            right: 0,
            scale: 2.0,
            ..SCREEN
        };
        // (As small as it can be there.)
        assert_eq!(half.usual(), place(-2280, 200, 1000.0, 600.0));
    }

    #[test]
    fn a_place_that_is_on_the_screen_stays() {
        for place in [
            place(200, 60, 1500.0, 900.0),
            // Partly beyond its edges, as it was left.
            place(-400, 0, 1500.0, 900.0),
            place(1800, 1100, 1500.0, 900.0),
        ] {
            assert_eq!(SCREEN.fit(place), place);
        }
    }

    #[test]
    fn it_can_always_be_reached() {
        let gone = SCREEN.fit(place(9000, -500, 5000.0, 4000.0));
        assert_eq!(gone, place(2440, 0, 2560.0, 1600.0));
        let left = SCREEN.fit(place(-9000, 5000, 1500.0, 900.0));
        assert_eq!(left, place(120 - 1500, 1480, 1500.0, 900.0));
        // A screen that's smaller than the window can be.
        let small = Room {
            right: 800,
            bottom: 500,
            ..SCREEN
        };
        assert_eq!(
            small.fit(place(0, 0, 1500.0, 900.0)),
            place(0, 0, 1000.0, 600.0)
        );
    }
}
