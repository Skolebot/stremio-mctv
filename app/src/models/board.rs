use crate::models::details::{load_meta_details_for_video, open_details_route};
use crate::models::{
    CatalogScope, Fingerprint, SyncFingerprint, catalog_name_index, clear_sync_fingerprint,
    HOME_ROW, fingerprint_catalog_projection,
    library_details_video_id, patch_sections, project_catalog_section, queue_visible_catalog,
    spawn_catalog_visibility_loader, sync_fingerprint_changed,
};
use crate::image_cache::{self, Size};
use crate::{AppModel, MainWindow, NavigationController};
use crate::{BoardSection, MediaCardItem};
use core_env::DesktopEnv;
use slint::{ComponentHandle, Model};
use std::sync::{Arc, Mutex, OnceLock};

use stremio_core::{
    models::{
        catalogs_with_extra::CatalogsWithExtra, common::Loadable, continue_watching_preview::ContinueWatchingPreview,
    },
    runtime::{
        Runtime, RuntimeAction,
        msg::{Action, ActionCtx, ActionLoad},
    },
    types::addon::Descriptor,
    types::library::LibraryItem,
    types::resource::MetaItemPreview,
    types::streams::StreamsItemKey,
};
use url::Url;

/// How many movies and how many shows the banner takes.
const FEATURED_OF_EACH: usize = 3;

static LAST_SYNC_STATE: OnceLock<Mutex<Option<SyncFingerprint>>> = OnceLock::new();

pub fn setup(
    ui: &MainWindow,
    runtime: &Arc<Runtime<DesktopEnv, AppModel>>,
    navigation: &NavigationController,
) {
    let ui_weak = ui.as_weak();
    let catalog_loader = spawn_catalog_visibility_loader(runtime, CatalogScope::Board);

    ui.on_board_catalog_visible(move |index| {
        queue_visible_catalog(&catalog_loader, index);
    });

    // A row that is still empty after a few seconds asks again: the one request
    // made when it first appears can be lost while a profile is still loading.
    ui.on_board_catalog_retry({
        let runtime = runtime.clone();
        let ui_weak = ui_weak.clone();
        let loader = spawn_catalog_visibility_loader(&runtime, CatalogScope::Board);
        move |index| {
            tracing::info!(index, "a home row is still empty; asking again");
            queue_visible_catalog(&loader, index);
            if let Some(ui) = ui_weak.upgrade() {
                resync(&ui, &ui_weak, &runtime);
            }
        }
    });

    ui.on_board_featured_play({
        let runtime = runtime.clone();
        let ui_weak = ui_weak.clone();
        let navigation = navigation.clone();
        move |id, media_type| {
            let id = id.to_string();
            if let Some(ui) = ui_weak.upgrade() {
                open_details_route(&ui, &runtime, &navigation, &id);
                // Play means play: its page starts the best source as soon as there is one.
                ui.set_detail_asked(true);
            }
            load_meta_details_for_video(&runtime, id, Some(media_type.to_string()), None);
        }
    });

    ui.on_board_featured_library({
        let runtime = runtime.clone();
        let ui_weak = ui_weak.clone();
        move |id, _media_type| {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let featured = ui.get_board_featured();
            let Some(row) = (0..featured.row_count()).find(|&row| {
                featured
                    .row_data(row)
                    .is_some_and(|item| item.id == id)
            }) else {
                return;
            };
            let id = id.to_string();
            let (kept, preview) = {
                let Ok(model) = runtime.model() else {
                    return;
                };
                (is_kept(&model.ctx.library.items, &id), find_preview(&model.board, &id).cloned())
            };
            let action = if kept {
                ActionCtx::RemoveFromLibrary(id)
            } else if let Some(preview) = preview {
                ActionCtx::AddToLibrary(preview)
            } else {
                return;
            };
            if let Some(mut item) = featured.row_data(row) {
                item.in_library = !kept;
                featured.set_row_data(row, item);
            }
            let runtime = runtime.clone();
            tokio::spawn(async move {
                runtime.dispatch(RuntimeAction {
                    field: None,
                    action: Action::Ctx(action),
                });
            });
        }
    });

    ui.on_board_item_selected({
        let runtime = runtime.clone();
        let ui_weak = ui_weak.clone();
        let navigation = navigation.clone();
        move |id, media_type, video_id| {
            let id = id.to_string();
            if let Some(ui) = ui_weak.upgrade() {
                open_details_route(&ui, &runtime, &navigation, &id);
            }
            let media_type = media_type.to_string();
            let video_id = (!video_id.is_empty()).then(|| video_id.to_string());
            load_meta_details_for_video(&runtime, id, Some(media_type), video_id);
        }
    });

    ui.on_remove_continue_watching({
        let runtime = runtime.clone();
        move |id| {
            let rt = runtime.clone();
            let id = id.to_string();
            tokio::spawn(async move {
                rt.dispatch(RuntimeAction {
                    field: None,
                    action: Action::Ctx(ActionCtx::RewindLibraryItem(id.clone())),
                });
                rt.dispatch(RuntimeAction {
                    field: None,
                    action: Action::Ctx(ActionCtx::DismissNotificationItem(id)),
                });
            });
        }
    });

    ui.on_board_see_all_continue_watching({
        let ui_weak = ui_weak.clone();
        move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.invoke_tab_changed(2);
            }
        }
    });

    ui.on_board_see_all_clicked({
        let runtime = runtime.clone();
        let ui_weak = ui_weak.clone();
        move |catalog_index| {
            let Ok(catalog_index) = usize::try_from(catalog_index) else {
                return;
            };
            let request = runtime.model().ok().and_then(|model| {
                model
                    .board
                    .catalogs
                    .get(catalog_index)
                    .and_then(|catalog| catalog.first())
                    .map(|page| page.request.clone())
            });
            let Some(request) = request else {
                tracing::warn!(catalog_index, "cannot navigate to a missing Board catalog");
                return;
            };
            runtime.dispatch(RuntimeAction {
                field: None,
                action: Action::Load(ActionLoad::CatalogWithFilters(Some(
                    stremio_core::models::catalog_with_filters::Selected { request },
                ))),
            });
            if let Some(ui) = ui_weak.upgrade() {
                ui.invoke_tab_changed(1);
            }
        }
    });

    ui.on_board_play_clicked({
        let runtime = runtime.clone();
        let ui_weak = ui_weak.clone();
        let navigation = navigation.clone();
        move |id| {
            let id = id.to_string();
            // Extract needed data while holding the model read lock, then drop
            // the lock before dispatching (which acquires a write lock).
            let play_info = runtime.model().ok().and_then(|model| {
                model
                    .continue_watching_preview
                    .items
                    .iter()
                    .find(|i| i.library_item.id == id)
                    .map(|item| {
                        let video_id = library_details_video_id(
                            item.library_item.state.video_id.as_deref(),
                            item.library_item.state.time_offset,
                            item.library_item.behavior_hints.default_video_id.as_deref(),
                            false,
                        );
                        let saved_stream = item
                            .library_item
                            .state
                            .video_id
                            .as_ref()
                            .and_then(|video_id| {
                                model.ctx.streams.items.get(&StreamsItemKey {
                                    meta_id: item.library_item.id.clone(),
                                    video_id: video_id.clone(),
                                })
                            })
                            .cloned();
                        (
                            item.library_item.r#type.clone(),
                            video_id.map(String::from),
                            saved_stream,
                        )
                    })
            });
            // Read lock is now dropped — safe to dispatch and navigate.
            if let Some((_media_type, _video_id, Some(saved_stream))) = play_info.as_ref() {
                if let Some(ui) = ui_weak.upgrade() {
                    crate::deep_link::open_saved_stream(
                        &ui,
                        &runtime,
                        &navigation,
                        saved_stream.clone(),
                    );
                }
                return;
            }
            if let Some((media_type, video_id, _saved_stream)) = play_info {
                load_meta_details_for_video(&runtime, id.clone(), Some(media_type), video_id);
            }
            if let Some(ui) = ui_weak.upgrade() {
                open_details_route(&ui, &runtime, &navigation, &id);
            }
        }
    });

    ui.on_board_dismiss_server_warning({
        let ui_weak = ui_weak.clone();
        move || {
            if let Err(error) = open::that("https://www.stremio.com/download-service") {
                tracing::warn!(%error, "could not open the streaming-service download page");
            }
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_board_show_server_warning(false);
            }
        }
    });

    ui.on_board_reload_server({
        let runtime = runtime.clone();
        let ui_weak = ui_weak.clone();
        move || {
            let dismissed_until = chrono::Utc::now()
                .checked_add_months(chrono::Months::new(1))
                .unwrap_or_else(chrono::Utc::now);
            crate::models::settings::update_profile_settings(&runtime, |settings| {
                settings.streaming_server_warning_dismissed = Some(dismissed_until);
            });
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_board_show_server_warning(false);
            }
        }
    });

    ui.on_board_open_server_settings({
        let runtime = runtime.clone();
        let ui_weak = ui_weak.clone();
        move || {
            let dismissed_until = chrono::Utc::now()
                .checked_add_months(chrono::Months::new(600))
                .unwrap_or_else(chrono::Utc::now);
            crate::models::settings::update_profile_settings(&runtime, |settings| {
                settings.streaming_server_warning_dismissed = Some(dismissed_until);
            });
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_board_show_server_warning(false);
            }
        }
    });
}

/// Home again, after its rows were put in another order.
pub fn again(ui: &MainWindow, runtime: &Arc<Runtime<DesktopEnv, AppModel>>) {
    resync(ui, &ui.as_weak(), runtime);
}

/// Draws the home page again from what Core holds now, even if it looks unchanged.
fn resync(
    ui: &MainWindow,
    ui_weak: &slint::Weak<MainWindow>,
    runtime: &Arc<Runtime<DesktopEnv, AppModel>>,
) {
    let snapshot = runtime.model().ok().map(|model| {
        (
            model.continue_watching_preview.clone(),
            model.board.clone(),
            model.ctx.profile.addons.clone(),
        )
    });
    if let Some((continue_watching, board, addons)) = snapshot {
        clear_sync_fingerprint(&LAST_SYNC_STATE);
        sync(ui, &continue_watching, &board, &addons, ui_weak, runtime);
    }
}

/// Metahub, where Cinemeta itself keeps its pictures, has them by IMDb id.
pub(crate) fn metahub_picture(kind: &str, id: &str) -> Option<String> {
    let id = id.split(':').next().unwrap_or(id);
    let digits = id.strip_prefix("tt")?;
    (!digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| format!("https://images.metahub.space/{kind}/medium/{id}/img"))
}

/// The full-size version of one of Metahub's pictures, for the banner.
pub(super) fn sharper(url: &str) -> Option<String> {
    url.contains("images.metahub.space/background/medium/")
        .then(|| url.replace("/background/medium/", "/background/large/"))
}

fn is_kept(items: &std::collections::HashMap<String, LibraryItem>, id: &str) -> bool {
    items.get(id).is_some_and(|item| !item.removed)
}

fn find_preview<'a>(board: &'a CatalogsWithExtra, id: &str) -> Option<&'a MetaItemPreview> {
    board
        .catalogs
        .iter()
        .flatten()
        .filter_map(|page| page.content.as_ref().and_then(Loadable::ready))
        .flatten()
        .find(|item| item.id == id)
}

/// Whether one episode comes right after the other: only then is it sure which one is next.
fn follows(before: &str, video: &str) -> bool {
    let number = |video: &str| {
        let mut parts = video.rsplit(':');
        let episode = parts.next()?.parse::<u32>().ok()?;
        Some((parts.next()?.parse::<u32>().ok()?, episode))
    };
    match (number(before), number(video)) {
        (Some((s, e)), Some((season, episode))) => {
            (season == s && episode == e + 1) || (season == s + 1 && episode == 1)
        }
        _ => false,
    }
}

/// What the wide card says under the title: "S1, E4 · 23 min left".
fn progress_words(media_type: &str, video_id: Option<&str>, offset_ms: u64, duration_ms: u64) -> String {
    let mut words = Vec::with_capacity(2);
    if media_type != "movie"
        && let Some(video_id) = video_id
    {
        let mut parts = video_id.rsplit(':');
        if let (Some(Ok(episode)), Some(Ok(season)), Some(_)) = (
            parts.next().map(str::parse::<u32>),
            parts.next().map(str::parse::<u32>),
            parts.next(),
        ) {
            if video_id.starts_with("tt") {
                words.push(format!("S{season}, E{episode}"));
            } else {
                words.push(format!("E{episode}"));
            }
        }
    }
    let left = duration_ms.saturating_sub(offset_ms).div_ceil(60_000);
    if duration_ms > 0 && left > 0 {
        words.push(match (left / 60, left % 60) {
            (0, minutes) => format!("{minutes} min left"),
            (hours, 0) => format!("{hours} h left"),
            (hours, minutes) => format!("{hours} h {minutes} min left"),
        });
    }
    words.join(" · ")
}

/// The banner: the first few of the first movie row and the first series row,
/// in turn. Only titles with a wide picture can be up there.
fn featured_items(
    board: &CatalogsWithExtra,
    library: &std::collections::HashMap<String, LibraryItem>,
) -> Vec<crate::FeaturedItem> {
    let order = crate::home_rows::order(board);
    let first_of = |media_type: &str| {
        order
            .iter()
            .filter_map(|(index, _)| board.catalogs.get(*index))
            .filter_map(|catalog| catalog.first())
            .filter(|page| page.request.path.r#type == media_type)
            .find_map(|page| page.content.as_ref().and_then(Loadable::ready))
    };
    let pick = |items: Option<&Vec<MetaItemPreview>>, kind: &str| {
        items
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let backdrop = item
                    .background
                    .as_ref()
                    .map(|url| url.to_string())
                    .or_else(|| metahub_picture("background", &item.id))?;
                let logo = item
                    .logo
                    .as_ref()
                    .map(|url| url.to_string())
                    .or_else(|| metahub_picture("logo", &item.id))
                    .unwrap_or_default();
                let facts = [
                    Some(kind.to_owned()),
                    item.links
                        .iter()
                        .find(|link| link.category == "Genres")
                        .map(|link| link.name.clone()),
                    item.release_info.clone().filter(|info| !info.is_empty()),
                    item.runtime.clone().filter(|runtime| !runtime.is_empty()),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("  ·  ");
                Some(crate::FeaturedItem {
                    id: item.id.as_str().into(),
                    media_type: item.r#type.as_str().into(),
                    title: item.name.as_str().into(),
                    facts: facts.into(),
                    description: item.description.as_deref().unwrap_or_default().into(),
                    backdrop: image_cache::kept(Size::Full, &backdrop),
                    sharp_url: sharper(&backdrop).unwrap_or_default().into(),
                    backdrop_url: backdrop.into(),
                    logo: image_cache::kept(Size::Full, &logo),
                    logo_url: logo.into(),
                    in_library: is_kept(library, &item.id),
                })
            })
            .take(FEATURED_OF_EACH)
            .collect::<Vec<_>>()
    };
    let mut movies = pick(first_of("movie"), "Movie").into_iter();
    let mut series = pick(first_of("series"), "TV Show").into_iter();
    let mut featured = Vec::with_capacity(2 * FEATURED_OF_EACH);
    for _ in 0..FEATURED_OF_EACH {
        featured.extend(movies.next());
        featured.extend(series.next());
    }
    featured
}

/// Replaces the banner's titles only when they are others than before, so that
/// it doesn't jump back while the rows below are still loading.
fn show_featured(ui: &MainWindow, featured: Vec<crate::FeaturedItem>) {
    if featured.is_empty() {
        return;
    }
    let shown = ui.get_board_featured();
    let same = shown.row_count() == featured.len()
        && featured
            .iter()
            .enumerate()
            .all(|(row, item)| shown.row_data(row).is_some_and(|old| old.id == item.id));
    if !same {
        ui.set_board_featured(slint::ModelRc::new(slint::VecModel::from(featured)));
        return;
    }
    // The pictures stay: the sharp one may be there already.
    for (row, item) in featured.into_iter().enumerate() {
        let Some(mut old) = shown.row_data(row) else {
            continue;
        };
        if old.in_library != item.in_library
            || old.title != item.title
            || old.facts != item.facts
            || old.description != item.description
        {
            old.in_library = item.in_library;
            old.title = item.title;
            old.facts = item.facts;
            old.description = item.description;
            shown.set_row_data(row, old);
        }
    }
}

/// The banner's + and ✓, after something was added or removed on another page.
pub fn refresh_kept(ui: &MainWindow, runtime: &Arc<Runtime<DesktopEnv, AppModel>>) {
    let Ok(model) = runtime.model() else {
        return;
    };
    let shown = ui.get_board_featured();
    for row in 0..shown.row_count() {
        if let Some(mut item) = shown.row_data(row) {
            let kept = is_kept(&model.ctx.library.items, &item.id);
            if item.in_library != kept {
                item.in_library = kept;
                shown.set_row_data(row, item);
            }
        }
    }
}

#[tracing::instrument(skip_all)]
#[cfg_attr(feature = "profiling", hotpath::measure)]
pub fn sync(
    ui: &MainWindow,
    continue_watching: &ContinueWatchingPreview,
    board: &CatalogsWithExtra,
    addons: &[Descriptor],
    _ui_weak: &slint::Weak<MainWindow>,
    runtime: &Arc<Runtime<DesktopEnv, AppModel>>,
) {
    // Which of them can go on at once, from the source they were last watched from.
    let mut can_play = vec![false; continue_watching.items.len()];
    // A show that was seen to its end, until new episodes came: the one after the last that was seen, if it is there.
    let mut comes_next: Vec<Option<String>> = vec![None; continue_watching.items.len()];
    if let Ok(model) = runtime.model() {
        let show_warning = model
            .ctx
            .profile
            .settings
            .streaming_server_warning_dismissed
            .is_none_or(|dismissed_until| dismissed_until < chrono::Utc::now())
            && matches!(
                &model.streaming_server.settings,
                stremio_core::models::common::Loadable::Err(_)
            );
        ui.set_board_show_server_warning(show_warning);
        for ((item, can_play), comes_next) in continue_watching.items.iter().zip(&mut can_play).zip(&mut comes_next) {
            let library_item = &item.library_item;
            if library_item.state.time_offset == 0 {
                let news = model.ctx.notifications.items.get(&library_item.id);
                let last = library_item.state.video_id.as_deref().unwrap_or_default();
                *comes_next = news.and_then(|news| news.values().find(|one| follows(last, &one.video_id))).map(|one| one.video_id.clone());
                continue;
            }
            *can_play = library_item.state.video_id.as_ref().is_some_and(|video_id| {
                model.ctx.streams.items.contains_key(&StreamsItemKey {
                    meta_id: library_item.id.clone(),
                    video_id: video_id.clone(),
                })
            });
        }
    }

    let mut fingerprint = Fingerprint::new();
    for (item, can_play) in continue_watching.items.iter().zip(&can_play) {
        let library_item = &item.library_item;
        fingerprint.bool(*can_play);
        fingerprint.str(&library_item.id);
        fingerprint.str(&library_item.r#type);
        fingerprint.optional_str(library_item.state.video_id.as_deref());
        fingerprint.optional_str(library_item.behavior_hints.default_video_id.as_deref());
        fingerprint.str(&library_item.name);
        fingerprint.optional_str(library_item.poster.as_ref().map(Url::as_str));
        fingerprint.u64(library_item.progress().to_bits());
        fingerprint.usize(item.notifications);
    }
    for next in &comes_next {
        fingerprint.optional_str(next.as_deref());
    }
    for addon in addons {
        fingerprint.str(addon.transport_url.as_str());
        for catalog in &addon.manifest.catalogs {
            fingerprint.str(&catalog.id);
            fingerprint.str(&catalog.r#type);
            fingerprint.optional_str(catalog.name.as_deref());
        }
    }
    fingerprint_catalog_projection(&mut fingerprint, board, HOME_ROW);
    fingerprint.u64(crate::friends::turn());
    if !sync_fingerprint_changed(&LAST_SYNC_STATE, fingerprint.finish()) {
        return;
    }

    // 1. Sync Continue Watching
    let continue_watching_items: Vec<MediaCardItem> = {
        let _span = tracing::info_span!("sync_continue_watching").entered();
        let mut items = Vec::with_capacity(continue_watching.items.len());
        for ((item, can_play), comes_next) in continue_watching.items.iter().zip(can_play).zip(comes_next) {
            let library_item = &item.library_item;
            let prog = library_item.progress();
            let poster_url = library_item.poster.as_ref().map(Url::as_str).unwrap_or_default();
            // A channel goes on for ever: no minutes left, and a sign for a picture.
            let live = crate::live_guide::is_live(&library_item.r#type);
            // (A title without a wide picture shows the upper part of its poster.)
            let backdrop_url = metahub_picture("background", &library_item.id)
                .unwrap_or_else(|| if live { String::new() } else { poster_url.to_owned() });
            items.push(MediaCardItem {
                id: library_item.id.as_str().into(),
                media_type: library_item.r#type.as_str().into(),
                video_id: library_details_video_id(
                    library_item.state.video_id.as_deref(),
                    library_item.state.time_offset,
                    library_item.behavior_hints.default_video_id.as_deref(),
                    false,
                )
                .unwrap_or_default()
                .into(),
                title: crate::live_guide::plain_name(&library_item.r#type, &library_item.name).as_ref().into(),
                poster_url: poster_url.into(),
                poster: image_cache::kept(Size::Card, poster_url),
                live,
                description: if library_item.state.time_offset == 0 {
                    progress_words(&library_item.r#type, comes_next.as_deref(), 0, 0)
                } else {
                    let (at, whole) = crate::position::of_item(
                        library_item.state.time_offset,
                        library_item.state.duration,
                    );
                    progress_words(
                        &library_item.r#type,
                        library_item.state.video_id.as_deref(),
                        crate::position::for_core(at),
                        crate::position::for_core(whole),
                    )
                }
                .into(),
                show_checkmark: false,
                show_progress: prog > 0.0 && !live,
                progress_value: (prog / 100.0).clamp(0.0, 1.0) as f32,
                new_videos: i32::try_from(item.notifications.min(99)).unwrap_or(99),
                can_play,
                backdrop: image_cache::kept(Size::Wide, &backdrop_url),
                backdrop_url: backdrop_url.into(),
                ..Default::default()
            });
        }
        items
    };
    let has_continue_watching = !continue_watching_items.is_empty();
    let continue_watching_model =
        slint::ModelRc::new(slint::VecModel::from(continue_watching_items));
    ui.set_board_continue_watching(continue_watching_model.clone());

    let featured = runtime
        .model()
        .ok()
        .map(|model| featured_items(board, &model.ctx.library.items));
    show_featured(ui, featured.unwrap_or_default());

    // 2. Sync Board Sections
    let board_sections = {
        let _span = tracing::info_span!("sync_board_sections").entered();
        let catalog_names = catalog_name_index(addons);
        let mut board_sections =
            Vec::with_capacity(board.catalogs.len() + if has_continue_watching { 1 } else { 0 });
        if has_continue_watching {
            board_sections.push(BoardSection {
                title: "Continue watching".into(),
                r_type: "".into(),
                catalog_id: "".into(),
                addon_base: "".into(),
                catalog_index: -1,
                loading: false,
                error_message: "".into(),
                items: continue_watching_model,
                is_continue_watching: true,
                poster_shape: "poster".into(),
            });
        }
        let friends = runtime.model().map(|model| crate::friends::cards(&model)).unwrap_or_default();
        if !friends.is_empty() {
            board_sections.push(BoardSection {
                catalog_index: crate::friends::ROW,
                items: slint::ModelRc::new(slint::VecModel::from(friends)),
                poster_shape: "poster".into(),
                ..Default::default()
            });
        }
        for (catalog_index, own_title) in crate::home_rows::order(board) {
            let catalog = &board.catalogs[catalog_index];
            let Some(page) = catalog.first() else {
                continue;
            };
            let catalog_name = catalog_names
                .get(&(
                    page.request.base.as_str(),
                    page.request.path.id.as_str(),
                    page.request.path.r#type.as_str(),
                ))
                .copied()
                .unwrap_or(page.request.path.id.as_str());
            if let Some(mut section) = project_catalog_section(catalog_index, catalog, catalog_name, HOME_ROW) {
                if let Some(title) = own_title {
                    section.title = title.into();
                }
                board_sections.push(section);
            }
        }
        board_sections
    };

    if let Some(sections) = patch_sections(&ui.get_board_sections(), board_sections) {
        ui.set_board_sections(slint::ModelRc::new(slint::VecModel::from(sections)));
    }
}

#[cfg(test)]
mod tests {
    use super::{follows, metahub_picture, progress_words};

    #[test]
    fn what_comes_next_is_only_said_when_it_is_sure() {
        assert!(follows("tt0903747:1:3", "tt0903747:1:4"));
        assert!(follows("tt0903747:1:10", "tt0903747:2:1"));
        assert!(!follows("tt0903747:1:3", "tt0903747:1:10"));
        assert!(!follows("tt0903747:1:3", "tt0903747:0:3"));
        assert!(!follows("", "tt0903747:1:1"));
    }

    #[test]
    fn progress_is_said_like_on_a_mac() {
        let minutes = |count: u64| count * 60_000;
        assert_eq!(
            progress_words("series", Some("tt0903747:1:4"), minutes(20), minutes(43)),
            "S1, E4 · 23 min left"
        );
        assert_eq!(
            progress_words("movie", Some("tt0133093"), minutes(4), minutes(136)),
            "2 h 12 min left"
        );
        assert_eq!(progress_words("movie", None, minutes(0), minutes(120)), "2 h left");
        assert_eq!(progress_words("series", Some("kitsu:12:3"), 0, 0), "E3");
        assert_eq!(progress_words("movie", None, 5, 0), "");
    }

    #[test]
    fn only_imdb_ids_have_metahub_pictures() {
        assert_eq!(
            metahub_picture("logo", "tt0133093:1:2").as_deref(),
            Some("https://images.metahub.space/logo/medium/tt0133093/img")
        );
        assert_eq!(metahub_picture("logo", "kitsu:1"), None);
        assert_eq!(metahub_picture("logo", "tt"), None);
        assert_eq!(metahub_picture("logo", "tt12/../x"), None);
    }
}
