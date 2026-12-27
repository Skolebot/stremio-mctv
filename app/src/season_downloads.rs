//! A whole season with one button: for every episode the add-ons are asked, the best source in the wanted quality is
//! taken, and it goes in the line of downloads. The button is a ring that fills, like the App Store's.

use crate::{
    AppModel, MainWindow,
    downloads::{DownloadManager, DownloadSource, DownloadSourceKind},
    playback::PlaybackSelections,
    profiles,
    stream_badges::{self, State as Kind},
};
use core_env::DesktopEnv;
use slint::{ComponentHandle, Model};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::Duration,
};
use stremio_core::{
    deep_links::StreamDeepLinks,
    runtime::Runtime,
    types::{
        addon::{Descriptor, ResourcePath},
        resource::Stream,
    },
};

type App = Arc<Runtime<DesktopEnv, AppModel>>;

const KEPT: &str = "season-downloads";
/// Add-ons that ask many others take their time.
const PATIENCE: Duration = Duration::from_secs(40);

#[derive(Default)]
struct State {
    /// Which download is which episode.
    jobs: HashMap<String, String>,
    read: bool,
    /// The season whose sources are being looked for, by its first episode; and how many looks there were.
    looking: Option<String>,
    turn: u64,
}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(Mutex::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

async fn keep() {
    let text = serde_json::to_string(&state().jobs).unwrap_or_default();
    if let Ok(local) = profiles::active_profile_id().await {
        let _ = profiles::set_setting(&local, KEPT, &text).await;
    }
}

/// A single download, and which episode or film it is.
pub async fn remember(job: String, video: String) {
    read().await;
    state().jobs.insert(job, video);
    keep().await;
}

/// Which episode or film each download is.
pub async fn videos() -> HashMap<String, String> {
    read().await;
    state().jobs.clone()
}

async fn read() {
    if state().read {
        return;
    }
    let Ok(local) = profiles::active_profile_id().await else { return };
    let kept = profiles::setting(&local, KEPT).await.ok().flatten().and_then(|text| serde_json::from_str::<HashMap<String, String>>(&text).ok());
    let mut state = state();
    if !state.read {
        state.jobs.extend(kept.unwrap_or_default());
        state.read = true;
    }
}

#[derive(Clone)]
struct Episode {
    id: String,
    season: i32,
    number: i32,
    title: String,
}

/// The season that is on the page: those that have been shown already.
fn episodes(ui: &MainWindow) -> Vec<Episode> {
    ui.get_detail_episodes()
        .iter()
        .filter(|episode| !episode.is_upcoming)
        .map(|episode| Episode { id: episode.id.to_string(), season: episode.season, number: episode.episode_num, title: episode.title.to_string() })
        .collect()
}

/// How a season stands: nothing yet, on its way with how much of it, or all there.
fn standing(ids: &[&str], parts: &HashMap<String, (f32, bool)>) -> (i32, f32) {
    let there: Vec<_> = ids.iter().filter_map(|id| parts.get(*id)).collect();
    let part = there.iter().map(|(part, _)| *part).sum::<f32>() / ids.len().max(1) as f32;
    if there.iter().any(|(_, running)| *running) {
        (2, part)
    } else if !ids.is_empty() && there.len() == ids.len() {
        (3, 1.)
    } else {
        (0, 0.)
    }
}

/// How much there is of each episode, from the list of downloads.
fn parts(ui: &MainWindow) -> HashMap<String, (f32, bool)> {
    let state = state();
    ui.get_download_items()
        .iter()
        .filter(|item| item.running || item.can_play)
        .filter_map(|item| Some((state.jobs.get(item.id.as_str())?.clone(), (if item.can_play { 1. } else { item.progress }, item.running))))
        .collect()
}

/// The button of the season that is on the page.
pub fn show(ui: &MainWindow) {
    if !ui.get_show_details() || !ui.get_detail_is_series() {
        return;
    }
    let episodes = episodes(ui);
    let ids: Vec<&str> = episodes.iter().map(|episode| episode.id.as_str()).collect();
    let (mut what, part) = standing(&ids, &parts(ui));
    if ids.first().is_some_and(|first| state().looking.as_deref() == Some(first)) {
        what = 1;
    } else if ids.is_empty() {
        what = -1;
    }
    if ui.get_season_state() != what {
        ui.set_season_state(what);
    }
    if (ui.get_season_part() - part).abs() > 0.001 {
        ui.set_season_part(part);
    }
}

struct Found {
    link: String,
    group: Option<String>,
    height: Option<u16>,
}

/// The best source that isn't larger than wanted: one that is ready and a file on the web before one that isn't, and one
/// like the last episode's before others.
fn best(streams: Vec<(Stream, String)>, most: u16, like: Option<&Found>, mode: stream_ranking::RankingMode, link: impl Fn(&Stream) -> Option<String>) -> Option<Found> {
    let inputs = streams.iter().enumerate().map(|(i, (stream, addon))| {
        let (name, text) = (stream.name.clone().unwrap_or_default(), stream.description.clone().unwrap_or_default());
        stream_ranking::RankInput {
            id: i.to_string(),
            size_bytes: stream.behavior_hints.video_size.or_else(|| stream_ranking::parse_size_bytes_from_text(&text)),
            seeders: stream_ranking::parse_seeders_from_text(&text).or_else(|| stream_ranking::parse_seeders_from_text(&name)),
            name,
            description: text,
            addon: addon.clone(),
            original_index: i,
            debrid: None,
        }
    });
    let mut fitting: Vec<_> = stream_ranking::rank_streams(inputs, mode, false)
        .into_iter()
        .filter_map(|ranked| {
            let (stream, _) = streams.get(ranked.input.id.parse::<usize>().ok()?)?;
            let read = stream_badges::read(&ranked.input.name, &ranked.input.description, stream.behavior_hints.filename.as_deref().unwrap_or_default(), ranked.input.size_bytes);
            let link = link(stream).filter(|_| !read.plain)?;
            let far = match read.state {
                Kind::Ready | Kind::Web => 0,
                Kind::Unknown if stream.url_is_web() => 0,
                Kind::Unknown | Kind::Usenet => 1,
                Kind::Waiting | Kind::Peers => 2,
            };
            Some((far, ranked, link))
        })
        .collect();
    let height = |ranked: &stream_ranking::RankedStream| ranked.parsed.quality_height.unwrap_or(0);
    // Nothing that small: then the smallest there is.
    if !fitting.iter().any(|(_, ranked, _)| height(ranked) <= most) {
        let least = fitting.iter().map(|(_, ranked, _)| height(ranked)).min()?;
        fitting.retain(|(_, ranked, _)| height(ranked) == least);
    } else {
        fitting.retain(|(_, ranked, _)| height(ranked) <= most);
    }
    let same = |ranked: &stream_ranking::RankedStream| like.is_some_and(|like| like.group.is_some() && like.group == ranked.parsed.release_group && like.height == ranked.parsed.quality_height);
    let tall = fitting.iter().map(|(far, ranked, _)| (*far, height(ranked))).min_by_key(|(far, height)| (*far, std::cmp::Reverse(*height)))?;
    let place = fitting
        .iter()
        .position(|(far, ranked, _)| *far == tall.0 && same(ranked))
        // (A certain size was asked for: then that one, and not the best of all smaller ones.)
        .or_else(|| (most < 4320).then(|| fitting.iter().position(|(far, ranked, _)| (*far, height(ranked)) == tall)).flatten())
        .or_else(|| fitting.iter().position(|(far, ..)| *far == tall.0))?;
    let (_, ranked, link) = fitting.swap_remove(place);
    Some(Found { link, group: ranked.parsed.release_group, height: ranked.parsed.quality_height })
}

trait OnTheWeb {
    fn url_is_web(&self) -> bool;
}
impl OnTheWeb for Stream {
    fn url_is_web(&self) -> bool {
        matches!(&self.source, stremio_core::types::resource::StreamSource::Url { url } if matches!(url.scheme(), "http" | "https"))
    }
}

async fn sources(client: &reqwest::Client, addons: &[Descriptor], episode: &str) -> Vec<(Stream, String)> {
    let path = ResourcePath { resource: "stream".to_owned(), r#type: "series".to_owned(), id: episode.to_owned(), extra: Vec::new() };
    let asked = addons.iter().filter(|addon| addon.manifest.is_resource_supported(&path)).filter_map(|addon| {
        let base = addon.transport_url.as_str().strip_suffix("/manifest.json")?;
        let link = format!("{base}/stream/series/{}.json", crate::models::live::part(episode));
        let name = addon.manifest.name.clone();
        Some(async move {
            let answer: serde_json::Value = client.get(link).send().await.ok()?.json().await.ok()?;
            let streams = answer["streams"].as_array()?.iter().filter_map(|stream| serde_json::from_value::<Stream>(stream.clone()).ok());
            Some(streams.map(|stream| (stream, name.clone())).collect::<Vec<_>>())
        })
    });
    futures::future::join_all(asked).await.into_iter().flatten().flatten().collect()
}

pub fn setup(ui: &MainWindow, runtime: &App, manager: &Arc<DownloadManager>, selections: &Arc<PlaybackSelections>) {
    let weak = ui.as_weak();
    ui.on_season_seen({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                show(&ui);
            }
            if !state().read {
                let weak = weak.clone();
                tokio::spawn(async move {
                    read().await;
                    let _ = weak.upgrade_in_event_loop(|ui| show(&ui));
                });
            }
        }
    });
    ui.on_season_stop({
        let (weak, manager) = (weak.clone(), manager.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let ids: Vec<String> = episodes(&ui).into_iter().map(|episode| episode.id).collect();
            let running: Vec<String> = {
                let mut state = state();
                state.looking = None;
                state.turn += 1;
                ui.get_download_items().iter().filter(|item| item.running && state.jobs.get(item.id.as_str()).is_some_and(|id| ids.contains(id))).map(|item| item.id.to_string()).collect()
            };
            show(&ui);
            let (weak, manager) = (weak.clone(), manager.clone());
            tokio::spawn(async move {
                for job in running {
                    let _ = manager.cancel(&job).await;
                }
                crate::downloads::project_active_profile(weak).await;
            });
        }
    });
    let (runtime, manager, selections) = (runtime.clone(), manager.clone(), selections.clone());
    ui.on_season_download(move |most| {
        let Some(ui) = weak.upgrade() else { return };
        let there = parts(&ui);
        let all = episodes(&ui);
        let Some(first) = all.first().map(|episode| episode.id.clone()) else { return };
        let wanted: Vec<Episode> = all.into_iter().filter(|episode| !there.contains_key(&episode.id)).collect();
        let name = ui.get_detail_title().to_string();
        let turn = {
            let mut state = state();
            state.looking = Some(first.clone());
            state.turn += 1;
            state.turn
        };
        show(&ui);
        let most = u16::try_from(most).unwrap_or(4320);
        let (weak, runtime, manager, mode) = (weak.clone(), runtime.clone(), manager.clone(), selections.ranking_mode());
        tokio::spawn(async move {
            let Some((addons, settings, server)) =
                runtime.model().ok().map(|model| (model.ctx.profile.addons.clone(), model.ctx.profile.settings.clone(), model.streaming_server.base_url.clone()))
            else {
                return;
            };
            let client = reqwest::Client::builder().timeout(PATIENCE).build().unwrap_or_default();
            read().await;
            let (mut last, mut missing): (Option<Found>, usize) = (None, 0);
            for episode in &wanted {
                if state().turn != turn {
                    return;
                }
                let streams = sources(&client, &addons, &episode.id).await;
                let link = |stream: &Stream| StreamDeepLinks::from((stream, server.as_ref(), &settings)).external_player.download;
                let Some(found) = best(streams, most, last.as_ref(), mode, link) else {
                    missing += 1;
                    continue;
                };
                if state().turn != turn {
                    return;
                }
                let title = match episode.title.as_str() {
                    "" => format!("{name} S{}E{}", episode.season, episode.number),
                    own => format!("{name} S{}E{} - {own}", episode.season, episode.number),
                };
                let Ok(local) = profiles::active_profile_id().await else { return };
                let file = crate::callbacks::download_filename(&title, &found.link);
                let source = DownloadSource { url: found.link.clone(), headers: Vec::new(), kind: DownloadSourceKind::DirectHttp };
                match manager.enqueue(local.as_str(), &title, &file, crate::paths::get().downloads(), source).await {
                    Ok(job) => {
                        state().jobs.insert(job.id, episode.id.clone());
                        keep().await;
                        crate::downloads::project_active_profile(weak.clone()).await;
                    }
                    Err(error) => {
                        tracing::warn!(%error, "an episode couldn’t be put in the line");
                        missing += 1;
                    }
                }
                last = Some(found);
            }
            let whole = wanted.len();
            tracing::info!(episodes = whole, missing, "a season is being downloaded");
            {
                let mut state = state();
                if state.turn == turn {
                    state.looking = None;
                }
            }
            let _ = weak.upgrade_in_event_loop(move |ui| {
                show(&ui);
                if missing > 0 {
                    ui.set_notice(if missing == whole { "None of your addons has a file for this season.".into() } else { format!("{missing} of {whole} episodes weren’t found.").into() });
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(name: &str, link: &str) -> (Stream, String) {
        (serde_json::from_value(serde_json::json!({"name": name, "description": "Show.S01E01.WEB-DL.x264-GRP", "url": link})).unwrap(), "add-on".to_owned())
    }
    fn link(stream: &Stream) -> Option<String> {
        match &stream.source {
            stremio_core::types::resource::StreamSource::Url { url } => Some(url.to_string()),
            _ => None,
        }
    }

    #[test]
    fn takes_the_quality_that_was_asked_for() {
        let all = || vec![stream("2160p", "https://x/4k.mkv"), stream("720p", "https://x/small.mkv"), stream("1080p", "https://x/hd.mkv")];
        let of = |most| best(all(), most, None, Default::default(), link).unwrap().link;
        assert_eq!((of(4320).as_str(), of(1080).as_str(), of(720).as_str()), ("https://x/4k.mkv", "https://x/hd.mkv", "https://x/small.mkv"));
        assert_eq!(of(480), "https://x/small.mkv");
        assert!(best(vec![], 1080, None, Default::default(), link).is_none());
    }

    #[test]
    fn a_season_stands_where_its_episodes_do() {
        let parts = |all: &[(&str, f32, bool)]| all.iter().map(|(id, part, running)| ((*id).to_owned(), (*part, *running))).collect::<HashMap<_, _>>();
        assert_eq!(standing(&["a", "b"], &parts(&[])), (0, 0.));
        assert_eq!(standing(&["a", "b"], &parts(&[("a", 1., false), ("b", 0.5, true)])), (2, 0.75));
        assert_eq!(standing(&["a", "b"], &parts(&[("a", 1., false)])), (0, 0.));
        assert_eq!(standing(&["a", "b"], &parts(&[("a", 1., false), ("b", 1., false)])), (3, 1.));
    }
}
