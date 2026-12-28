//! Which episodes of an anime are filler or a recap: a small mark beside them, nothing more. (`filler_list.rs` knows.)

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
};

use slint::Model;

pub use crate::filler_list::Episode;
use crate::{EpisodeItem, MainWindow, filler_list::Kind};

/// By show, then by episode.
static KNOWN: LazyLock<Mutex<HashMap<String, HashMap<String, Kind>>>> = LazyLock::new(Mutex::default);

fn known() -> MutexGuard<'static, HashMap<String, HashMap<String, Kind>>> {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The word for the mark beside this episode; empty for nearly all.
pub fn mark(show: &str, episode: &str) -> &'static str {
    known().get(show).and_then(|show| show.get(episode)).map_or("", |kind| kind.word())
}

/// Finds out for a show that was opened, and puts the marks where its episodes are shown.
pub fn look_up(ui: slint::Weak<MainWindow>, show: String, name: String, episodes: Vec<Episode>) {
    if episodes.is_empty() || known().contains_key(&show) || !crate::config::load_config().mark_fillers {
        return;
    }
    tokio::spawn(async move {
        let Some(marks) = crate::filler_list::marks(&show, &name, &episodes).await else { return };
        known().insert(show.clone(), marks);
        let _ = ui.upgrade_in_event_loop(move |ui| {
            for list in [ui.get_detail_episodes(), ui.get_player_episodes()] {
                put(&show, &list);
            }
        });
    });
}

fn put(show: &str, list: &slint::ModelRc<EpisodeItem>) {
    for row in 0..list.row_count() {
        let Some(mut episode) = list.row_data(row) else { continue };
        let mark = mark(show, &episode.id);
        if !mark.is_empty() && episode.mark != mark {
            episode.mark = mark.into();
            list.set_row_data(row, episode);
        }
    }
}
