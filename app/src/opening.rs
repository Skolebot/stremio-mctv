//! What plays when the app opens. A film of your own, `opening.mp4` beside the
//! program, comes before the app's own opening. None is included.

use std::{
    path::PathBuf,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use playback_mpv::{PreviewConfig, PreviewEvent, PreviewRuntime, PreviewSource};
use slint::ComponentHandle;

use crate::MainWindow;

static RUNNING: Mutex<Option<PreviewRuntime>> = Mutex::new(None);

fn film() -> Option<PathBuf> {
    let beside = std::env::current_exe().ok()?.with_file_name("opening.mp4");
    beside.is_file().then_some(beside)
}

/// Before the window shows: which of the two it will be.
pub fn prepare(ui: &MainWindow) {
    ui.set_opening_film(film().is_some());
    ui.on_opening_done(stop);
    let film_ui = ui.as_weak();
    ui.on_opening_begin(move || play(&film_ui));
}

/// The program is up: the film begins as soon as the window runs without halts (`opening.slint`).
pub fn ready(ui: &slint::Weak<MainWindow>) {
    if let Some(ui) = ui.upgrade() {
        ui.set_opening_ready(true);
    }
}

fn play(ui: &slint::Weak<MainWindow>) {
    let Some(film) = film() else { return };
    let screen = ui.clone();
    let config = PreviewConfig {
        max_width: 1600,
        max_height: 900,
        // Often enough to miss none of the 24 a second.
        frame_interval: Duration::from_millis(20),
        load_timeout: Duration::from_secs(5),
        loop_playback: false,
        cut_bars: false,
        ..PreviewConfig::default()
    };
    let started = PreviewRuntime::start(config, move |event| {
        let over = match event {
            PreviewEvent::Frame(frame) => {
                let _ = screen.upgrade_in_event_loop(move |ui| {
                    let picture = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                        frame.rgba.as_ref(),
                        frame.width,
                        frame.height,
                    );
                    ui.set_opening_frame(slint::Image::from_rgba8(picture));
                });
                false
            }
            PreviewEvent::Unavailable { reason, .. } => {
                tracing::warn!(reason = reason.summary(), "the opening film didn't play");
                true
            }
            PreviewEvent::Finished { .. } => true,
            _ => false,
        };
        if over {
            let _ = screen.upgrade_in_event_loop(|ui| ui.set_opening_over(true));
        }
    });
    let source = PreviewSource {
        generation: 1,
        url: film.to_string_lossy().into_owned(),
        audio_url: None,
        start_seconds: 0.0,
        muted: false,
    };
    match started {
        Ok(runtime) => {
            tracing::info!("playing the opening film");
            let asked = runtime.controller().play(source);
            *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Some(runtime);
            if asked.is_ok() {
                return;
            }
        }
        Err(error) => tracing::warn!(%error, "no player for the opening film"),
    }
    let _ = ui.upgrade_in_event_loop(|ui| ui.set_opening_over(true));
}

/// It's over, or was skipped: the sound goes too.
fn stop() {
    let running = RUNNING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some(runtime) = running {
        // (Waits for its thread, so not on this one.)
        std::thread::spawn(move || {
            if let Err(error) = runtime.shutdown() {
                tracing::debug!(%error, "the opening's player didn't stop cleanly");
            }
        });
    }
}
