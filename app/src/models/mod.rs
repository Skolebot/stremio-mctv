pub mod addons;
pub mod auth;
pub mod board;
pub mod calendar;
pub mod channel;
pub mod details;
pub mod discover;
pub mod events;
pub mod ideas;
pub mod library;
pub mod live;
pub mod onboarding;
pub mod pagination;
pub(crate) mod related;
pub mod search;
pub mod settings;

use crate::image_cache::{self, Size};
use crate::{
    AddonItem, AppModel, AppModelField, BoardSection, CalendarMediaItem, EpisodeItem, MainWindow,
    MediaCardItem,
};
use core_env::DesktopEnv;
use slint::{ComponentHandle, Model, ModelRc};
use std::{
    collections::HashMap,
    ops::Range,
    sync::{Arc, Mutex, OnceLock},
};
use stremio_core::{
    models::{
        catalogs_with_extra::{Catalog, CatalogsWithExtra},
        common::{Loadable, ResourceError},
    },
    runtime::{
        EnvError, Runtime, RuntimeAction,
        msg::{Action, ActionCatalogsWithExtra},
    },
    types::{addon::Descriptor, resource::MetaItemPreview},
};

/// How many titles a row has. (Cards exist only for those in view, so more of
/// them cost next to nothing.)
pub(crate) const HOME_ROW: usize = 24;
pub(crate) const SEARCH_ROW: usize = 60;
/// So many of a row's posters are asked for before the row is in view.
const POSTERS_AHEAD: usize = 10;
const CATALOG_PRELOAD_ROWS: usize = 5;
const CATALOG_VISIBILITY_QUEUE_CAPACITY: usize = 32;

#[derive(Clone, Copy, Debug)]
pub(crate) enum CatalogScope {
    Board,
    Search,
}

impl CatalogScope {
    fn catalogs(self, model: &AppModel) -> &CatalogsWithExtra {
        match self {
            Self::Board => &model.board,
            Self::Search => &model.search,
        }
    }

    fn field(self) -> AppModelField {
        match self {
            Self::Board => AppModelField::Board,
            Self::Search => AppModelField::Search,
        }
    }
}

pub(crate) type SyncFingerprint = [u8; 32];

pub(crate) struct Fingerprint(blake3::Hasher);

impl Fingerprint {
    pub(crate) fn new() -> Self {
        Self(blake3::Hasher::new())
    }

    pub(crate) fn str(&mut self, value: &str) {
        self.usize(value.len());
        self.0.update(value.as_bytes());
    }

    pub(crate) fn bytes(&mut self, value: &[u8]) {
        self.usize(value.len());
        self.0.update(value);
    }

    pub(crate) fn optional_str(&mut self, value: Option<&str>) {
        self.bool(value.is_some());
        if let Some(value) = value {
            self.str(value);
        }
    }

    pub(crate) fn bool(&mut self, value: bool) {
        self.0.update(&[u8::from(value)]);
    }

    pub(crate) fn usize(&mut self, value: usize) {
        self.0.update(&value.to_le_bytes());
    }

    pub(crate) fn u64(&mut self, value: u64) {
        self.0.update(&value.to_le_bytes());
    }

    pub(crate) fn finish(self) -> SyncFingerprint {
        *self.0.finalize().as_bytes()
    }
}

pub(crate) fn sync_fingerprint_changed(
    cache: &OnceLock<Mutex<Option<SyncFingerprint>>>,
    fingerprint: SyncFingerprint,
) -> bool {
    let cache = cache.get_or_init(|| Mutex::new(None));
    let mut previous = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if previous.as_ref() == Some(&fingerprint) {
        false
    } else {
        *previous = Some(fingerprint);
        true
    }
}

pub(crate) fn clear_sync_fingerprint(cache: &OnceLock<Mutex<Option<SyncFingerprint>>>) {
    if let Some(cache) = cache.get() {
        *cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }
}

pub(crate) fn profile_addons_fingerprint(addons: &[Descriptor]) -> SyncFingerprint {
    let mut fingerprint = Fingerprint::new();
    for addon in addons {
        fingerprint.str(addon.transport_url.as_str());
        fingerprint.str(&addon.manifest.id);
        fingerprint.str(&addon.manifest.name);
        fingerprint.optional_str(addon.manifest.description.as_deref());
        fingerprint.optional_str(addon.manifest.logo.as_ref().map(url::Url::as_str));
        fingerprint.u64(addon.manifest.version.major);
        fingerprint.u64(addon.manifest.version.minor);
        fingerprint.u64(addon.manifest.version.patch);
        fingerprint.str(addon.manifest.version.pre.as_str());
        fingerprint.str(addon.manifest.version.build.as_str());
        for addon_type in &addon.manifest.types {
            fingerprint.str(addon_type);
        }
        fingerprint.bool(addon.manifest.behavior_hints.configurable);
        fingerprint.bool(addon.manifest.behavior_hints.configuration_required);
        for catalog in &addon.manifest.catalogs {
            fingerprint.str(&catalog.id);
            fingerprint.str(&catalog.r#type);
            fingerprint.optional_str(catalog.name.as_deref());
        }
    }
    fingerprint.finish()
}

pub(crate) fn profile_catalogs_fingerprint(addons: &[Descriptor]) -> SyncFingerprint {
    let mut fingerprint = Fingerprint::new();
    for addon in addons {
        fingerprint.str(addon.transport_url.as_str());
        fingerprint.str(&addon.manifest.id);
        for catalog in &addon.manifest.catalogs {
            fingerprint.str(&catalog.id);
            fingerprint.str(&catalog.r#type);
            fingerprint.optional_str(catalog.name.as_deref());
        }
    }
    fingerprint.finish()
}

pub(crate) fn catalog_name_index(addons: &[Descriptor]) -> HashMap<(&str, &str, &str), &str> {
    let entry_count = addons
        .iter()
        .map(|addon| addon.manifest.catalogs.len())
        .sum();
    let mut names = HashMap::with_capacity(entry_count);
    for addon in addons {
        for catalog in &addon.manifest.catalogs {
            names.insert(
                (
                    addon.transport_url.as_str(),
                    catalog.id.as_str(),
                    catalog.r#type.as_str(),
                ),
                catalog.name.as_deref().unwrap_or(catalog.id.as_str()),
            );
        }
    }
    names
}

/// Turns visible virtual-list rows into one coalesced, bounded Core range load.
/// The Core range uses an inclusive `end`, despite being represented by `Range`.
pub(crate) fn spawn_catalog_visibility_loader(
    runtime: &Arc<Runtime<DesktopEnv, AppModel>>,
    scope: CatalogScope,
) -> tokio::sync::mpsc::Sender<usize> {
    let (sender, mut receiver) =
        tokio::sync::mpsc::channel::<usize>(CATALOG_VISIBILITY_QUEUE_CAPACITY);
    let runtime = Arc::clone(runtime);
    tokio::spawn(async move {
        while let Some(first_index) = receiver.recv().await {
            // Let delegates created in the same Slint layout pass enqueue
            // their indices before draining, producing one Core range action.
            tokio::task::yield_now().await;
            let mut first_visible = first_index;
            let mut last_visible = first_index;
            while let Ok(index) = receiver.try_recv() {
                first_visible = first_visible.min(index);
                last_visible = last_visible.max(index);
            }

            let range = runtime.model().ok().and_then(|model| {
                visible_catalog_load_range(scope.catalogs(&model), first_visible, last_visible)
            });
            let Some(range) = range else {
                continue;
            };

            tracing::debug!(?scope, ?range, "loading visible addon catalog rows");
            runtime.dispatch(RuntimeAction {
                field: Some(scope.field()),
                action: Action::CatalogsWithExtra(ActionCatalogsWithExtra::LoadRange(range)),
            });
        }
    });
    sender
}

pub(crate) fn queue_visible_catalog(sender: &tokio::sync::mpsc::Sender<usize>, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    // A full queue already contains more visible rows than a viewport can
    // display. Dropping another index keeps the UI callback non-blocking; the
    // worker coalesces the queued indices into a preload window.
    let _ = sender.try_send(index);
}

fn visible_catalog_load_range(
    catalogs: &CatalogsWithExtra,
    first_visible: usize,
    last_visible: usize,
) -> Option<Range<usize>> {
    catalogs.selected.as_ref()?;
    bounded_catalog_load_range(
        catalogs.catalogs.len(),
        first_visible,
        last_visible,
        |index| {
            catalogs.catalogs[index]
                .first()
                .is_none_or(|page| page.content.is_none())
        },
    )
}

fn bounded_catalog_load_range(
    catalog_count: usize,
    first_visible: usize,
    last_visible: usize,
    mut is_unloaded: impl FnMut(usize) -> bool,
) -> Option<Range<usize>> {
    if catalog_count == 0 || first_visible >= catalog_count {
        return None;
    }
    let last_visible = last_visible.max(first_visible).min(catalog_count - 1);
    let start = first_visible.saturating_sub(CATALOG_PRELOAD_ROWS);
    let end = last_visible
        .saturating_add(CATALOG_PRELOAD_ROWS)
        .min(catalog_count - 1);
    (start..=end)
        .any(&mut is_unloaded)
        .then_some(start..end.saturating_add(1))
}

pub(crate) fn fingerprint_catalog_projection(
    fingerprint: &mut Fingerprint,
    catalogs: &CatalogsWithExtra,
    most: usize,
) {
    fingerprint.usize(catalogs.catalogs.len());
    for catalog in &catalogs.catalogs {
        fingerprint.usize(catalog.len());
        let mut remaining_items = most;
        for page in catalog {
            fingerprint.str(page.request.base.as_str());
            fingerprint.str(&page.request.path.r#type);
            fingerprint.str(&page.request.path.id);
            for extra in &page.request.path.extra {
                fingerprint.str(&extra.name);
                fingerprint.str(&extra.value);
            }
            match &page.content {
                None => fingerprint.u64(0),
                Some(Loadable::Loading) => fingerprint.u64(1),
                Some(Loadable::Ready(items)) => {
                    fingerprint.u64(2);
                    for item in items.iter().take(remaining_items) {
                        fingerprint.str(&item.id);
                        fingerprint.str(&item.r#type);
                        fingerprint.str(&item.name);
                        fingerprint.optional_str(item.poster.as_ref().map(url::Url::as_str));
                        fingerprint.optional_str(item.release_info.as_deref());
                        fingerprint.optional_str(item.behavior_hints.default_video_id.as_deref());
                    }
                    remaining_items =
                        remaining_items.saturating_sub(items.len().min(remaining_items));
                }
                Some(Loadable::Err(error)) => {
                    fingerprint.u64(3);
                    fingerprint.str(&error.to_string());
                }
            }
        }
    }
}

/// What a kind of title is called, many of them.
pub(crate) fn kind_title(kind: &str) -> String {
    match kind {
        "movie" => "Movies".to_owned(),
        "series" => "TV Shows".to_owned(),
        "channel" => "Channels".to_owned(),
        "tv" => "TV Channels".to_owned(),
        other => {
            let mut letters = other.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        }
    }
}

/// "Popular" and movies: "Popular Movies". A name that says so itself stays as it is.
pub(crate) fn row_title(name: &str, kind: &str) -> String {
    let lower = name.to_lowercase();
    let said: &[&str] = match kind {
        "movie" => &["movie", "film", "cinema"],
        "series" => &["series", "show", "tv", "episode"],
        "channel" | "tv" => &["channel", "tv"],
        other => &[other],
    };
    if said.iter().any(|word| lower.contains(word)) {
        name.to_owned()
    } else {
        format!("{name} {}", kind_title(kind))
    }
}

/// What went wrong with an add-on, for people. (The log has it word for word.)
pub(crate) fn in_words(error: &ResourceError) -> &'static str {
    match error {
        ResourceError::EmptyContent => "There’s nothing here.",
        ResourceError::Env(error) => trouble_in_words(error),
        ResourceError::UnexpectedResponse(_) => "This addon has a problem.",
    }
}

pub(crate) fn trouble_in_words(error: &EnvError) -> &'static str {
    match error {
        EnvError::Fetch(_) => "This addon isn’t answering. It may be down, or you’re offline.",
        _ => "This addon has a problem.",
    }
}

/// Projects exactly one lightweight Slint row for one Core catalog. Unloaded
/// catalogs remain in the model as placeholders so ListView virtualization can
/// request them as they approach the viewport.
pub(crate) fn project_catalog_section(
    catalog_index: usize,
    catalog: &Catalog<MetaItemPreview>,
    catalog_name: &str,
    most: usize,
) -> Option<BoardSection> {
    let first_page = catalog.first()?;
    let request = &first_page.request;
    let (loading, error_message, project_items) = match &first_page.content {
        None | Some(Loadable::Loading) => (true, String::new(), false),
        Some(Loadable::Ready(_)) => (false, String::new(), true),
        Some(Loadable::Err(ResourceError::EmptyContent)) => return None,
        Some(Loadable::Err(error)) => (false, in_words(error).to_owned(), false),
    };

    let mut cards = Vec::with_capacity(most.min(HOME_ROW));
    if project_items {
        for item in catalog
            .iter()
            .filter_map(|page| page.content.as_ref().and_then(Loadable::ready))
            .flatten()
            .take(most)
        {
            // Rows below the window are loaded too, and so are their posters: they are
            // there by the time you get to them.
            let mut card = catalog_media_card(item);
            if card.poster.size().width == 0 && cards.len() < POSTERS_AHEAD {
                card.poster = image_cache::wanted(Size::Card, &card.poster_url);
            }
            cards.push(card);
        }
    }

    let poster_shape = catalog
        .iter()
        .filter_map(|page| page.content.as_ref().and_then(Loadable::ready))
        .flatten()
        .next()
        .map(|item| match item.poster_shape {
            stremio_core::types::resource::PosterShape::Landscape => "landscape",
            stremio_core::types::resource::PosterShape::Square => "square",
            _ => "poster",
        })
        .unwrap_or("poster");

    Some(BoardSection {
        title: row_title(catalog_name, &request.path.r#type).into(),
        r_type: request.path.r#type.as_str().into(),
        catalog_id: request.path.id.as_str().into(),
        addon_base: request.base.as_str().into(),
        catalog_index: i32::try_from(catalog_index).unwrap_or(i32::MAX),
        loading,
        error_message: error_message.into(),
        items: ModelRc::new(slint::VecModel::from(cards)),
        is_continue_watching: false,
        poster_shape: poster_shape.into(),
    })
}

pub(crate) fn catalog_media_card(item: &MetaItemPreview) -> MediaCardItem {
    MediaCardItem {
        id: item.id.as_str().into(),
        media_type: item.r#type.as_str().into(),
        video_id: item
            .behavior_hints
            .default_video_id
            .as_deref()
            .unwrap_or_default()
            .into(),
        title: item.name.as_str().into(),
        poster_url: item
            .poster
            .as_ref()
            .map(url::Url::as_str)
            .unwrap_or_default()
            .into(),
        poster: image_cache::kept(
            Size::Card,
            item.poster.as_ref().map(url::Url::as_str).unwrap_or_default(),
        ),
        description: item.release_info.as_deref().unwrap_or_default().into(),
        show_checkmark: false,
        show_progress: false,
        progress_value: 0.0,
        new_videos: 0,
        can_play: false,
        ..Default::default()
    }
}

/// Reproduce `LibraryItemDeepLinks` plus the web client's
/// `detailsVideosFirst` choice without allocating deep-link strings.
pub(crate) fn library_details_video_id<'a>(
    state_video_id: Option<&'a str>,
    time_offset: u64,
    default_video_id: Option<&'a str>,
    videos_first: bool,
) -> Option<&'a str> {
    if videos_first {
        // A regular Library card prefers the metadata/videos route. Core only
        // suppresses that route when the item supplies a default video.
        default_video_id
    } else {
        // Continue Watching prefers the progressed video and then Core's
        // default video before falling back to metadata-only details.
        state_video_id
            .filter(|_| time_offset > 0)
            .or(default_video_id)
    }
}

fn same_section(left: &BoardSection, right: &BoardSection) -> bool {
    left.is_continue_watching == right.is_continue_watching
        && left.catalog_id == right.catalog_id
        && left.r_type == right.r_type
        && left.addon_base == right.addon_base
}

/// All that a row shows, apart from its pictures: those come in on their own.
fn section_fingerprint(section: &BoardSection) -> SyncFingerprint {
    let mut fingerprint = Fingerprint::new();
    fingerprint.str(section.title.as_str());
    fingerprint.usize(section.catalog_index.max(-1).wrapping_add(1) as usize);
    fingerprint.bool(section.loading);
    fingerprint.str(section.error_message.as_str());
    fingerprint.str(section.poster_shape.as_str());
    fingerprint_cards(&mut fingerprint, &section.items);
    fingerprint.finish()
}

fn fingerprint_cards(fingerprint: &mut Fingerprint, cards: &ModelRc<MediaCardItem>) {
    fingerprint.usize(cards.row_count());
    for card in cards.iter() {
        for text in [
            &card.id,
            &card.media_type,
            &card.video_id,
            &card.title,
            &card.poster_url,
            &card.backdrop_url,
            &card.description,
            &card.friend,
            &card.friend_picture_url,
        ] {
            fingerprint.str(text.as_str());
        }
        fingerprint.u64(card.friend_stars.to_bits().into());
        fingerprint.usize(card.friend_more.max(0) as usize);
        fingerprint.bool(card.show_checkmark);
        fingerprint.bool(card.show_progress);
        fingerprint.u64(card.progress_value.to_bits().into());
        fingerprint.usize(card.new_videos.max(0) as usize);
        fingerprint.bool(card.can_play);
    }
}

/// Brings a page's rows up to date and touches only what differs. The list keeps
/// its place that way, also when a catalog turns out to be empty and its row goes,
/// and what is on screen isn't built again.
///
/// Gives the rows back when there is nothing to change yet: then they are the list.
pub(crate) fn patch_sections(
    shown: &ModelRc<BoardSection>,
    wanted: Vec<BoardSection>,
) -> Option<Vec<BoardSection>> {
    let Some(shown) = shown
        .as_any()
        .downcast_ref::<slint::VecModel<BoardSection>>()
        .filter(|shown| shown.row_count() > 0 && !wanted.is_empty())
    else {
        return Some(wanted);
    };
    for index in (0..shown.row_count()).rev() {
        if shown
            .row_data(index)
            .is_some_and(|row| !wanted.iter().any(|section| same_section(section, &row)))
        {
            shown.remove(index);
        }
    }
    let count = wanted.len();
    for (index, section) in wanted.into_iter().enumerate() {
        match shown.row_data(index) {
            Some(row) if same_section(&row, &section) => {
                if section_fingerprint(&row) != section_fingerprint(&section) {
                    shown.set_row_data(index, section);
                }
            }
            _ => shown.insert(index, section),
        }
    }
    // Rows that have moved up leave their old selves at the end.
    while shown.row_count() > count {
        shown.remove(shown.row_count() - 1);
    }
    None
}

/// The same for a grid, which is a list of lines of cards: more of them are added
/// below, and the lines above stay as they are.
pub(crate) fn patch_grid<T: Clone + 'static>(
    shown: &ModelRc<T>,
    wanted: Vec<T>,
    cards: impl Fn(&T) -> &ModelRc<MediaCardItem>,
) -> Option<Vec<T>> {
    let Some(shown) = shown
        .as_any()
        .downcast_ref::<slint::VecModel<T>>()
        .filter(|shown| shown.row_count() > 0 && !wanted.is_empty())
    else {
        return Some(wanted);
    };
    let look = |line: &T| {
        let mut fingerprint = Fingerprint::new();
        fingerprint_cards(&mut fingerprint, cards(line));
        fingerprint.finish()
    };
    while shown.row_count() > wanted.len() {
        shown.remove(shown.row_count() - 1);
    }
    for (index, line) in wanted.into_iter().enumerate() {
        match shown.row_data(index) {
            Some(old) if look(&old) == look(&line) => {}
            Some(_) => shown.set_row_data(index, line),
            None => shown.push(line),
        }
    }
    None
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct MediaGridMetrics {
    pub columns: usize,
}

/// Keep Rust-side row virtualization aligned with the responsive Slint media grid.
pub(crate) fn media_grid_metrics(ui: &MainWindow) -> MediaGridMetrics {
    let window = ui.window();
    let logical_width = window.size().width as f32 / window.scale_factor().max(1.0);
    // `ui-unit` in app.slint.
    let unit = ((logical_width / 1728.0).clamp(1.0, 2.2) * 28.0).round() * 0.5;
    let page_width = (logical_width - 6.0 * unit).max(1.0);
    let columns: usize = if page_width > 2100.0 {
        9
    } else if page_width > 1500.0 {
        8
    } else if page_width > 1200.0 {
        7
    } else if page_width > 900.0 {
        6
    } else {
        4
    };
    MediaGridMetrics { columns }
}

/// Lays the grids out again when the window has room for more columns, or for fewer.
pub(crate) fn fit_grids(ui: &MainWindow) {
    let columns = media_grid_metrics(ui).columns;
    let count = i32::try_from(columns).unwrap_or(i32::MAX);
    let cards = |lines: &mut dyn Iterator<Item = ModelRc<MediaCardItem>>| {
        lines.flat_map(|line| line.iter().collect::<Vec<_>>()).collect::<Vec<_>>()
    };
    if ui.get_discover_column_count() != count {
        let all = cards(&mut ui.get_discover_rows().iter().map(|row| row.cols));
        ui.set_discover_column_count(count);
        discover::show_rows(ui, all, columns);
    }
    if ui.get_library_column_count() != count {
        let all = cards(&mut ui.get_library_rows().iter().map(|row| row.cols));
        let local = cards(&mut ui.get_local_library_rows().iter().map(|row| row.cols));
        ui.set_library_column_count(count);
        library::show_rows(ui, all, columns);
        let local = chunk_vector_owned(local, columns)
            .into_iter()
            .map(|line| crate::LibraryRow { cols: ModelRc::new(slint::VecModel::from(line)) })
            .collect::<Vec<_>>();
        ui.set_local_library_rows(ModelRc::new(slint::VecModel::from(local)));
    }
}

// Helper to chunk an owned vector into rows of specified size without cloning
pub fn chunk_vector_owned<T>(items: Vec<T>, chunk_size: usize) -> Vec<Vec<T>> {
    if items.is_empty() {
        return Vec::new();
    }
    let mut rows = Vec::with_capacity(items.len().div_ceil(chunk_size));
    let mut iter = items.into_iter();
    loop {
        let chunk: Vec<T> = iter.by_ref().take(chunk_size).collect();
        if chunk.is_empty() {
            break;
        }
        rows.push(chunk);
    }
    rows
}

/// Pictures that have just come in, by address, for each of the sizes they are kept in.
#[derive(Default)]
struct Pictures<'a> {
    full: HashMap<&'a str, slint::Image>,
    cards: HashMap<&'a str, slint::Image>,
    wide: HashMap<&'a str, slint::Image>,
    broad: HashMap<&'a str, slint::Image>,
    icons: HashMap<&'a str, slint::Image>,
}

impl<'a> Pictures<'a> {
    fn of(keys: &'a [String]) -> Self {
        let mut pictures = Self::default();
        for key in keys {
            let (size, url) = Size::of(key);
            let image = image_cache::kept(size, url);
            if image.size().width == 0 {
                continue;
            }
            match size {
                Size::Full => &mut pictures.full,
                Size::Card => &mut pictures.cards,
                Size::Wide => &mut pictures.wide,
                Size::Broad => &mut pictures.broad,
                Size::Icon => &mut pictures.icons,
            }
            .insert(url, image);
        }
        pictures
    }
}

/// Updates only the cards whose async image requests just completed. Keeping
/// the existing `ModelRc`s alive avoids rebuilding every catalog row when a
/// poster becomes available.
pub(crate) fn refresh_cached_media_images(ui: &MainWindow, keys: &[String]) -> usize {
    let pictures = Pictures::of(keys);
    let images = &pictures.full;
    let mut updated = 0;

    if !(pictures.cards.is_empty() && pictures.wide.is_empty()) {
        updated += patch_cards(&ui.get_board_continue_watching(), &pictures);
        updated += patch_cards(&ui.get_details_related(), &pictures);
        for section in ui.get_board_sections().iter() {
            updated += patch_cards(&section.items, &pictures);
        }
        for row in ui.get_discover_rows().iter() {
            updated += patch_cards(&row.cols, &pictures);
        }
        for row in ui.get_library_rows().iter() {
            updated += patch_cards(&row.cols, &pictures);
        }
        for section in ui.get_search_sections().iter() {
            updated += patch_cards(&section.items, &pictures);
        }
        updated += patch_episode_items(&ui.get_detail_episodes(), &pictures.cards);
        updated += patch_episode_items(&ui.get_player_episodes(), &pictures.cards);
        for row in ui.get_calendar_rows().iter() {
            for cell in row.cells.iter() {
                updated += patch_calendar_items(&cell.items, &pictures.cards);
            }
        }
    }
    if !pictures.cards.is_empty() {
        updated += ideas::patch(ui, &pictures.cards);
    }
    if !(pictures.wide.is_empty() && pictures.icons.is_empty() && pictures.broad.is_empty()) {
        updated += live::patch(ui, &pictures.wide, &pictures.icons, &pictures.broad);
    }
    updated += patch_featured(&ui.get_board_featured(), images);
    updated += patch_addons(&ui.get_addons_list(), &pictures.icons);
    updated += patch_addons(&ui.get_addons_community_list(), &pictures.icons);

    let mut addon_details = ui.get_addon_details_addon();
    let logo = pictures.icons.get(addon_details.logo_url.as_str());
    let background = images.get(addon_details.background_url.as_str());
    if logo.is_some() || background.is_some() {
        if let Some(logo) = logo {
            addon_details.logo = logo.clone();
        }
        if let Some(background) = background {
            addon_details.background_image = background.clone();
        }
        ui.set_addon_details_addon(addon_details);
        updated += 1;
    }

    if let Some(picture) = images.get(ui.get_event_modal_artwork_url().as_str()) {
        events::picture_came(ui, picture.clone());
        updated += 1;
    }

    let detail_poster_url = ui.get_detail_poster_url();
    if let Some(poster) = images.get(detail_poster_url.as_str()) {
        ui.set_detail_poster(poster.clone());
        updated += 1;
    }
    let detail_logo_url = ui.get_detail_logo_url();
    if let Some(logo) = images.get(detail_logo_url.as_str()) {
        ui.set_detail_logo(logo.clone());
        updated += 1;
    }
    // (The usual one can come in after the sharp one: it must not take its place.)
    let shown = ui.get_detail_background().size().width;
    let background = images
        .get(ui.get_detail_background_sharp_url().as_str())
        .or_else(|| images.get(ui.get_detail_background_url().as_str()))
        .filter(|picture| picture.size().width > shown);
    if let Some(background) = background {
        ui.set_detail_background(background.clone());
        updated += 1;
    }
    let discover_preview_poster_url = ui.get_discover_preview_poster_url();
    if let Some(poster) = images.get(discover_preview_poster_url.as_str()) {
        ui.set_discover_preview_poster(poster.clone());
        updated += 1;
    }
    let discover_preview_logo_url = ui.get_discover_preview_logo_url();
    if let Some(logo) = images.get(discover_preview_logo_url.as_str()) {
        ui.set_discover_preview_logo(logo.clone());
        updated += 1;
    }
    let player_series_logo_url = ui.get_player_series_logo_url();
    if let Some(logo) = images.get(player_series_logo_url.as_str()) {
        ui.set_player_series_logo(logo.clone());
        updated += 1;
    }

    let hover_poster_url = ui.get_hover_preview_poster_url();
    if let Some(poster) = images.get(hover_poster_url.as_str()) {
        ui.set_hover_preview_poster(poster.clone());
        updated += 1;
    }
    let next_poster_url = ui.get_player_next_episode_poster_url();
    let next_poster = images
        .get(next_poster_url.as_str())
        .or_else(|| pictures.cards.get(next_poster_url.as_str()));
    if let Some(poster) = next_poster {
        ui.set_player_next_episode_poster(poster.clone());
        updated += 1;
    }

    updated
}

fn patch_cards(model: &ModelRc<MediaCardItem>, pictures: &Pictures) -> usize {
    let mut updated = 0;
    for index in 0..model.row_count() {
        let Some(mut card) = model.row_data(index) else {
            continue;
        };
        let poster = pictures.cards.get(card.poster_url.as_str());
        let backdrop = pictures.wide.get(card.backdrop_url.as_str());
        let friend = pictures.cards.get(card.friend_picture_url.as_str());
        if poster.is_none() && backdrop.is_none() && friend.is_none() {
            continue;
        }
        if let Some(friend) = friend {
            card.friend_picture = friend.clone();
        }
        if let Some(poster) = poster {
            card.poster = poster.clone();
        }
        if let Some(backdrop) = backdrop {
            card.backdrop = backdrop.clone();
        }
        model.set_row_data(index, card);
        updated += 1;
    }
    updated
}

fn patch_featured(
    model: &ModelRc<crate::FeaturedItem>,
    images: &HashMap<&str, slint::Image>,
) -> usize {
    let mut updated = 0;
    for index in 0..model.row_count() {
        let Some(mut item) = model.row_data(index) else {
            continue;
        };
        // The small picture comes first; it must not replace the sharp one.
        let backdrop = images
            .get(item.sharp_url.as_str())
            .or_else(|| images.get(item.backdrop_url.as_str()))
            .filter(|picture| picture.size().width > item.backdrop.size().width);
        let logo = images.get(item.logo_url.as_str());
        if backdrop.is_none() && logo.is_none() {
            continue;
        }
        if let Some(backdrop) = backdrop {
            item.backdrop = backdrop.clone();
        }
        if let Some(logo) = logo {
            item.logo = logo.clone();
        }
        model.set_row_data(index, item);
        updated += 1;
    }
    updated
}

fn patch_addons(model: &ModelRc<AddonItem>, images: &HashMap<&str, slint::Image>) -> usize {
    let mut updated = 0;
    for index in 0..model.row_count() {
        let Some(mut addon) = model.row_data(index) else {
            continue;
        };
        let Some(logo) = images.get(addon.logo_url.as_str()) else {
            continue;
        };
        addon.logo = logo.clone();
        model.set_row_data(index, addon);
        updated += 1;
    }
    updated
}

fn patch_calendar_items(
    model: &ModelRc<CalendarMediaItem>,
    images: &HashMap<&str, slint::Image>,
) -> usize {
    let mut updated = 0;
    for index in 0..model.row_count() {
        let Some(mut item) = model.row_data(index) else {
            continue;
        };
        let Some(poster) = images.get(item.poster_url.as_str()) else {
            continue;
        };
        item.poster = poster.clone();
        model.set_row_data(index, item);
        updated += 1;
    }
    updated
}

fn patch_episode_items(
    model: &ModelRc<EpisodeItem>,
    images: &HashMap<&str, slint::Image>,
) -> usize {
    let mut updated = 0;
    for index in 0..model.row_count() {
        let Some(mut episode) = model.row_data(index) else {
            continue;
        };
        let Some(thumbnail) = images.get(episode.thumbnail_url.as_str()) else {
            continue;
        };
        episode.thumbnail = thumbnail.clone();
        model.set_row_data(index, episode);
        updated += 1;
    }
    updated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_catalog_load_range_preloads_around_visible_rows() {
        let unloaded = [
            false, false, false, false, false, false, false, true, false, false,
        ];

        let range = bounded_catalog_load_range(unloaded.len(), 4, 4, |index| unloaded[index]);

        assert_eq!(range, Some(0..10));
    }

    #[test]
    fn bounded_catalog_load_range_skips_an_already_loaded_window() {
        let range = bounded_catalog_load_range(50, 20, 24, |_| false);

        assert_eq!(range, None);
    }

    #[test]
    fn catalog_media_card_preserves_addon_item_details_identity() {
        let item: MetaItemPreview = serde_json::from_value(serde_json::json!({
            "id": "addon-series-id",
            "type": "series",
            "name": "Addon series",
            "behaviorHints": {
                "defaultVideoId": "addon-episode-id"
            }
        }))
        .expect("valid metadata preview");

        let card = catalog_media_card(&item);

        assert_eq!(
            (card.media_type.to_string(), card.video_id.to_string()),
            ("series".to_owned(), "addon-episode-id".to_owned())
        );
    }

    fn section(id: &str, titles: &[&str]) -> BoardSection {
        BoardSection {
            catalog_id: id.into(),
            title: id.into(),
            items: ModelRc::new(slint::VecModel::from(
                titles
                    .iter()
                    .map(|title| MediaCardItem { id: (*title).into(), ..Default::default() })
                    .collect::<Vec<_>>(),
            )),
            ..Default::default()
        }
    }

    fn ids(rows: &ModelRc<BoardSection>) -> Vec<String> {
        rows.iter().map(|row| row.catalog_id.to_string()).collect()
    }

    #[test]
    fn rows_are_named_as_apple_names_them() {
        assert_eq!(row_title("Popular", "movie"), "Popular Movies");
        assert_eq!(row_title("New", "series"), "New TV Shows");
        assert_eq!(row_title("Trending Movies", "movie"), "Trending Movies");
        assert_eq!(row_title("Kitsu", "anime"), "Kitsu Anime");
        assert_eq!(row_title("Top Anime", "anime"), "Top Anime");
    }

    #[test]
    fn rows_are_changed_in_place() {
        let rows = ModelRc::new(slint::VecModel::from(vec![
            section("a", &["1"]),
            section("b", &["2"]),
            section("c", &["3"]),
        ]));
        // One goes, one comes, one changes, one stays the very same.
        let kept = rows.row_data(2).unwrap().items;
        let wanted = vec![
            section("new", &["0"]),
            section("a", &["1", "1b"]),
            section("c", &["3"]),
        ];
        assert!(patch_sections(&rows, wanted).is_none());
        assert_eq!(ids(&rows), ["new", "a", "c"]);
        assert_eq!(rows.row_data(1).unwrap().items.row_count(), 2);
        assert!(rows.row_data(2).unwrap().items == kept);
        // Another order.
        let wanted = ["c", "a", "new"].map(|id| section(id, &["x"])).to_vec();
        assert!(patch_sections(&rows, wanted).is_none());
        assert_eq!(ids(&rows), ["c", "a", "new"]);
    }

    #[test]
    fn an_empty_list_is_replaced_and_not_patched() {
        let none = ModelRc::new(slint::VecModel::<BoardSection>::default());
        assert_eq!(patch_sections(&none, vec![section("a", &[])]).map(|rows| rows.len()), Some(1));
        let some = ModelRc::new(slint::VecModel::from(vec![section("a", &[])]));
        assert_eq!(patch_sections(&some, Vec::new()).map(|rows| rows.len()), Some(0));
    }

    #[test]
    fn a_grid_grows_at_its_end() {
        let line = |titles: &[&str]| section("", titles);
        let grid = ModelRc::new(slint::VecModel::from(vec![line(&["1", "2"]), line(&["3"])]));
        let first = grid.row_data(0).unwrap().items;
        let more = vec![line(&["1", "2"]), line(&["3", "4"]), line(&["5"])];
        assert!(patch_grid(&grid, more, |line| &line.items).is_none());
        assert_eq!(grid.row_count(), 3);
        assert!(grid.row_data(0).unwrap().items == first);
        assert_eq!(grid.row_data(1).unwrap().items.row_count(), 2);
        assert!(patch_grid(&grid, vec![line(&["9"])], |line| &line.items).is_none());
        assert_eq!(grid.row_count(), 1);
    }

    #[test]
    fn regular_library_navigation_prefers_metadata_unless_core_has_a_default_video() {
        assert_eq!(
            library_details_video_id(Some("resume-video"), 5_000, None, true),
            None
        );
        assert_eq!(
            library_details_video_id(Some("resume-video"), 5_000, Some("default-video"), true,),
            Some("default-video")
        );
    }

    #[test]
    fn continue_watching_navigation_prefers_progress_then_default_video() {
        assert_eq!(
            library_details_video_id(Some("resume-video"), 5_000, Some("default-video"), false,),
            Some("resume-video")
        );
        assert_eq!(
            library_details_video_id(Some("stale-video"), 0, Some("default-video"), false,),
            Some("default-video")
        );
    }
}
