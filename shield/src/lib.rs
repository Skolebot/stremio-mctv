//! Stremio TV for Android TV: the PC app's sibling, made for a remote.

mod app;
mod core;
mod draw;
mod env;
mod pictures;
mod player;
mod profile_card;
mod profiles;
#[path = "../../app/src/stream_badges.rs"]
#[allow(dead_code)]
mod stream_badges;
mod subs;
mod updates;
mod who;

#[cfg(target_os = "android")]
mod android;

pub use app::{Tv, frame, later, said};
pub use player::install as install_player;

/// Everything begins: the core reads what it kept, and the rows come as they come.
pub fn begin(home: std::path::PathBuf) -> Box<dyn tvkit::App> {
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build().expect("threads can be made");
    env::install(home, runtime.handle().clone());
    // (It lives as long as the program.)
    std::mem::forget(runtime);
    let tv = Tv::new();
    env::spawn(async {
        if !core::started()
            && let Err(error) = core::start(app::changed).await
        {
            tracing::error!(error = error.message(), "the core doesn't start");
        }
        app::later(Tv::ready);
        updates::begin(app::wants_updates);
        let _ = tokio::task::spawn_blocking(pictures::tidy).await;
    });
    Box::new(tv)
}
