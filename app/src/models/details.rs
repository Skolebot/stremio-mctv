use crate::image_cache::{self, Size};
use crate::models::{Fingerprint, SyncFingerprint};
use crate::{
    AppModel, AppModelField, DetailsPresentation, EpisodeItem, MainWindow, NavigationController,
};
use core_env::DesktopEnv;
use slint::ComponentHandle;
use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};
use stremio_core::{
    models::{
        common::Loadable,
        meta_details::{MetaDetails, Selected as DetailsSelected},
    },
    runtime::{
        Env, Runtime, RuntimeAction,
        msg::{Action, ActionCtx, ActionLoad, ActionMetaDetails},
    },
    types::{
        addon::ResourcePath,
        library::LibraryItem,
        resource::{MetaItem, MetaItemPreview, Video},
    },
};

// Thread-safe caches to track season/episode indexes locally
static ACTIVE_SEASON: OnceLock<Mutex<i32>> = OnceLock::new();
static ACTIVE_EPISODE_IDX: OnceLock<Mutex<usize>> = OnceLock::new();
static EPISODE_SEARCH_QUERY: OnceLock<Mutex<String>> = OnceLock::new();
static LAST_LOADED_ID: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static PENDING_SEASON_SELECTION_ID: OnceLock<Mutex<Option<String>>> = OnceLock::new();
thread_local! {
    static LAST_SYNCED_EPISODES: std::cell::Cell<Option<SyncFingerprint>> = const { std::cell::Cell::new(None) };
}

fn get_active_season() -> &'static Mutex<i32> {
    ACTIVE_SEASON.get_or_init(|| Mutex::new(1))
}

fn get_active_episode_idx() -> &'static Mutex<usize> {
    ACTIVE_EPISODE_IDX.get_or_init(|| Mutex::new(0))
}

fn get_search_query() -> &'static Mutex<String> {
    EPISODE_SEARCH_QUERY.get_or_init(|| Mutex::new(String::new()))
}

fn selected_details_are_ready(model: &AppModel, id: &str) -> bool {
    model
        .meta_details
        .selected
        .as_ref()
        .is_some_and(|selected| selected.meta_path.id == id)
        && model.meta_details.meta_items.iter().any(|resource| {
            matches!(
                &resource.content,
                Some(Loadable::Ready(item)) if item.preview.id == id
            )
        })
}

/// Opens the full details route and immediately reprojects a matching cached
/// selection. Core may intentionally emit no state change for a cached reload,
/// so every navigation entry point must use this instead of waiting for an
/// event that may never arrive.
pub fn open_details_route(
    ui: &MainWindow,
    rt: &Arc<Runtime<DesktopEnv, AppModel>>,
    navigation: &NavigationController,
    id: &str,
) {
    *PENDING_SEASON_SELECTION_ID
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(id.to_owned());
    navigation.dispatch_and_project(
        ui,
        crate::NavigationIntent::OpenDetails {
            media_id: id.to_owned(),
        },
    );
    show_page(ui, rt, navigation, id);
}

/// After Back or Forward: the title that is on top now, if Core holds another one.
pub fn show_again(
    ui: &MainWindow,
    rt: &Arc<Runtime<DesktopEnv, AppModel>>,
    navigation: &NavigationController,
) {
    let snapshot = navigation.snapshot();
    let Some(id) = snapshot.open_title().filter(|_| !snapshot.show_player()) else {
        return;
    };
    let held = rt.model().ok().is_some_and(|model| {
        model.meta_details.selected.as_ref().is_some_and(|selected| selected.meta_path.id == id)
    });
    if held {
        return;
    }
    *PENDING_SEASON_SELECTION_ID
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(id.to_owned());
    show_page(ui, rt, navigation, id);
    let kind = kinds().get(id).cloned();
    load_meta_details_for_video(rt, id.to_owned(), kind, None);
}

/// What kind of title each page was opened for.
fn kinds() -> std::sync::MutexGuard<'static, HashMap<String, String>> {
    static KINDS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    KINDS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Another title's page takes this one's place, without going anywhere: under the player, when the channel is changed.
pub fn instead(ui: &MainWindow, rt: &Arc<Runtime<DesktopEnv, AppModel>>, navigation: &NavigationController, id: &str, kind: &str, video: Option<&str>) {
    navigation.instead(id);
    show_page(ui, rt, navigation, id);
    load_meta_details_for_video(rt, id.to_owned(), Some(kind.to_owned()), Some(video.unwrap_or(id).to_owned()));
    // (What is there of the channel itself isn't the programme's.)
    if video.is_some() {
        ui.set_stream_links_for("".into());
    }
    // (A page that becomes another title's puts away what it was at: first that, then this.)
    let (weak, id) = (ui.as_weak(), id.to_owned());
    slint::Timer::single_shot(std::time::Duration::from_millis(40), move || {
        if let Some(ui) = weak.upgrade().filter(|ui| ui.get_detail_id() == id.as_str()) {
            ui.set_detail_asked(true);
        }
    });
}

fn show_page(
    ui: &MainWindow,
    rt: &Arc<Runtime<DesktopEnv, AppModel>>,
    navigation: &NavigationController,
    id: &str,
) {
    ui.set_detail_id(id.into());
    crate::friends::title(ui, id);
    ui.set_detail_asked(false);
    ui.set_details_failed(false);
    ui.set_details_partial(false);
    let ready = rt.model().ok().is_some_and(|model| {
        ui.set_stream_links_for(sources_of(&model.meta_details, id).into());
        let is_in_library = model
            .ctx
            .library
            .items
            .get(id)
            .is_some_and(|item| !item.removed);
        if !selected_details_are_ready(&model, id) {
            return show_known(ui, &model, id, is_in_library);
        }
        sync(
            ui,
            &model.meta_details,
            is_in_library,
            &ui.as_weak(),
            rt,
            navigation,
        );
        true
    });
    ui.set_details_loading(!ready);
}

pub fn load_meta_details_for_video(
    rt: &Arc<Runtime<DesktopEnv, AppModel>>,
    id: String,
    media_type: Option<String>,
    video_id: Option<String>,
) {
    let r_type = match media_type.filter(|value| !value.is_empty()) {
        Some(media_type) => media_type,
        None => {
            let model = rt.model().expect("model read failed");
            model
                .discover
                .selected
                .as_ref()
                .map(|selected| selected.request.path.r#type.clone())
                .unwrap_or_else(|| "movie".to_string())
        }
    };

    kinds().insert(id.clone(), r_type.clone());
    // (A channel is what plays itself: its programmes have no sources of their own.)
    let video_id = video_id.or_else(|| (r_type == "tv").then(|| id.clone()));

    let meta_path = ResourcePath {
        resource: "meta".to_string(),
        r#type: r_type.clone(),
        id: id.clone(),
        extra: vec![],
    };

    rt.dispatch(RuntimeAction {
        field: None,
        action: Action::Load(ActionLoad::MetaDetails(details_selection(
            meta_path, video_id,
        ))),
    });
}

/// Match the web adapter's details route contract: an explicit video opens
/// that video's streams, while a metadata-only route lets Core select the
/// appropriate video after the metadata response arrives.
fn details_selection(meta_path: ResourcePath, video_id: Option<String>) -> DetailsSelected {
    let stream_path = video_id
        .filter(|value| !value.is_empty())
        .map(|id| ResourcePath {
            resource: "stream".to_owned(),
            r#type: meta_path.r#type.clone(),
            id,
            extra: vec![],
        });

    DetailsSelected {
        meta_path,
        stream_path,
        guess_stream: true,
    }
}

/// Asks the add-ons for an episode's sources while the pointer is still on its
/// way to a click. The answers wait in `core_env`'s memory for Core to ask.
fn warm_sources(runtime: &Arc<Runtime<DesktopEnv, AppModel>>, video_id: &str) {
    let Ok(model) = runtime.model() else { return };
    let Some(selected) = model.meta_details.selected.as_ref() else {
        return;
    };
    let path = ResourcePath {
        resource: "stream".to_owned(),
        r#type: selected.meta_path.r#type.clone(),
        id: video_id.to_owned(),
        extra: vec![],
    };
    ask_addons(&model, &path);
}

/// The same for a title's own page, while the pointer is on its poster. These
/// answers are kept on disk, so it asks each add-on once in a while at most.
pub(crate) fn warm_title(runtime: &Arc<Runtime<DesktopEnv, AppModel>>, id: &str, kind: &str) {
    let Ok(model) = runtime.model() else { return };
    let path = ResourcePath {
        resource: "meta".to_owned(),
        r#type: kind.to_owned(),
        id: id.to_owned(),
        extra: vec![],
    };
    ask_addons(&model, &path);
}

fn ask_addons(model: &AppModel, path: &ResourcePath) {
    for addon in &model.ctx.profile.addons {
        if addon.manifest.is_resource_supported(path) {
            let asked = <DesktopEnv as Env>::addon_transport(&addon.transport_url).resource(path);
            tokio::spawn(async move {
                let _ = asked.await;
            });
        }
    }
}

pub fn setup(
    ui: &MainWindow,
    runtime: &Arc<Runtime<DesktopEnv, AppModel>>,
    navigation: &NavigationController,
) {
    let ui_weak = ui.as_weak();

    // Toggle library callback (Add / Remove)
    ui.on_details_toggle_library({
        let runtime = runtime.clone();
        move || {
            let rt = runtime.clone();
            tokio::spawn(async move {
                let model = rt.model().expect("model read failed");
                if let Some(selected) = &model.meta_details.selected {
                    let id = selected.meta_path.id.clone();
                    // Find preview
                    let mut meta_preview = None;
                    for resource in &model.meta_details.meta_items {
                        if let Some(Loadable::Ready(meta_item)) = &resource.content
                            && meta_item.preview.id == id
                        {
                            meta_preview = Some(meta_item.preview.clone());
                            break;
                        }
                    }

                    let is_in_library = model
                        .ctx
                        .library
                        .items
                        .get(&id)
                        .map(|item| !item.removed)
                        .unwrap_or(false);
                    drop(model);

                    if is_in_library {
                        rt.dispatch(RuntimeAction {
                            field: None,
                            action: Action::Ctx(ActionCtx::RemoveFromLibrary(id)),
                        });
                    } else if let Some(preview) = meta_preview {
                        rt.dispatch(RuntimeAction {
                            field: None,
                            action: Action::Ctx(ActionCtx::AddToLibrary(preview)),
                        });
                    }
                }
            });
        }
    });

    ui.on_details_toggle_watched({
        let runtime = runtime.clone();
        move || {
            let is_watched = runtime
                .model()
                .ok()
                .and_then(|model| model.meta_details.library_item.clone())
                .map(|item| item.watched())
                .unwrap_or(false);
            runtime.dispatch(RuntimeAction {
                field: None,
                action: Action::MetaDetails(ActionMetaDetails::MarkAsWatched(!is_watched)),
            });
        }
    });

    ui.on_details_notifications_changed({
        let runtime = runtime.clone();
        move |enabled| {
            let item_id = runtime.model().ok().and_then(|model| {
                model
                    .meta_details
                    .library_item
                    .as_ref()
                    .map(|item| item.id.clone())
            });
            if let Some(item_id) = item_id {
                runtime.dispatch(RuntimeAction {
                    field: None,
                    action: Action::Ctx(ActionCtx::ToggleLibraryItemNotifications(
                        item_id, !enabled,
                    )),
                });
            }
        }
    });

    ui.on_details_retry({
        let runtime = runtime.clone();
        let ui_weak = ui_weak.clone();
        move || {
            let path = runtime.model().ok().and_then(|model| {
                model.meta_details.selected.as_ref().map(|selected| selected.meta_path.clone())
            });
            let Some(path) = path else { return };
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_details_failed(false);
                ui.set_details_loading(!ui.get_details_partial());
            }
            // (The same request twice is no request to Core: it has to let go of it first.)
            runtime.dispatch(RuntimeAction {
                field: Some(AppModelField::MetaDetails),
                action: Action::Unload,
            });
            load_meta_details_for_video(&runtime, path.id, Some(path.r#type), None);
        }
    });

    // From the beginning, please.
    ui.on_details_rewind({
        let runtime = runtime.clone();
        move || {
            let id = runtime.model().ok().and_then(|model| {
                model.meta_details.selected.as_ref().map(|selected| selected.meta_path.id.clone())
            });
            if let Some(id) = id {
                runtime.dispatch(RuntimeAction {
                    field: None,
                    action: Action::Ctx(ActionCtx::RewindLibraryItem(id)),
                });
            }
        }
    });

    // Season changed callback
    ui.on_details_season_changed({
        let runtime = runtime.clone();
        let ui_weak = ui_weak.clone();
        let navigation = navigation.clone();
        move |season| {
            if let Ok(mut s) = get_active_season().lock() {
                *s = season;
            }
            if let Ok(mut ep) = get_active_episode_idx().lock() {
                *ep = 0;
            } // reset episode

            // Season selection only changes the videos list in the web client.
            // Reproject immediately so cached metadata still refreshes episode
            // thumbnails; streams are requested only after an episode click.
            if let Some(ui) = ui_weak.upgrade()
                && let Ok(model) = runtime.model()
            {
                let is_in_library = model
                    .meta_details
                    .selected
                    .as_ref()
                    .is_some_and(|selected| {
                        model
                            .ctx
                            .library
                            .items
                            .get(&selected.meta_path.id)
                            .is_some_and(|item| !item.removed)
                    });
                sync(
                    &ui,
                    &model.meta_details,
                    is_in_library,
                    &ui_weak,
                    &runtime,
                    &navigation,
                );
            }
        }
    });

    ui.on_details_season_step({
        let runtime = runtime.clone();
        let ui_weak = ui_weak.clone();
        move |direction| {
            let seasons =
                runtime.model().ok().and_then(|model| {
                    let selected_id = model
                        .meta_details
                        .selected
                        .as_ref()
                        .map(|selected| selected.meta_path.id.as_str())?;
                    model.meta_details.meta_items.iter().find_map(|resource| {
                        match &resource.content {
                            Some(Loadable::Ready(meta)) if meta.preview.id == selected_id => {
                                Some(ordered_series_seasons(meta))
                            }
                            _ => None,
                        }
                    })
                });
            let Some(seasons) = seasons else {
                return;
            };
            let current = *get_active_season()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let season = adjacent_series_season(&seasons, current, direction);
            if season != current
                && let Some(ui) = ui_weak.upgrade()
            {
                ui.set_detail_active_season(season);
                ui.invoke_details_season_changed(season);
            }
        }
    });

    // Episode changed callback
    ui.on_details_episode_changed({
        let runtime = runtime.clone();
        move |episode_idx, video_id| {
            if let Ok(mut ep) = get_active_episode_idx().lock() {
                *ep = episode_idx as usize;
            }

            let rt = runtime.clone();
            let video_id = video_id.to_string();
            tokio::spawn(async move {
                reload_stream_for_video(&rt, video_id);
            });
        }
    });

    ui.on_details_episode_soon({
        let runtime = runtime.clone();
        move |video_id| warm_sources(&runtime, video_id.as_str())
    });

    ui.on_details_manual_episode_selected({
        let runtime = runtime.clone();
        move |season, episode| {
            if episode < 1 || season < 0 {
                return;
            }
            let video_id = runtime.model().ok().and_then(|model| {
                let selected = model.meta_details.selected.as_ref()?;
                let ready_meta = model.meta_details.meta_items.iter().find_map(|resource| {
                    match &resource.content {
                        Some(Loadable::Ready(meta)) if meta.preview.id == selected.meta_path.id => {
                            Some(meta)
                        }
                        _ => None,
                    }
                });
                ready_meta
                    .and_then(|meta| {
                        meta.videos.iter().find_map(|video| {
                            video.series_info.as_ref().and_then(|info| {
                                (info.season as i32 == season && info.episode as i32 == episode)
                                    .then(|| video.id.clone())
                            })
                        })
                    })
                    .or_else(|| Some(format!("{}:{season}:{episode}", selected.meta_path.id)))
            });
            if let Some(video_id) = video_id {
                reload_stream_for_video(&runtime, video_id);
            }
        }
    });

    // Search query changed callback
    ui.on_details_episode_search_changed({
        let runtime = runtime.clone();
        let ui_weak = ui_weak.clone();
        let navigation = navigation.clone();
        move |q| {
            if let Ok(mut query) = get_search_query().lock() {
                *query = q.to_string();
            }
            // Trigger sync to update the filtered list
            if let Some(ui) = ui_weak.upgrade()
                && let Ok(model) = runtime.model()
            {
                let ui_sync = ui_weak.clone();
                let rt_sync = runtime.clone();
                let is_in_library = model
                    .meta_details
                    .selected
                    .as_ref()
                    .is_some_and(|selected| {
                        model
                            .ctx
                            .library
                            .items
                            .get(&selected.meta_path.id)
                            .is_some_and(|item| !item.removed)
                    });
                sync(
                    &ui,
                    &model.meta_details,
                    is_in_library,
                    &ui_sync,
                    &rt_sync,
                    &navigation,
                );
            }
        }
    });

    // Toggle episode watched callback
    ui.on_details_toggle_episode_watched({
        let runtime = runtime.clone();
        move |video_id| {
            let rt = runtime.clone();
            let video_id = video_id.to_string();
            tokio::spawn(async move {
                let model = rt.model().expect("model read failed");

                // Find the video details
                let mut target_video = None;
                for resource in &model.meta_details.meta_items {
                    if let Some(Loadable::Ready(meta_item)) = &resource.content
                        && let Some(v) = meta_item.videos.iter().find(|video| video.id == video_id)
                    {
                        target_video = Some(v.clone());
                        break;
                    }
                }

                if let Some(video) = target_video {
                    let is_watched = model
                        .meta_details
                        .watched
                        .as_ref()
                        .map(|watched| watched.get_video(&video.id))
                        .unwrap_or(false);
                    drop(model);

                    // Dispatch toggle watched action
                    rt.dispatch(RuntimeAction {
                        field: None,
                        action: Action::MetaDetails(ActionMetaDetails::MarkVideoAsWatched(
                            video,
                            !is_watched,
                        )),
                    });
                }
            });
        }
    });

    // Toggle season watched callback
    ui.on_details_toggle_season_watched({
        let runtime = runtime.clone();
        move |season| {
            let rt = runtime.clone();
            tokio::spawn(async move {
                let model = rt.model().expect("model read failed");
                let all_watched = model.meta_details.selected.as_ref().and_then(|selected| {
                    let meta =
                        model.meta_details.meta_items.iter().find_map(
                            |resource| match &resource.content {
                                Some(Loadable::Ready(item))
                                    if item.preview.id == selected.meta_path.id =>
                                {
                                    Some(item)
                                }
                                _ => None,
                            },
                        )?;
                    let is_target_season = |video: &&Video| {
                        video
                            .series_info
                            .as_ref()
                            .is_some_and(|info| info.season as i32 == season)
                    };
                    let has_videos = meta.videos.iter().any(|video| is_target_season(&video));
                    has_videos.then(|| {
                        model.meta_details.watched.as_ref().is_some_and(|watched| {
                            meta.videos
                                .iter()
                                .filter(is_target_season)
                                .all(|video| watched.get_video(&video.id))
                        })
                    })
                });
                drop(model);

                if let Some(all_watched) = all_watched {
                    rt.dispatch(RuntimeAction {
                        field: None,
                        action: Action::MetaDetails(ActionMetaDetails::MarkSeasonAsWatched(
                            season as u32,
                            !all_watched,
                        )),
                    });
                }
            });
        }
    });

    ui.on_details_share_copy({
        let ui_weak = ui.as_weak();
        move |share_url| {
            let copied = arboard::Clipboard::new()
                .and_then(|mut clipboard| clipboard.set_text(share_url.to_string()));
            if let Err(error) = &copied {
                tracing::warn!(%error, "failed to copy details share link");
            }
            let Some(ui) = ui_weak.upgrade() else { return };
            if copied.is_ok() {
                crate::callbacks::good_news(&ui, "Link copied");
            } else {
                ui.set_notice("The link couldn’t be copied".into());
            }
        }
    });

    ui.on_details_share_social(|platform, share_url| {
        let base = match platform.as_str() {
            "facebook" => "https://www.facebook.com/sharer/sharer.php",
            "x" => "https://twitter.com/intent/tweet",
            "reddit" => "https://www.reddit.com/submit",
            _ => return,
        };
        let Ok(mut url) = url::Url::parse(base) else {
            return;
        };
        url.query_pairs_mut().append_pair("url", share_url.as_str());
        if let Err(error) = open::that(url.as_str()) {
            tracing::warn!(%error, %platform, "failed to open details share URL");
        }
    });
}

fn reload_stream_for_video(rt: &Arc<Runtime<DesktopEnv, AppModel>>, video_id: String) {
    let model = rt.model().expect("model read failed");
    let meta_path = model
        .meta_details
        .selected
        .as_ref()
        .map(|selected| selected.meta_path.clone())
        .or_else(|| {
            let selected = model.player.selected.as_ref()?;
            let meta_request = selected.meta_request.as_ref()?;
            Some(meta_request.path.clone())
        })
        .or_else(|| {
            let meta_item = model.player.meta_item.as_ref()?.content.as_ref()?.ready()?;
            Some(ResourcePath {
                resource: "meta".to_string(),
                r#type: meta_item.preview.r#type.clone(),
                id: meta_item.preview.id.clone(),
                extra: Vec::new(),
            })
        });
    drop(model);

    if let Some(meta_path) = meta_path {
        rt.dispatch(RuntimeAction {
            field: None,
            action: Action::Load(ActionLoad::MetaDetails(details_selection(
                meta_path,
                Some(video_id),
            ))),
        });
    }
}

pub(crate) fn ordered_series_seasons(meta: &MetaItem) -> Vec<i32> {
    let mut seasons = meta
        .videos
        .iter()
        .filter_map(|video| video.series_info.as_ref().map(|info| info.season as i32))
        .collect::<Vec<_>>();
    seasons.sort_unstable_by_key(|season| if *season == 0 { i32::MAX } else { *season });
    seasons.dedup();
    seasons
}

pub(crate) fn adjacent_series_season(seasons: &[i32], current: i32, direction: i32) -> i32 {
    let current_index = seasons
        .iter()
        .position(|season| *season == current)
        .unwrap_or_default();
    let next_index = if direction < 0 {
        current_index.saturating_sub(1)
    } else {
        (current_index + 1).min(seasons.len().saturating_sub(1))
    };
    seasons.get(next_index).copied().unwrap_or(current)
}

fn preferred_series_season(seasons: &[i32], resumed_season: Option<i32>) -> Option<i32> {
    resumed_season
        .filter(|season| *season != 0 && seasons.contains(season))
        .or_else(|| seasons.iter().copied().find(|season| *season != 0))
        .or_else(|| seasons.first().copied())
}

pub(crate) fn series_videos(meta: &MetaItem, season: i32) -> Vec<&Video> {
    let mut videos = meta
        .videos
        .iter()
        .filter(|video| {
            video
                .series_info
                .as_ref()
                .is_some_and(|info| info.season as i32 == season)
        })
        .collect::<Vec<_>>();
    videos.sort_unstable_by(|left, right| {
        left.series_info
            .as_ref()
            .map(|info| info.episode)
            .unwrap_or_default()
            .cmp(
                &right
                    .series_info
                    .as_ref()
                    .map(|info| info.episode)
                    .unwrap_or_default(),
            )
            .then_with(|| left.id.cmp(&right.id))
    });
    videos
}

fn sync_series_details(ui: &MainWindow, meta_item: Option<&MetaItem>, episodes: &[&Video]) {
    let is_series = ui.get_detail_is_series();
    if is_series && let Some(meta) = meta_item {
        // Get available seasons
        let seasons = ordered_series_seasons(meta);

        let slint_seasons: Vec<i32> = seasons.clone();
        let seasons_model = slint::VecModel::from(slint_seasons);
        ui.set_detail_seasons(slint::ModelRc::new(seasons_model));

        // Default to season 1 if active season not found in list
        let active_season = {
            let mut s = get_active_season()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !seasons.contains(&*s) && !seasons.is_empty() {
                *s = seasons[0];
            }
            *s
        };
        ui.set_detail_active_season(active_season);

        let episode_names: Vec<slint::SharedString> = episodes
            .iter()
            .map(|v| {
                let ep_num = v.series_info.as_ref().map(|info| info.episode).unwrap_or(0);
                slint::SharedString::from(format!("Episode {}: {}", ep_num, v.title))
            })
            .collect();

        let ep_names_model = slint::VecModel::from(episode_names);
        ui.set_detail_episode_names(slint::ModelRc::new(ep_names_model));

        let active_episode_idx = {
            let mut ep = get_active_episode_idx()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if *ep >= episodes.len() {
                *ep = 0;
            }
            *ep
        };
        ui.set_detail_active_episode_idx(active_episode_idx as i32);
    }
}

/// Whose sources the model holds for this title: an episode's id, or the movie's.
pub(crate) fn sources_of(details: &MetaDetails, id: &str) -> String {
    details
        .selected
        .as_ref()
        .filter(|selected| selected.meta_path.id == id)
        .and_then(|selected| selected.stream_path.as_ref())
        .map(|path| path.id.clone())
        .unwrap_or_default()
}

/// Whether Play goes on in the middle: `next` is the episode it would play, none
/// for a movie.
fn is_resumed(item: Option<&LibraryItem>, next: Option<&str>) -> bool {
    item.is_some_and(|item| {
        item.state.time_offset > 0 && next.is_none_or(|next| item.state.video_id.as_deref() == Some(next))
    })
}

/// The episode Play goes on with: the one being watched, else the first new one
/// after the last one seen, else any that hasn't been seen, else the first.
fn next_up(episodes: &[EpisodeItem], resumed: Option<&str>) -> usize {
    let open = |episode: &EpisodeItem| !episode.is_watched && !episode.is_upcoming;
    let after = episodes
        .iter()
        .rposition(|episode| episode.is_watched)
        .map_or(0, |last| last + 1);
    episodes
        .iter()
        .position(|episode| open(episode) && Some(episode.id.as_str()) == resumed)
        .or_else(|| (after..episodes.len()).find(|index| open(&episodes[*index])))
        .or_else(|| episodes.iter().position(open))
        .unwrap_or_default()
}

fn category_matches(category: &str, candidates: &[&str]) -> bool {
    candidates
        .iter()
        .any(|candidate| category.eq_ignore_ascii_case(candidate))
}

/// The first letters of a person's first and last name.
fn initials(names: &[slint::SharedString]) -> slint::ModelRc<slint::SharedString> {
    let letters = names
        .iter()
        .map(|name| {
            let mut words = name.split_whitespace().filter_map(|word| word.chars().next());
            let first = words.next();
            first
                .into_iter()
                .chain(words.next_back())
                .flat_map(char::to_uppercase)
                .collect::<String>()
                .into()
        })
        .collect::<Vec<_>>();
    slint::ModelRc::new(slint::VecModel::from(letters))
}

fn projected_links(preview: &MetaItemPreview, categories: &[&str]) -> Vec<slint::SharedString> {
    preview
        .links
        .iter()
        .filter(|link| category_matches(&link.category, categories))
        .map(|link| slint::SharedString::from(&link.name))
        .collect()
}

/// What a title's page says about it, apart from its episodes and its sources.
#[derive(Default)]
struct Facts<'a> {
    title: Cow<'a, str>,
    description: &'a str,
    year: Cow<'a, str>,
    runtime: &'a str,
    rating: &'a str,
    poster: &'a str,
    logo: Cow<'a, str>,
    background: Cow<'a, str>,
    has_trailer: bool,
    genres: Vec<slint::SharedString>,
    cast: Vec<slint::SharedString>,
    directors: Vec<slint::SharedString>,
}

pub fn put_background(ui: &MainWindow, background: &str) {
    // The full-size picture where there is one, and the usual one until it's there.
    let sharp = super::board::sharper(background).unwrap_or_default();
    let picture = image_cache::wanted(Size::Full, &sharp);
    ui.set_detail_background(if picture.size().width > 0 {
        picture
    } else {
        image_cache::wanted(Size::Full, background)
    });
    ui.set_detail_background_url(background.into());
    ui.set_detail_background_sharp_url(sharp.into());
}

impl<'a> Facts<'a> {
    /// A channel's sign is its sign, not a picture: behind it is what is on now.
    fn of_channel(mut self, id: &str) -> Self {
        if self.logo.is_empty() {
            self.logo = self.poster.into();
        }
        if let Some(picture) = super::channel::backdrop(id) {
            self.background = picture.into();
        } else if self.background == self.poster || self.background == self.logo {
            self.background = "".into();
        }
        self
    }

    fn of(preview: &'a MetaItemPreview) -> Self {
        let poster = preview.poster.as_ref().map(url::Url::as_str).unwrap_or_default();
        Self {
            title: crate::live_guide::plain_name(&preview.r#type, &preview.name),
            description: preview.description.as_deref().unwrap_or_default(),
            year: preview
                .release_info
                .as_deref()
                .map(Cow::Borrowed)
                .or_else(|| {
                    preview.released.map(|date| Cow::Owned(date.format("%Y").to_string()))
                })
                .unwrap_or_default(),
            runtime: preview.runtime.as_deref().unwrap_or_default(),
            rating: preview
                .links
                .iter()
                .find(|link| category_matches(&link.category, &["imdb"]))
                .map(|link| link.name.as_str())
                .unwrap_or_default(),
            poster,
            logo: preview.logo.as_ref().map(url::Url::as_str).unwrap_or_default().into(),
            background: preview.background.as_ref().map(url::Url::as_str).unwrap_or(poster).into(),
            has_trailer: !preview.trailer_streams.is_empty(),
            genres: projected_links(preview, &["genre", "genres"]),
            cast: projected_links(preview, &["actor", "actors", "cast"]),
            directors: projected_links(preview, &["director", "directors"]),
        }
    }

    fn show(self, ui: &MainWindow) {
        ui.set_detail_title(self.title.as_ref().into());
        ui.set_detail_description(self.description.into());
        ui.set_detail_year(self.year.as_ref().into());
        ui.set_detail_runtime(crate::how_long::short(self.runtime).into());
        ui.set_detail_rating(self.rating.into());
        ui.set_detail_poster_url(self.poster.into());
        // (Only for the player's screen while it loads: whichever size is there.)
        let poster = image_cache::wanted(Size::Full, self.poster);
        ui.set_detail_poster(if poster.size().width > 0 {
            poster
        } else {
            image_cache::kept(Size::Card, self.poster)
        });
        ui.set_detail_logo_url(self.logo.as_ref().into());
        ui.set_detail_logo(image_cache::wanted(Size::Full, &self.logo));
        put_background(ui, &self.background);
        ui.set_detail_has_trailer(self.has_trailer);
        ui.set_detail_genres(slint::ModelRc::new(slint::VecModel::from(self.genres)));
        ui.set_details_cast_initials(initials(&self.cast));
        ui.set_detail_cast(slint::ModelRc::new(slint::VecModel::from(self.cast)));
        ui.set_details_director_initials(initials(&self.directors));
        ui.set_detail_directors(slint::ModelRc::new(slint::VecModel::from(self.directors)));
    }
}

/// A title's own page takes a moment to come in. Until then this shows what the card that was
/// clicked already knew. Returns whether that was anything.
fn show_known(ui: &MainWindow, model: &AppModel, id: &str, is_in_library: bool) -> bool {
    let related = super::related::find(id);
    let item = model.ctx.library.items.get(id);
    let (mut facts, kind) = if let Some(preview) =
        crate::playback::find_meta_preview(model, id).or(related.as_ref())
    {
        (Facts::of(preview), preview.r#type.as_str())
    } else if let Some(item) = item {
        let poster = item.poster.as_ref().map(url::Url::as_str).unwrap_or_default();
        let facts = Facts {
            title: crate::live_guide::plain_name(&item.r#type, &item.name),
            poster,
            background: poster.into(),
            ..Default::default()
        };
        (facts, item.r#type.as_str())
    } else {
        // (Nor is anything of the title before it left.)
        super::channel::left(ui);
        Facts::default().show(ui);
        ui.set_detail_is_channel(false);
        ui.set_detail_is_series(false);
        ui.set_detail_episodes(Default::default());
        ui.set_detail_seasons(Default::default());
        return false;
    };
    // Cards seldom say where the wide picture and the title's lettering are.
    if facts.background == facts.poster
        && let Some(picture) = super::board::metahub_picture("background", id)
    {
        facts.background = picture.into();
    }
    if facts.logo.is_empty()
        && let Some(picture) = super::board::metahub_picture("logo", id)
    {
        facts.logo = picture.into();
    }
    let channel = crate::live_guide::is_live(kind);
    if channel {
        facts = facts.of_channel(id);
        super::channel::opened(ui, id, kind, &facts.logo, None);
    } else {
        super::channel::left(ui);
    }
    facts.show(ui);
    ui.set_detail_is_series(kind == "series");
    crate::offline::show(ui);
    ui.set_detail_is_channel(channel);
    ui.set_detail_is_in_library(is_in_library);
    ui.set_detail_is_watched(item.is_some_and(|item| item.watched()));
    // Nothing of the title that was open before.
    ui.set_detail_trailer_selection_id("".into());
    ui.set_detail_in_stream_view(false);
    ui.set_detail_episodes(Default::default());
    ui.set_detail_seasons(Default::default());
    ui.set_detail_next_up(0);
    ui.set_detail_resumed(kind != "series" && is_resumed(item, None));
    LAST_SYNCED_EPISODES.with(|cache| cache.set(None));
    ui.set_stream_links(Default::default());
    ui.set_stream_menu(Default::default());
    ui.set_stream_menu_all(Default::default());
    ui.set_detail_stream_loading_count(0);
    super::related::leave(ui, id);
    crate::ratings::leave(ui, id);
    ui.set_details_partial(true);
    true
}

/// Fingerprint only the details state projected by `sync()`. Stream addon
/// results are deliberately excluded: they update the stream selector, but do
/// not require cloning and rebuilding all metadata, chips, seasons, and
/// episodes for every individual addon response.
pub(crate) fn projection_fingerprint(
    meta_details: &MetaDetails,
    is_in_library: bool,
    presentation: DetailsPresentation,
) -> SyncFingerprint {
    let mut fingerprint = Fingerprint::new();
    fingerprint.bool(is_in_library);
    fingerprint.u64(match presentation {
        DetailsPresentation::Preview => 0,
        DetailsPresentation::Full => 1,
    });

    if let Some(selected) = &meta_details.selected {
        fingerprint.bool(true);
        fingerprint.str(&selected.meta_path.r#type);
        fingerprint.str(&selected.meta_path.id);
        fingerprint.optional_str(selected.stream_path.as_ref().map(|path| path.id.as_str()));
    } else {
        fingerprint.bool(false);
    }

    fingerprint.bool(
        meta_details
            .library_item
            .as_ref()
            .is_some_and(|item| item.watched()),
    );
    fingerprint.bool(
        meta_details
            .library_item
            .as_ref()
            .is_none_or(|item| !item.state.no_notif),
    );
    fingerprint.optional_str(
        meta_details
            .library_item
            .as_ref()
            .and_then(|item| item.state.video_id.as_deref()),
    );
    fingerprint.u64(
        meta_details
            .library_item
            .as_ref()
            .map(|item| item.progress().to_bits())
            .unwrap_or_default(),
    );
    fingerprint.usize(meta_details.meta_items.len());
    for resource in &meta_details.meta_items {
        fingerprint.str(resource.request.base.as_str());
        fingerprint.str(&resource.request.path.r#type);
        fingerprint.str(&resource.request.path.id);
        match &resource.content {
            None => fingerprint.u64(0),
            Some(Loadable::Loading) => fingerprint.u64(1),
            Some(Loadable::Err(_)) => fingerprint.u64(2),
            Some(Loadable::Ready(meta)) => {
                fingerprint.u64(3);
                fingerprint.str(&meta.preview.id);
                fingerprint.str(&meta.preview.name);
                fingerprint.optional_str(meta.preview.logo.as_ref().map(url::Url::as_str));
                fingerprint.optional_str(meta.preview.description.as_deref());
                fingerprint.optional_str(meta.preview.release_info.as_deref());
                fingerprint.optional_str(meta.preview.runtime.as_deref());
                fingerprint.optional_str(meta.preview.poster.as_ref().map(url::Url::as_str));
                fingerprint.optional_str(meta.preview.background.as_ref().map(url::Url::as_str));
                fingerprint.bool(!meta.preview.trailer_streams.is_empty());
                if let Some(released) = meta.preview.released {
                    fingerprint.bool(true);
                    fingerprint.u64(released.timestamp_millis() as u64);
                } else {
                    fingerprint.bool(false);
                }
                for link in &meta.preview.links {
                    fingerprint.str(&link.category);
                    fingerprint.str(&link.name);
                }
                fingerprint.usize(meta.videos.len());
                for video in &meta.videos {
                    fingerprint.str(&video.id);
                    fingerprint.str(&video.title);
                    fingerprint.optional_str(video.thumbnail.as_deref());
                    if let Some(released) = video.released {
                        fingerprint.bool(true);
                        fingerprint.u64(released.timestamp_millis() as u64);
                    } else {
                        fingerprint.bool(false);
                    }
                    if let Some(series_info) = &video.series_info {
                        fingerprint.bool(true);
                        fingerprint.u64(u64::from(series_info.season));
                        fingerprint.u64(u64::from(series_info.episode));
                    } else {
                        fingerprint.bool(false);
                    }
                    fingerprint.bool(
                        meta_details
                            .watched
                            .as_ref()
                            .is_some_and(|watched| watched.get_video(&video.id)),
                    );
                }
            }
        }
    }

    fingerprint.u64(
        *get_active_season()
            .lock()
            .unwrap_or_else(|p| p.into_inner()) as u64,
    );
    fingerprint.usize(
        *get_active_episode_idx()
            .lock()
            .unwrap_or_else(|p| p.into_inner()),
    );
    let query = get_search_query()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    fingerprint.str(&query);
    fingerprint.finish()
}

#[tracing::instrument(skip_all)]
pub fn sync(
    ui: &MainWindow,
    meta_details: &MetaDetails,
    is_in_library: bool,
    ui_weak: &slint::Weak<MainWindow>,
    _runtime: &Arc<Runtime<DesktopEnv, AppModel>>,
    navigation: &NavigationController,
) {
    let Some(selected_id) = meta_details
        .selected
        .as_ref()
        .map(|selected| selected.meta_path.id.as_str())
    else {
        return;
    };
    if let Some(selected) = meta_details.selected.as_ref() {
        let encoded_type: String =
            url::form_urlencoded::byte_serialize(selected.meta_path.r#type.as_bytes()).collect();
        let encoded_id: String =
            url::form_urlencoded::byte_serialize(selected.meta_path.id.as_bytes()).collect();
        ui.set_detail_share_url(
            format!("https://web.stremio.com/#/detail/{encoded_type}/{encoded_id}").into(),
        );
    }
    let Some(presentation) = navigation.details_presentation(selected_id) else {
        tracing::debug!(%selected_id, "discarding metadata for an inactive route");
        return;
    };

    let _span = tracing::info_span!("extract_meta_resource").entered();
    let Some((meta_item, addon)) =
        meta_details
            .meta_items
            .iter()
            .find_map(|resource| match &resource.content {
                Some(Loadable::Ready(item)) if item.preview.id == selected_id => Some((item, &resource.request.base)),
                _ => None,
            })
    else {
        // Every add-on has said no, or there is none to ask: then nothing more will come.
        let over = meta_details
            .meta_items
            .iter()
            .all(|resource| matches!(&resource.content, Some(Loadable::Err(_))));
        if over && presentation == DetailsPresentation::Full {
            tracing::info!(asked = meta_details.meta_items.len(), "no add-on has this title's page");
            ui.set_details_loading(false);
            ui.set_details_failed(true);
        }
        return;
    };
    drop(_span);
    ui.set_details_loading(false);
    ui.set_details_partial(false);
    ui.set_details_failed(false);

    // Keep the underlying details state current even while Discover renders
    // the compact preview. Trailer playback and the Show action both reuse
    // these bindings without forcing a second metadata request.
    let kind = meta_item.preview.r#type.as_str();
    if crate::live_guide::is_live(kind) {
        let facts = Facts::of(&meta_item.preview).of_channel(selected_id);
        super::channel::opened(ui, selected_id, kind, &facts.logo, Some(addon.as_str()));
        ui.set_detail_is_channel(true);
        // (Once more: the programmes may be known by now.)
        facts.of_channel(selected_id).show(ui);
    } else {
        Facts::of(&meta_item.preview).show(ui);
    }

    if presentation == DetailsPresentation::Preview {
        // User is browsing Discover page and has not clicked Play/Show yet.
        ui.set_discover_preview_is_in_library(is_in_library);
        ui.set_discover_preview_is_watched(
            meta_details
                .library_item
                .as_ref()
                .map(|item| item.watched())
                .unwrap_or(false),
        );
    } else {
        let _span = tracing::info_span!("sync_full_details").entered();
        let genres = projected_links(&meta_item.preview, &["genre", "genres"]);
        super::related::show(ui, selected_id, &meta_item.preview.r#type, &genres);

        // Sync library details
        ui.set_detail_is_in_library(is_in_library);
        ui.set_detail_is_watched(
            meta_details
                .library_item
                .as_ref()
                .map(|item| item.watched())
                .unwrap_or(false),
        );
        ui.set_detail_notifications_enabled(
            meta_details
                .library_item
                .as_ref()
                .is_none_or(|item| !item.state.no_notif),
        );

        let is_series = meta_details
            .selected
            .as_ref()
            .is_some_and(|selected| selected.meta_path.r#type == "series");

        if !is_series {
            ui.set_detail_resumed(is_resumed(meta_details.library_item.as_ref(), None));
        }

        // Reset route-local video state for a newly opened details route, even
        // when Core serves the same metadata from cache and emits no event.
        let id_changed = {
            let mut last_id_guard = LAST_LOADED_ID
                .get_or_init(|| Mutex::new(None))
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if last_id_guard.as_deref() != Some(selected_id) {
                *last_id_guard = Some(selected_id.to_owned());
                true
            } else {
                false
            }
        };
        let route_opened = {
            let mut pending = PENDING_SEASON_SELECTION_ID
                .get_or_init(|| Mutex::new(None))
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if pending.as_deref() == Some(selected_id) {
                *pending = None;
                true
            } else {
                false
            }
        };

        if id_changed {
            crate::metadata_enrichment::request(ui_weak.clone(), selected_id.to_owned());
            let is_anime = selected_id.starts_with("kitsu:")
                || meta_item.preview.r#type.eq_ignore_ascii_case("anime")
                || meta_item.preview.links.iter().any(|link| {
                    category_matches(&link.category, &["genre", "genres"])
                        && (link.name.eq_ignore_ascii_case("anime")
                            || link.name.eq_ignore_ascii_case("animation"))
                });
            let year = meta_item.preview.release_info.clone().or_else(|| {
                meta_item
                    .preview
                    .released
                    .map(|d| d.format("%Y").to_string())
            });
            if is_anime && is_series {
                let episodes = meta_item
                    .videos
                    .iter()
                    .map(|video| crate::filler::Episode { id: video.id.clone(), title: video.title.clone(), released: video.released })
                    .collect();
                crate::filler::look_up(ui_weak.clone(), selected_id.to_owned(), meta_item.preview.name.clone(), episodes);
            }
            crate::ratings::fetch_and_project(
                ui_weak.clone(),
                selected_id.to_owned(),
                meta_item.preview.name.clone(),
                year,
                is_series,
                is_anime,
            );
        }

        if id_changed || route_opened {
            let resumed_season = meta_details
                .library_item
                .as_ref()
                .and_then(|item| item.state.video_id.as_deref())
                .and_then(|video_id| meta_item.videos.iter().find(|video| video.id == video_id))
                .and_then(|video| video.series_info.as_ref())
                .map(|info| info.season as i32);
            let resumed_season = crate::playlists::wanted(selected_id).map(|(season, _)| season).or(resumed_season);
            let preferred_season = is_series
                .then(|| {
                    preferred_series_season(&ordered_series_seasons(meta_item), resumed_season)
                })
                .flatten()
                .unwrap_or(1);
            *get_active_season()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = preferred_season;
            *get_active_episode_idx()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = 0;
            if let Ok(mut query) = get_search_query().lock() {
                query.clear();
            }
            LAST_SYNCED_EPISODES.with(|cache| {
                cache.set(None);
            });
            ui.set_detail_episode_search_query("".into());
            ui.set_detail_in_stream_view(false);
        }

        // Map EpisodeItem list
        ui.set_detail_is_series(is_series);

        let mut slint_episodes = Vec::new();
        let mut episode_fingerprint = Fingerprint::new();
        let mut videos_for_active_season = Vec::new();
        if is_series {
            let seasons = ordered_series_seasons(meta_item);
            let active_season = {
                let mut season = get_active_season()
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if !seasons.contains(&*season) {
                    *season = preferred_series_season(&seasons, None).unwrap_or(1);
                }
                *season
            };
            videos_for_active_season = series_videos(meta_item, active_season);

            let search_query = get_search_query()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .to_lowercase();
            let now = chrono::Utc::now();
            let hide_spoilers = ui.get_settings_hide_spoilers();

            for video in &videos_for_active_season {
                let ep_num = video
                    .series_info
                    .as_ref()
                    .map(|info| info.episode)
                    .unwrap_or(0);
                let title = &video.title;
                let released_str = video
                    .released
                    .map(|dt| dt.format("%b %-d, %Y").to_string())
                    .unwrap_or_default();

                if !search_query.is_empty() {
                    let matches_title = title.to_lowercase().contains(&search_query);
                    let matches_num = ep_num.to_string().contains(&search_query);
                    let matches_released = released_str.to_lowercase().contains(&search_query);
                    if !matches_title && !matches_num && !matches_released {
                        continue;
                    }
                }

                let is_watched = meta_details
                    .watched
                    .as_ref()
                    .map(|watched| watched.get_video(&video.id))
                    .unwrap_or(false);

                let is_scheduled = meta_item.preview.behavior_hints.has_scheduled_videos;
                let is_upcoming = is_scheduled
                    && video
                        .released
                        .map(|released| released > now)
                        .unwrap_or(false);
                let progress = meta_details
                    .library_item
                    .as_ref()
                    .filter(|item| item.state.video_id.as_deref() == Some(video.id.as_str()))
                    .map(|item| item.progress() as f32)
                    .unwrap_or_default();

                let thumb_url = video
                    .thumbnail
                    .as_ref()
                    .and_then(|url_str| url::Url::parse(url_str).ok())
                    .map(|url| match hide_spoilers && !is_watched {
                        true => crate::image_cache::veiled(url.as_str()),
                        false => url.into(),
                    })
                    .unwrap_or_default();

                episode_fingerprint.str(&video.id);
                episode_fingerprint.str(&video.title);
                episode_fingerprint.str(&released_str);
                episode_fingerprint.str(&thumb_url);
                episode_fingerprint.u64(active_season as u64);
                episode_fingerprint.u64(u64::from(ep_num));
                episode_fingerprint.bool(is_upcoming);
                episode_fingerprint.bool(is_watched);
                episode_fingerprint.bool(is_scheduled);
                episode_fingerprint.u64(u64::from(progress.to_bits()));

                slint_episodes.push(EpisodeItem {
                    id: video.id.as_str().into(),
                    title: video.title.as_str().into(),
                    released: released_str.into(),
                    // (Asked for by the episodes on screen: a season can have hundreds.)
                    thumbnail: crate::image_cache::kept(
                        crate::image_cache::Size::Card,
                        &thumb_url,
                    ),
                    thumbnail_url: thumb_url.into(),
                    season: active_season,
                    episode_num: ep_num as i32,
                    is_upcoming,
                    is_watched,
                    is_scheduled,
                    progress,
                    can_play: false,
                    mark: crate::filler::mark(selected_id, &video.id).into(),
                    saved: crate::offline::is_saved(&video.id),
                });
            }
        }

        let episode_fingerprint = episode_fingerprint.finish();
        let episodes_changed = LAST_SYNCED_EPISODES.with(|cache| {
            let changed = cache.get() != Some(episode_fingerprint);
            if changed {
                cache.set(Some(episode_fingerprint));
            }
            changed
        });

        let resumed = meta_details
            .library_item
            .as_ref()
            .and_then(|item| item.state.video_id.as_deref());
        // (A playlist says which one it wants.)
        let next_up = crate::playlists::wanted(selected_id)
            .and_then(|(_, video)| slint_episodes.iter().position(|episode| episode.id == video.as_str()))
            .unwrap_or_else(|| next_up(&slint_episodes, resumed));
        ui.set_detail_resumed(is_resumed(
            meta_details.library_item.as_ref(),
            slint_episodes.get(next_up).map(|episode| episode.id.as_str()),
        ));
        ui.set_detail_next_up(i32::try_from(next_up).unwrap_or_default());

        if episodes_changed {
            let episodes_model = slint::VecModel::from(slint_episodes);
            ui.set_detail_episodes(slint::ModelRc::new(episodes_model));
        }

        sync_series_details(ui, Some(meta_item), &videos_for_active_season);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta_path() -> ResourcePath {
        ResourcePath {
            resource: "meta".to_owned(),
            r#type: "series".to_owned(),
            id: "series-id".to_owned(),
            extra: vec![],
        }
    }

    #[test]
    fn metadata_route_leaves_stream_selection_to_core() {
        let selected = details_selection(meta_path(), None);

        assert!(selected.stream_path.is_none());
        assert!(selected.guess_stream);
    }

    #[test]
    fn explicit_video_route_preserves_episode_identity() {
        let selected = details_selection(meta_path(), Some("series-id:2:4".to_owned()));
        let stream_path = selected.stream_path.expect("explicit stream path");

        assert_eq!(stream_path.r#type, "series");
        assert_eq!(stream_path.id, "series-id:2:4");
        assert!(selected.guess_stream);
    }

    #[test]
    fn preferred_season_uses_resume_then_first_non_special() {
        let seasons = [1, 2, 3, 0];

        assert_eq!(preferred_series_season(&seasons, Some(3)), Some(3));
        assert_eq!(preferred_series_season(&seasons, Some(9)), Some(1));
        assert_eq!(preferred_series_season(&[0], Some(0)), Some(0));
    }

    #[test]
    fn play_goes_on_where_it_was_left() {
        let season = |seen: &[usize], coming: usize| {
            (0..24)
                .map(|index| EpisodeItem {
                    id: format!("e{index}").into(),
                    is_watched: seen.contains(&index),
                    is_upcoming: index >= coming,
                    ..Default::default()
                })
                .collect::<Vec<_>>()
        };
        let first = |count: usize| (0..count).collect::<Vec<_>>();
        assert_eq!(next_up(&season(&[], 24), None), 0);
        // Far into a long season.
        assert_eq!(next_up(&season(&first(14), 24), None), 14);
        // The one being watched comes before the first unseen one.
        assert_eq!(next_up(&season(&first(3), 24), Some("e7")), 7);
        // One that was seen to the end is done with.
        assert_eq!(next_up(&season(&first(8), 24), Some("e7")), 8);
        // One was skipped, nothing after the last is out yet: that one.
        assert_eq!(next_up(&season(&[0, 1, 3, 4], 5), None), 2);
        // All seen, or nothing there.
        assert_eq!(next_up(&season(&first(24), 24), None), 0);
        assert_eq!(next_up(&[], Some("e1")), 0);
    }

    #[test]
    fn season_steps_follow_core_order_including_specials() {
        let seasons = [1, 3, 0];

        assert_eq!(adjacent_series_season(&seasons, 1, 1), 3);
        assert_eq!(adjacent_series_season(&seasons, 3, 1), 0);
        assert_eq!(adjacent_series_season(&seasons, 0, 1), 0);
        assert_eq!(adjacent_series_season(&seasons, 1, -1), 1);
    }
}
