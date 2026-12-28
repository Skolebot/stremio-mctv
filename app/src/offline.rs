//! Without the internet: says so, and plays what was downloaded from the title's own page. (With
//! it, too: what is on the disk already isn't fetched again.)

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use core_env::DesktopEnv;
use slint::{ComponentHandle, Model};
use stremio_core::{
    models::{common::Loadable, player::Selected},
    runtime::Runtime,
    types::{addon::{ResourcePath, ResourceRequest}, resource::Stream},
};

use crate::{AppModel, Extras, MainWindow};

/// What the player's choice begins with when it's a file on this PC.
pub const SAVED: &str = "saved:";
const LOOKS: Duration = Duration::from_secs(25);
/// While it's away, whether it's back is worth knowing sooner.
const LOOKS_AWAY: Duration = Duration::from_secs(6);

/// The files that are there whole, by the episode or film they are.
static FILES: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

fn files() -> MutexGuard<'static, Option<HashMap<String, PathBuf>>> {
    FILES.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn set_files(found: HashMap<String, PathBuf>) {
    *files() = Some(found);
}

pub fn is_saved(video: &str) -> bool {
    files().as_ref().is_some_and(|files| files.contains_key(video))
}

/// The marks on the page that is open.
pub fn show(ui: &MainWindow) {
    let film = ui.get_detail_id();
    ui.global::<Extras>().set_film_saved(!film.is_empty() && !ui.get_detail_is_series() && is_saved(&film));
    for list in [ui.get_detail_episodes(), ui.get_player_episodes()] {
        for row in 0..list.row_count() {
            let Some(mut episode) = list.row_data(row) else { continue };
            let saved = is_saved(&episode.id);
            if episode.saved != saved {
                episode.saved = saved;
                list.set_row_data(row, episode);
            }
        }
    }
}

/// The file as a source like any other.
pub fn stream(video: &str) -> Option<Stream> {
    let path = files().as_ref()?.get(video)?.clone();
    let url = url::Url::from_file_path(&path).ok().filter(|_| path.is_file())?;
    serde_json::from_value(serde_json::json!({ "url": url, "name": "This PC", "description": "Downloaded" })).ok()
}

/// What the player needs for a file on this PC to count as that episode: where it was left and
/// what was seen are kept as always.
pub fn selection(runtime: &Runtime<DesktopEnv, AppModel>, video: &str) -> Option<Selected> {
    let stream = stream(video)?;
    let model = runtime.model().ok()?;
    let request = model
        .meta_details
        .meta_items
        .iter()
        .find(|item| match &item.content {
            Some(Loadable::Ready(meta)) => meta.preview.id == video || meta.videos.iter().any(|one| one.id == video),
            _ => false,
        })?
        .request
        .clone();
    let kind = request.path.r#type.clone();
    Some(Selected {
        stream,
        stream_request: Some(ResourceRequest {
            base: request.base.clone(),
            path: ResourcePath { resource: "stream".to_owned(), r#type: kind.clone(), id: video.to_owned(), extra: Vec::new() },
        }),
        meta_request: Some(request),
        subtitles_path: Some(ResourcePath { resource: "subtitles".to_owned(), r#type: kind, id: video.to_owned(), extra: Vec::new() }),
    })
}

async fn is_online(client: &reqwest::Client) -> bool {
    // (Any answer will do. The second is the page Windows itself looks at for this.)
    for link in ["https://api.strem.io/", "http://www.msftconnecttest.com/connecttest.txt"] {
        if client.head(link).send().await.is_ok() {
            return true;
        }
    }
    false
}

/// Looks now and then whether there is an internet.
pub fn watch(ui: &MainWindow, runtime: &Arc<Runtime<DesktopEnv, AppModel>>) {
    let weak = ui.as_weak();
    let runtime = runtime.clone();
    tokio::spawn(async move {
        let Ok(client) = reqwest::Client::builder().timeout(Duration::from_secs(5)).build() else { return };
        let (mut away, mut missed) = (false, 0);
        loop {
            missed = if is_online(&client).await { 0 } else { missed + 1 };
            // (Once is a hiccup.)
            let now_away = missed >= 2;
            if now_away != away {
                away = now_away;
                tracing::info!(away, "the internet");
                if !away {
                    crate::window_events::dispatch_focus_sync(&runtime);
                }
                let _ = weak.upgrade_in_event_loop(move |ui| ui.global::<Extras>().set_offline(away));
            }
            tokio::time::sleep(if missed > 0 { LOOKS_AWAY } else { LOOKS }).await;
        }
    });
}
