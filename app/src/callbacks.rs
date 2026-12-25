use crate::{
    MainWindow, NavigationController, NavigationIntent,
    app_model::{AppModel, AppModelField},
    config::AppConfig,
    models,
    mpv_integration::NativePlaybackBridge,
    playback::PlaybackSelections,
};
use core_env::DesktopEnv;
use slint::{ComponentHandle, Model, SharedString};
use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
    sync::{Arc, Mutex},
};
use stremio_core::{
    models::{
        installed_addons_with_filters::InstalledAddonsRequest,
        library_with_filters::LibraryRequest, library_with_filters::Sort,
    },
    runtime::{
        Runtime, RuntimeAction,
        msg::{Action, ActionLoad},
    },
};

/// What a download from a title's page is called: "Name", or "Name S1E3 - Episode".
fn title_of_download(model: &AppModel) -> String {
    use stremio_core::models::common::Loadable;
    let details = &model.meta_details;
    let Some(meta) = details.meta_items.iter().find_map(|item| match &item.content {
        Some(Loadable::Ready(meta)) => Some(meta),
        _ => None,
    }) else {
        return "Download".to_owned();
    };
    let video = details
        .selected
        .as_ref()
        .and_then(|selected| selected.stream_path.as_ref())
        .and_then(|path| meta.videos.iter().find(|video| video.id == path.id));
    match video.and_then(|video| Some((video, video.series_info.as_ref()?))) {
        Some((video, at)) => {
            let name = format!("{} S{}E{}", meta.preview.name, at.season, at.episode);
            if video.title.is_empty() { name } else { format!("{name} - {}", video.title) }
        }
        None => meta.preview.name.clone(),
    }
}

/// So many sources are tried before you're asked: the one you picked, and those after it.
const SOURCES_TRIED: usize = 4;

/// The source to go on with when one doesn't come: the next of the list that's like it, and
/// from the top after the last. Never one that has to be fetched somewhere first, and none
/// from other people's computers when the one you picked wasn't.
fn next_source(
    list: &[crate::StreamLink],
    gone: &[SharedString],
    same_link: impl Fn(&str, &str) -> bool,
) -> Option<SharedString> {
    const READY: i32 = 1;
    const WAITING: i32 = 2;
    let at = list.iter().position(|source| Some(&source.id) == gone.last())?;
    let picked = &list[at];
    list[at + 1..]
        .iter()
        .chain(&list[..at])
        .find(|source| {
            !source.filtered
                && source.plain == picked.plain
                && (source.state == READY
                    || (source.state == picked.state && source.state != WAITING))
                && !gone.iter().any(|gone| *gone == source.id || same_link(gone, &source.id))
        })
        .map(|source| source.id.clone())
}

/// Plays a source in the player that's chosen in Settings, when it isn't this one: that one's
/// name, or why it didn't work. Trailers stay here.
fn in_another_player(
    runtime: &Runtime<DesktopEnv, AppModel>,
    selected: &stremio_core::models::player::Selected,
) -> Option<Result<&'static str, String>> {
    selected.stream_request.as_ref()?;
    let (player, link) = {
        let model = runtime.model().ok()?;
        let settings = &model.ctx.profile.settings;
        let player = crate::other_player::named(settings.player_type.as_deref()?)?;
        let server = model.streaming_server.base_url.as_ref();
        (player, crate::playback::link_of(&selected.stream, server, settings))
    };
    Some(player.play(&link.unwrap_or_default()).map(|()| player.name))
}

/// Says that something went well, as a small message over the page.
pub(crate) fn good_news(ui: &MainWindow, words: &str) {
    ui.set_good_news(words.into());
    ui.set_notice(words.into());
}

/// Marks the source that's on in the player's list, when it wasn't picked from it.
pub(crate) fn mark_playing_source(
    ui: &MainWindow,
    runtime: &Arc<Runtime<DesktopEnv, AppModel>>,
    playback_selections: &PlaybackSelections,
) {
    let episode = ui.get_player_active_video_id();
    if !ui.get_show_player()
        || (ui.get_player_source_of() == episode && !ui.get_player_source_id().is_empty())
    {
        return;
    }
    let playing = runtime
        .model()
        .ok()
        .and_then(|model| Some(model.player.selected.as_ref()?.stream.clone()));
    let found = playing.and_then(|stream| playback_selections.find(&stream));
    ui.set_player_source_id(found.unwrap_or_default().into());
    ui.set_player_source_of(episode);
}

pub fn setup_ui_callbacks(
    ui: &MainWindow,
    runtime: &Arc<Runtime<DesktopEnv, AppModel>>,
    playback_selections: &Arc<PlaybackSelections>,
    native_playback_bridge: &Option<NativePlaybackBridge>,
    config: &AppConfig,
    navigation: NavigationController,
    download_manager: Arc<crate::downloads::DownloadManager>,
) {
    let ui_weak = ui.as_weak();
    // Hook up submodel setup functions
    models::auth::setup(ui, runtime);
    models::board::setup(ui, runtime, &navigation);
    crate::card_menu::setup(ui, runtime);
    models::calendar::setup(ui, runtime, &navigation);
    models::discover::setup(ui, runtime, &navigation);
    models::events::setup(ui, runtime);
    models::library::setup(ui, runtime, &navigation);
    models::search::setup(ui, runtime, &navigation);
    models::addons::setup(ui, runtime, &navigation);
    crate::community_addons::setup(ui);
    models::details::setup(ui, runtime, &navigation);
    models::settings::setup(ui, runtime, config, native_playback_bridge.as_ref());
    models::onboarding::setup(ui, config);

    ui.on_page_resized({
        let ui_weak = ui_weak.clone();
        move || {
            if let Some(ui) = ui_weak.upgrade() {
                models::fit_grids(&ui);
            }
        }
    });

    ui.on_details_ranking_mode_changed({
        let runtime = runtime.clone();
        let playback_selections = playback_selections.clone();
        let ui_weak = ui_weak.clone();
        move |mode| {
            let mode = match mode.as_str() {
                "Quality" => stream_ranking::RankingMode::Quality,
                "Smallest" => stream_ranking::RankingMode::Smallest,
                "Seeders" => stream_ranking::RankingMode::Seeders,
                "Original" => stream_ranking::RankingMode::Original,
                _ => stream_ranking::RankingMode::Smart,
            };
            playback_selections.set_ranking_mode(mode);
            project_current_streams(&runtime, &playback_selections, &ui_weak);
            persist_profile_setting("stream-ranking-mode", ranking_mode_name(mode));
        }
    });

    ui.on_details_show_filtered_changed({
        let runtime = runtime.clone();
        let playback_selections = playback_selections.clone();
        let ui_weak = ui_weak.clone();
        move |show| {
            playback_selections.set_show_filtered(show);
            project_current_streams(&runtime, &playback_selections, &ui_weak);
            persist_profile_setting("stream-show-filtered", if show { "true" } else { "false" });
        }
    });

    // The sources that didn't come since one was picked, and whether the next is ours.
    let gone = Rc::new(RefCell::new(Vec::<SharedString>::new()));
    let by_itself = Rc::new(Cell::new(false));

    // Play stream action
    ui.on_play_stream({
        let (gone, by_itself) = (gone.clone(), by_itself.clone());
        let ui_weak = ui_weak.clone();
        let runtime = runtime.clone();
        let playback_selections = playback_selections.clone();
        let native_playback_bridge = native_playback_bridge.clone();
        let navigation = navigation.clone();
        move |selection_id| {
            let by_itself = by_itself.replace(false);
            if !by_itself {
                gone.borrow_mut().clear();
            }
            let switching_in_player = navigation.is_player_visible();
            tracing::info!(
                selection_id = %selection_id,
                native_playback_available = native_playback_bridge.is_some(),
                "playback selection requested"
            );
            if !crate::mpv_integration::is_ready() {
                if let Some(ui) = ui_weak.upgrade() {
                    ui.set_notice(crate::mpv_integration::NOT_READY.into());
                }
                return;
            }
            let Some((selected, stream_name)) = playback_selections.resolve(selection_id.as_str())
            else {
                tracing::warn!(selection_id = %selection_id, "playback selection expired");
                if let Some(ui) = ui_weak.upgrade() {
                    ui.set_notice(
                        "That stream is no longer available. Choose it again.".into(),
                    );
                }
                return;
            };

            if switching_in_player && let Some(bridge) = native_playback_bridge.as_ref() {
                bridge.prepare_stream_switch();
            }

            let ui_weak = ui_weak.clone();
            let runtime = runtime.clone();
            let navigation = navigation.clone();
            let native_playback_bridge = native_playback_bridge.clone();
            tokio::spawn(async move {
                // Debrid unrestriction only happens after this explicit click.
                // Any provider failure leaves the original source untouched.
                let selected = crate::integrations::resolve_explicit_selection(selected).await;
                let _ = slint::invoke_from_event_loop(move || {
                    if by_itself && !navigation.is_player_visible() {
                        return; // (Closed in the meantime.)
                    }
                    if let Some(played) = in_another_player(&runtime, &selected) {
                        if let Some(ui) = ui_weak.upgrade() {
                            match played {
                                Ok(name) => good_news(&ui, &format!("Playing in {name}.")),
                                Err(words) => ui.set_notice(words.into()),
                            }
                        }
                        return;
                    }
                    if let Some(ui) = ui_weak.upgrade() {
                        let detail_title = ui.get_detail_title().to_string();
                        let is_series = ui.get_detail_is_series();
                        let player_title = if is_series {
                            let active_ep = ui.get_detail_active_episode_idx();
                            let episodes = ui.get_detail_episodes();
                            if let Some(ep) = episodes.iter().nth(active_ep as usize) {
                                let ep_title = ep.title.to_string();
                                let season = ui.get_detail_active_season();
                                let ep_num = ep.episode_num;
                                if !ep_title.is_empty() && ep_title != detail_title {
                                    if ep_num > 0 && season > 0 {
                                        format!("{detail_title} - {ep_title} ({season}x{ep_num})")
                                    } else {
                                        format!("{detail_title} - {ep_title}")
                                    }
                                } else if ep_num > 0 && season > 0 {
                                    format!("{detail_title} ({season}x{ep_num})")
                                } else {
                                    detail_title.clone()
                                }
                            } else {
                                detail_title.clone()
                            }
                        } else {
                            detail_title.clone()
                        };

                        ui.set_player_title(player_title.into());
                        let line = is_series
                            .then(|| {
                                let episode = usize::try_from(ui.get_detail_active_episode_idx())
                                    .ok()
                                    .and_then(|row| ui.get_detail_episodes().row_data(row))?;
                                let count = |number: i32| u32::try_from(number).unwrap_or_default();
                                Some(crate::mpv_integration::episode_line(
                                    count(episode.season),
                                    count(episode.episode_num),
                                    &episode.title,
                                ))
                            })
                            .flatten()
                            .unwrap_or_default();
                        ui.set_player_heading(detail_title.as_str().into());
                        ui.set_player_line(line.into());
                        ui.set_player_of_title(true);
                        ui.set_player_stream_name(stream_name.into());
                        ui.set_player_source_id(selection_id.clone());
                        ui.set_player_poster_image(ui.get_detail_poster());
                        ui.set_player_video_frame(slint::Image::default());
                        ui.set_player_has_video_frame(false);
                        ui.set_player_error("".into());
                        ui.set_player_loading(true);
                        ui.set_player_buffering(false);
                        ui.set_player_buffering_percent(0.0);
                        ui.set_player_controls_visible(true);
                        ui.set_player_is_series(is_series);
                        if is_series {
                            ui.set_player_seasons(ui.get_detail_seasons());
                            ui.set_player_active_season(ui.get_detail_active_season());
                            ui.set_player_episodes(ui.get_detail_episodes());
                            ui.set_player_active_episode_idx(ui.get_detail_active_episode_idx());
                            ui.set_player_active_video_id(
                                selected
                                    .stream_request
                                    .as_ref()
                                    .map(|request| request.path.id.as_str())
                                    .unwrap_or_default()
                                    .into(),
                            );
                        } else {
                            ui.set_player_seasons(Default::default());
                            ui.set_player_episodes(Default::default());
                            ui.set_player_active_video_id("".into());
                            ui.set_player_active_episode_idx(0);
                        }
                        ui.set_player_source_of(ui.get_player_active_video_id());
                        ui.set_player_has_next_episode(false);
                        ui.invoke_close_player_menus();
                        ui.invoke_focus_app_shortcuts();
                        navigation.dispatch_and_project(&ui, NavigationIntent::OpenPlayer);
                    }
                    if let Some(bridge) = native_playback_bridge.as_ref() {
                        bridge.chosen(&selected.stream, by_itself);
                    }
                    runtime.dispatch(RuntimeAction {
                        field: None,
                        action: Action::Load(ActionLoad::Player(Box::new(selected))),
                    });
                });
            });
        }
    });

    ui.on_player_source_failed({
        let ui_weak = ui.as_weak();
        let playback_selections = playback_selections.clone();
        move |words| {
            let Some(ui) = ui_weak.upgrade() else { return };
            if !ui.get_show_player() {
                return;
            }
            let failed = ui.get_player_source_id();
            let episode = ui.get_player_active_video_id();
            let mut gone = gone.borrow_mut();
            // Only when the list is this film's, or this episode's.
            if !failed.is_empty()
                && ui.get_player_source_of() == episode
                && (!ui.get_player_is_series() || ui.get_stream_links_for() == episode)
            {
                gone.push(failed);
            }
            let tried = gone.len();
            if (1..SOURCES_TRIED).contains(&tried) {
                let list = ui.get_stream_links().iter().collect::<Vec<_>>();
                let link = |id: &str| Some(playback_selections.resolve(id)?.0.stream.source);
                if let Some(next) = next_source(&list, &gone, |a, b| link(a) == link(b)) {
                    drop(gone);
                    tracing::info!(tried, "the source didn't come; going on to the next one");
                    by_itself.set(true);
                    ui.invoke_play_stream(next);
                    ui.set_player_status_message(
                        "That Source Didn’t Load. Trying the Next One…".into(),
                    );
                    return;
                }
            }
            gone.clear();
            tracing::warn!(tried, "no other source to go on with");
            ui.set_player_status_message("".into());
            ui.set_player_loading(false);
            ui.set_player_buffering(false);
            ui.set_player_has_video_frame(false);
            ui.set_player_error(if tried > 1 {
                format!("{tried} sources didn’t load.\nCheck your connection, or choose another one.")
                    .into()
            } else {
                words
            });
        }
    });

    ui.on_player_sources_wanted({
        let ui_weak = ui.as_weak();
        let runtime = runtime.clone();
        let playback_selections = playback_selections.clone();
        move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            // The page behind lists the sources of the episode it was left with:
            // since then the next ones may have come on by themselves.
            let playing = runtime.model().ok().and_then(|model| {
                let selected = model.player.selected.as_ref()?;
                let title = selected.meta_request.as_ref()?.path.clone();
                Some((title, selected.stream_request.as_ref()?.path.id.clone()))
            });
            if let Some((title, video_id)) = playing
                && ui.get_stream_links_for().as_str() != video_id
            {
                models::details::load_meta_details_for_video(
                    &runtime,
                    title.id,
                    Some(title.r#type),
                    Some(video_id),
                );
            }
            mark_playing_source(&ui, &runtime, &playback_selections);
        }
    });

    let clipboard = Arc::new(Mutex::new(arboard::Clipboard::new().ok()));

    ui.on_play_url_magnet_from_clipboard({
        let ui_weak = ui.as_weak();
        let runtime = runtime.clone();
        let navigation = navigation.clone();
        let clipboard = clipboard.clone();
        move || {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let text = clipboard
                .lock()
                .ok()
                .and_then(|mut cb| cb.as_mut()?.get_text().ok())
                .unwrap_or_default();
            let trimmed = text.trim();
            if !trimmed.is_empty()
                && (trimmed.starts_with("magnet:")
                    || trimmed.starts_with("stremio:")
                    || trimmed.starts_with("http://")
                    || trimmed.starts_with("https://"))
            {
                crate::deep_link::handle(
                    crate::single_instance::AppCommand::Open(trimmed.to_owned()),
                    &ui,
                    &runtime,
                    &navigation,
                );
            } else {
                ui.set_notice(
                    "Clipboard does not contain a valid URL or magnet link.".into(),
                );
            }
        }
    });

    ui.on_details_copy_stream_link({
        let runtime = runtime.clone();
        let playback_selections = playback_selections.clone();
        let clipboard = clipboard.clone();
        move |selection_id| {
            let rt = runtime.clone();
            let playback_selections = playback_selections.clone();
            let clipboard = clipboard.clone();
            let selection_id = selection_id.to_string();
            tokio::spawn(async move {
                let model = rt.model().expect("model read failed");
                let settings = model.ctx.profile.settings.clone();
                let streaming_server_url = model.streaming_server.base_url.clone();
                drop(model);

                if let Some((selected, _)) = playback_selections.resolve(&selection_id) {
                    let sdl = stremio_core::deep_links::StreamDeepLinks::from((
                        &selected.stream,
                        streaming_server_url.as_ref(),
                        &settings,
                    ));
                    let link = sdl.external_player.streaming.clone().unwrap_or_else(|| {
                        match &selected.stream.source {
                            stremio_core::types::resource::StreamSource::Url { url } => {
                                url.to_string()
                            }
                            stremio_core::types::resource::StreamSource::YouTube { yt_id } => {
                                format!("https://youtube.com/watch?v={}", yt_id)
                            }
                            stremio_core::types::resource::StreamSource::Torrent {
                                info_hash,
                                ..
                            } => format!("magnet:?xt=urn:btih:{}", hex::encode(info_hash)),
                            _ => String::new(),
                        }
                    });
                    if !link.is_empty()
                        && let Ok(mut cb) = clipboard.lock()
                        && let Some(cb) = cb.as_mut()
                    {
                        let _ = cb.set_text(link);
                    }
                }
            });
        }
    });

    ui.on_details_copy_magnet_link({
        let runtime = runtime.clone();
        let playback_selections = playback_selections.clone();
        let clipboard = clipboard.clone();
        let ui_weak = ui_weak.clone();
        move |selection_id| {
            let rt = runtime.clone();
            let playback_selections = playback_selections.clone();
            let clipboard = clipboard.clone();
            let ui_weak = ui_weak.clone();
            let selection_id = selection_id.to_string();
            tokio::spawn(async move {
                let model = rt.model().expect("model read failed");
                let settings = model.ctx.profile.settings.clone();
                let streaming_server_url = model.streaming_server.base_url.clone();
                drop(model);

                if let Some((selected, _)) = playback_selections.resolve(&selection_id) {
                    let sdl = stremio_core::deep_links::StreamDeepLinks::from((
                        &selected.stream,
                        streaming_server_url.as_ref(),
                        &settings,
                    ));
                    let link =
                        sdl.external_player.magnet.clone().unwrap_or_else(|| {
                            match &selected.stream.source {
                                stremio_core::types::resource::StreamSource::Torrent {
                                    info_hash,
                                    ..
                                } => format!("magnet:?xt=urn:btih:{}", hex::encode(info_hash)),
                                _ => String::new(),
                            }
                        });
                    if !link.is_empty() {
                        if let Ok(mut cb) = clipboard.lock()
                            && let Some(cb) = cb.as_mut()
                        {
                            let _ = cb.set_text(link);
                        }
                    } else {
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = ui_weak.upgrade() {
                                ui.set_notice(
                                    "No magnet link available for this stream.".into(),
                                );
                            }
                        });
                    }
                }
            });
        }
    });

    ui.on_details_copy_download_link({
        let runtime = runtime.clone();
        let playback_selections = playback_selections.clone();
        let download_manager = download_manager.clone();
        let ui_weak = ui_weak.clone();
        move |selection_id| {
            let rt = runtime.clone();
            let playback_selections = playback_selections.clone();
            let download_manager = download_manager.clone();
            let ui_weak = ui_weak.clone();
            let selection_id = selection_id.to_string();
            tokio::spawn(async move {
                let (settings, streaming_server_url, title) = {
                    let model = rt.model().expect("model read failed");
                    (
                        model.ctx.profile.settings.clone(),
                        model.streaming_server.base_url.clone(),
                        title_of_download(&model),
                    )
                };

                if let Some((selected, _)) = playback_selections.resolve(&selection_id) {
                    let sdl = stremio_core::deep_links::StreamDeepLinks::from((
                        &selected.stream,
                        streaming_server_url.as_ref(),
                        &settings,
                    ));
                    if let Some(link) = sdl.external_player.download {
                        let profile_id = match crate::profiles::active_profile_id().await {
                            Ok(profile_id) => profile_id,
                            Err(error) => {
                                show_download_error(&ui_weak, error.to_string());
                                return;
                            }
                        };
                        let filename = download_filename(&title, &link);
                        let source = crate::downloads::DownloadSource {
                            url: link,
                            headers: Vec::new(),
                            kind: crate::downloads::DownloadSourceKind::DirectHttp,
                        };
                        match download_manager
                            .enqueue(
                                profile_id.as_str(),
                                &title,
                                &filename,
                                crate::paths::get().downloads(),
                                source,
                            )
                            .await
                        {
                            Ok(_) => {
                                crate::downloads::project_active_profile(ui_weak.clone()).await;
                                let _ = ui_weak.upgrade_in_event_loop(|ui| {
                                    good_news(&ui, "Downloading. It’s in Downloads.");
                                });
                            }
                            Err(error) => show_download_error(&ui_weak, error.to_string()),
                        }
                    } else {
                        show_download_error(
                            &ui_weak,
                            "No download link is available for this stream.".to_owned(),
                        );
                    }
                }
            });
        }
    });

    ui.on_open_external_url(|url| {
        let url = url.to_string();
        if let Err(error) = open::that(&url) {
            // (No address in the log: some have a key in them.)
            tracing::error!(%error, "failed to open an address in the browser");
        }
    });

    ui.on_navigation_back({
        let ui_weak = ui_weak.clone();
        let navigation = navigation.clone();
        let runtime = runtime.clone();
        move || {
            if let Some(ui) = ui_weak.upgrade() {
                let moved = navigation.dispatch_and_project(&ui, NavigationIntent::Back);
                arrive(&ui, &runtime, &navigation, &moved);
            }
        }
    });

    ui.on_navigation_forward({
        let ui_weak = ui_weak.clone();
        let navigation = navigation.clone();
        let runtime = runtime.clone();
        move || {
            if let Some(ui) = ui_weak.upgrade() {
                let moved = navigation.dispatch_and_project(&ui, NavigationIntent::Forward);
                arrive(&ui, &runtime, &navigation, &moved);
            }
        }
    });

    ui.on_toggle_fullscreen({
        let ui_weak = ui_weak.clone();
        move || {
            if let Some(ui) = ui_weak.upgrade() {
                let fs = !crate::window_controls::is_fullscreen(&ui);
                crate::window_controls::set_fullscreen(&ui, fs);
            }
        }
    });
}

/// Brings what is open after Back or Forward up to date.
fn arrive(
    ui: &MainWindow,
    runtime: &Arc<Runtime<DesktopEnv, AppModel>>,
    navigation: &NavigationController,
    moved: &crate::navigation::NavigationTransition,
) {
    if !moved.changed {
        return;
    }
    ui.set_details_loading(false);
    if moved.after.show_details() {
        models::details::show_again(ui, runtime, navigation);
    }
    let tab = moved.after.active_tab_index();
    if tab != moved.before.active_tab_index()
        && let Ok(tab) = crate::Tab::try_from(tab)
    {
        crate::sync_tab_from_model(tab, runtime, ui, &ui.as_weak(), navigation);
    }
}

fn project_current_streams(
    runtime: &Arc<Runtime<DesktopEnv, AppModel>>,
    playback_selections: &PlaybackSelections,
    ui_weak: &slint::Weak<MainWindow>,
) {
    let views = {
        let model = runtime.model().expect("model read failed");
        playback_selections.rebuild(&model.meta_details, &model.ctx.profile.addons)
    };
    if let Some(ui) = ui_weak.upgrade() {
        crate::event_loop::project_stream_selection_views(&ui, ui_weak, views);
    }
}

fn ranking_mode_name(mode: stream_ranking::RankingMode) -> &'static str {
    match mode {
        stream_ranking::RankingMode::Smart => "Smart",
        stream_ranking::RankingMode::Quality => "Quality",
        stream_ranking::RankingMode::Smallest => "Smallest",
        stream_ranking::RankingMode::Seeders => "Seeders",
        stream_ranking::RankingMode::Original => "Original",
    }
}

fn persist_profile_setting(key: &'static str, value: &'static str) {
    tokio::spawn(async move {
        match crate::profiles::active_profile_id().await {
            Ok(profile_id) => {
                if let Err(error) = crate::profiles::set_setting(&profile_id, key, value).await {
                    tracing::warn!(%error, setting = key, "failed to save profile setting");
                }
            }
            Err(error) => {
                tracing::warn!(%error, setting = key, "active profile is unavailable");
            }
        }
    });
}

fn show_download_error(ui_weak: &slint::Weak<MainWindow>, message: String) {
    let ui_weak = ui_weak.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_notice(message.into());
        }
    });
}

fn download_filename(title: &str, link: &str) -> String {
    let extension = url::Url::parse(link)
        .ok()
        .and_then(|url| {
            Path::new(url.path())
                .extension()
                .and_then(|extension| extension.to_str())
                .map(ToOwned::to_owned)
        })
        .filter(|extension| extension.len() <= 8)
        .unwrap_or_else(|| "mp4".to_owned());
    format!("{title}.{extension}")
}

pub fn trigger_initial_load(runtime: &Arc<Runtime<DesktopEnv, AppModel>>) {
    let rt = runtime.clone();
    tokio::spawn(async move {
        rt.dispatch(RuntimeAction {
            field: None,
            action: Action::Load(ActionLoad::CatalogWithFilters(None)),
        });
        rt.dispatch(RuntimeAction {
            field: Some(AppModelField::Board),
            action: Action::Load(ActionLoad::CatalogsWithExtra(
                stremio_core::models::catalogs_with_extra::Selected {
                    r#type: None,
                    extra: vec![],
                },
            )),
        });
        rt.dispatch(RuntimeAction {
            field: None,
            action: Action::Load(ActionLoad::LibraryWithFilters(
                stremio_core::models::library_with_filters::Selected {
                    request: LibraryRequest {
                        r#type: None,
                        sort: Sort::LastWatched,
                        page: Default::default(),
                    },
                },
            )),
        });
        rt.dispatch(RuntimeAction {
            field: None,
            action: Action::Load(ActionLoad::InstalledAddonsWithFilters(
                stremio_core::models::installed_addons_with_filters::Selected {
                    request: InstalledAddonsRequest { r#type: None },
                },
            )),
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(id: &str, state: i32) -> crate::StreamLink {
        crate::StreamLink {
            id: id.into(),
            state,
            ..Default::default()
        }
    }

    #[test]
    fn a_source_that_fails_is_followed_by_the_next_one_like_it() {
        let mut list = vec![
            source("a", 1),
            source("b", 2),
            source("c", 3),
            source("d", 1),
            source("e", 5),
            source("g", 1),
            source("f", 1),
        ];
        list[3].filtered = true;
        let next = |gone: &[&str]| {
            let gone = gone.iter().map(|id| SharedString::from(*id)).collect::<Vec<_>>();
            next_source(&list, &gone, |a, b| (a, b) == ("a", "g")).map(|id| id.to_string())
        };
        // Not the one that has to be fetched, not from peers, not the hidden one, and not
        // the same link under another name.
        assert_eq!(next(&["a"]).as_deref(), Some("f"));
        // From the top after the last one, and none twice.
        assert_eq!(next(&["f"]).as_deref(), Some("a"));
        assert_eq!(next(&["a", "f"]), None);
        // From peers: a ready one is as good.
        assert_eq!(next(&["c"]).as_deref(), Some("g"));
        // Waiting ones never by themselves, even after another.
        assert_eq!(next(&["b"]).as_deref(), Some("g"));
        // A trailer, or a film of your own.
        assert_eq!(next(&["trailer"]), None);
        assert_eq!(next(&[]), None);
    }

    #[test]
    fn a_message_is_no_source_to_go_on_with() {
        let mut list = vec![source("a", 0), source("note", 0), source("b", 0)];
        list[1].plain = true;
        assert_eq!(next_source(&list, &["a".into()], |_, _| false).as_deref(), Some("b"));
    }
}
