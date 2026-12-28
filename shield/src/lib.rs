//! Stremio TV for Android TV: the PC app's sibling, made for a remote.

mod app;
#[allow(dead_code)]
mod chapters;
mod core;
mod draw;
mod env;
#[path = "../../app/src/filler_list.rs"]
#[allow(dead_code)]
mod filler_list;
#[path = "../../app/src/friend_ratings.rs"]
#[allow(dead_code)]
mod friend_ratings;
#[allow(dead_code)]
mod friends;
#[path = "../../app/src/people_find.rs"]
#[allow(dead_code)]
mod people_find;
mod pictures;
mod player;
#[path = "../../app/src/player_habits.rs"]
#[allow(dead_code)]
mod player_habits;
mod profile_card;
mod profiles;
#[allow(dead_code)]
mod rows_order;
mod store;
#[path = "../../app/src/stream_badges.rs"]
#[allow(dead_code)]
mod stream_badges;
mod subs;
#[path = "../../app/src/theintrodb.rs"]
#[allow(dead_code)]
mod theintrodb;
mod trailer_links;
mod updates;
mod who;
#[path = "../../app/src/youtube.rs"]
#[allow(dead_code)]
mod youtube;

pub(crate) use store::db;

#[cfg(target_os = "android")]
mod android;

pub use app::{Tv, frame, later, said};
pub use player::install as install_player;

/// Everything begins: the core reads what it kept, and the rows come as they come.
pub fn begin(home: std::path::PathBuf) -> Box<dyn tvkit::App> {
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build().expect("threads can be made");
    env::install(home, runtime.handle().clone());
    // (It lives as long as the program, and work can be given to it from the screen's own thread.)
    let runtime: &'static tokio::runtime::Runtime = Box::leak(Box::new(runtime));
    std::mem::forget(runtime.enter());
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
