//! Stremio TV for Android TV: the PC app's sibling, made for a remote.

mod app;
mod core;
mod env;
mod pictures;
mod player;
#[path = "../../app/src/stream_badges.rs"]
#[allow(dead_code)]
mod stream_badges;
mod subs;

#[cfg(target_os = "android")]
mod android;

pub use app::{frame, said, where_now};
pub use player::install as install_player;

slint::include_modules!();

/// Everything between "the screen is there" and "the app was closed".
pub fn run(home: std::path::PathBuf) -> Result<TvWindow, slint::PlatformError> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()
        .expect("threads can be made");
    env::install(home, runtime.handle().clone());
    // (It lives as long as the program.)
    std::mem::forget(runtime);
    let ui = TvWindow::new()?;
    app::begin(&ui);
    env::spawn(async {
        if !core::started()
            && let Err(error) = core::start(app::changed).await
        {
            tracing::error!(error = error.message(), "the core doesn't start");
        }
        let _ = slint::invoke_from_event_loop(app::ready);
        let _ = tokio::task::spawn_blocking(pictures::tidy).await;
    });
    Ok(ui)
}
