use crate::models::details::{load_meta_details_for_video, open_details_route};
use crate::models::{
    CatalogScope, Fingerprint, SEARCH_ROW, SyncFingerprint, catalog_name_index,
    clear_sync_fingerprint, fingerprint_catalog_projection, kind_title, library::library_card,
    patch_sections, project_catalog_section, queue_visible_catalog, spawn_catalog_visibility_loader,
    sync_fingerprint_changed,
};
use crate::{AppModel, AppModelField, BoardSection, MainWindow, NavigationController, NavigationIntent};
use core_env::DesktopEnv;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};
use stremio_core::{
    models::{
        catalogs_with_extra::{CatalogsWithExtra, Selected},
        common::Loadable,
    },
    runtime::{
        Runtime, RuntimeAction,
        msg::{Action, ActionLoad},
    },
    types::{
        addon::{Descriptor, ExtraValue},
        library::{LibraryBucket, LibraryItem},
    },
};

static LAST_RESULTS_SYNC_STATE: OnceLock<Mutex<Option<SyncFingerprint>>> = OnceLock::new();
/// The add-ons are asked once the typing rests for this long.
const TYPING_RESTS: std::time::Duration = std::time::Duration::from_millis(350);
const SHORTEST: usize = 2;

type Pending = Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>;

pub fn setup(
    ui: &MainWindow,
    runtime: &Arc<Runtime<DesktopEnv, AppModel>>,
    navigation: &NavigationController,
) {
    let catalog_loader = spawn_catalog_visibility_loader(runtime, CatalogScope::Search);
    let pending: Pending = Arc::new(Mutex::new(None));
    ui.on_search_catalog_visible(move |index| {
        queue_visible_catalog(&catalog_loader, index);
    });

    // Results come while you type.
    ui.on_global_search_edited({
        let runtime = runtime.clone();
        let ui_weak = ui.as_weak();
        let navigation = navigation.clone();
        let pending = Arc::clone(&pending);
        move |query| {
            cancel(&pending);
            let query = query.trim().to_owned();
            if query.is_empty() {
                if let Some(ui) = ui_weak.upgrade() {
                    clear(&ui, &runtime);
                }
                return;
            }
            if query.chars().count() < SHORTEST || is_link(&query) {
                return;
            }
            let (runtime, ui_weak, navigation) =
                (runtime.clone(), ui_weak.clone(), navigation.clone());
            let task = tokio::spawn(async move {
                tokio::time::sleep(TYPING_RESTS).await;
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    // (Only while the field is what is being used.)
                    if ui.get_active_tab() == 6 && !ui.get_show_details() && !ui.get_show_player() {
                        search(&ui, &runtime, &navigation, &query);
                    }
                });
            });
            *lock(&pending) = Some(task);
        }
    });

    ui.on_global_search_submitted({
        let runtime = runtime.clone();
        let ui_weak = ui.as_weak();
        let navigation = navigation.clone();
        move |query| {
            cancel(&pending);
            let query = query.trim();
            let Some(ui) = ui_weak.upgrade() else { return };
            if is_link(query) {
                crate::deep_link::handle(
                    crate::single_instance::AppCommand::Open(query.to_owned()),
                    &ui,
                    &runtime,
                    &navigation,
                );
            } else if !query.is_empty() {
                search(&ui, &runtime, &navigation, query);
            }
        }
    });

    ui.on_search_item_selected({
        let runtime = runtime.clone();
        let ui_weak = ui.as_weak();
        let navigation = navigation.clone();
        move |id, media_type, video_id| {
            if let Some(ui) = ui_weak.upgrade() {
                let video_id = (!video_id.is_empty()).then_some(video_id);
                open_details(&ui, &runtime, &navigation, id, media_type, video_id);
            }
        }
    });
}

fn lock<T>(slot: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn cancel(pending: &Pending) {
    if let Some(task) = lock(pending).take() {
        task.abort();
    }
}

fn is_link(query: &str) -> bool {
    query.starts_with("magnet:") || query.starts_with("stremio:")
}

/// Back to the kinds of film to browse.
fn clear(ui: &MainWindow, runtime: &Arc<Runtime<DesktopEnv, AppModel>>) {
    ui.set_search_asked("".into());
    crate::models::live::look_for(ui, runtime, "");
    ui.set_search_sections(ModelRc::default());
    ui.set_search_loading(false);
    clear_sync_fingerprint(&LAST_RESULTS_SYNC_STATE);
    runtime.dispatch(RuntimeAction {
        field: Some(AppModelField::Search),
        action: Action::Unload,
    });
}

fn search(
    ui: &MainWindow,
    runtime: &Arc<Runtime<DesktopEnv, AppModel>>,
    navigation: &NavigationController,
    query: &str,
) {
    navigation.dispatch_and_project(
        ui,
        NavigationIntent::OpenSearch {
            query: query.to_owned(),
        },
    );
    crate::models::live::look_for(ui, runtime, query);
    if ui.get_search_asked() == query {
        return;
    }
    // (The results before stay until there are new ones.)
    ui.set_search_asked(query.into());
    ui.set_search_loading(true);
    clear_sync_fingerprint(&LAST_RESULTS_SYNC_STATE);
    runtime.dispatch(RuntimeAction {
        field: Some(AppModelField::Search),
        action: Action::Load(ActionLoad::CatalogsWithExtra(Selected {
            r#type: None,
            extra: vec![ExtraValue {
                name: "search".to_owned(),
                value: query.to_owned(),
            }],
        })),
    });
}

fn open_details(
    ui: &MainWindow,
    runtime: &Arc<Runtime<DesktopEnv, AppModel>>,
    navigation: &NavigationController,
    id: slint::SharedString,
    media_type: slint::SharedString,
    video_id: Option<slint::SharedString>,
) {
    let id = id.to_string();
    open_details_route(ui, runtime, navigation, &id);
    load_meta_details_for_video(
        runtime,
        id,
        Some(media_type.to_string()),
        video_id.map(|value| value.to_string()),
    );
}

/// Letters and digits only, without case or accents, so that "ødegård" finds "Odegard".
pub(crate) fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter_map(|letter| match letter {
            'à'..='å' => Some('a'),
            'æ' => Some('a'),
            'ç' => Some('c'),
            'è'..='ë' => Some('e'),
            'ì'..='ï' => Some('i'),
            'ñ' => Some('n'),
            'ò'..='ö' | 'ø' => Some('o'),
            'ù'..='ü' => Some('u'),
            'ý' | 'ÿ' => Some('y'),
            letter if letter.is_alphanumeric() => Some(letter),
            letter if letter.is_whitespace() || letter == '-' => Some(' '),
            _ => None,
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// How well a title answers: its start, then a word's start, then anywhere.
pub(crate) fn answers(title: &str, query: &str) -> Option<u8> {
    let title = plain(title);
    if title.starts_with(query) {
        Some(0)
    } else if title.contains(&format!(" {query}")) {
        Some(1)
    } else {
        (query.chars().count() > 2 && title.contains(query)).then_some(2)
    }
}

/// What was asked for in the search that Core has.
fn asked_of(search: &CatalogsWithExtra) -> Option<&str> {
    search
        .selected
        .as_ref()?
        .extra
        .iter()
        .find(|extra| extra.name == "search")
        .map(|extra| extra.value.as_str())
}

/// What the library has of it, the best answers first.
pub(crate) fn in_library(search: &CatalogsWithExtra, library: &LibraryBucket) -> Vec<LibraryItem> {
    let query = asked_of(search).map(plain).unwrap_or_default();
    if query.is_empty() {
        return Vec::new();
    }
    let mut found = library
        .items
        .values()
        .filter(|item| !item.removed && !item.temp)
        .filter_map(|item| answers(&item.name, &query).map(|rank| (rank, item)))
        .collect::<Vec<_>>();
    found.sort_by(|(a, left), (b, right)| {
        a.cmp(b).then_with(|| right.state.last_watched.cmp(&left.state.last_watched))
    });
    found
        .into_iter()
        .take(SEARCH_ROW)
        .map(|(_, item)| item.clone())
        .collect()
}

fn library_row(found: &[LibraryItem]) -> Option<BoardSection> {
    (!found.is_empty()).then(|| BoardSection {
        title: "In Your Library".into(),
        catalog_index: -1,
        items: ModelRc::new(VecModel::from(
            found
                .iter()
                .map(|item| library_card(item, true))
                .collect::<Vec<_>>(),
        )),
        poster_shape: "poster".into(),
        ..Default::default()
    })
}

/// "Movies", "TV Shows"; with the add-on's name when more than one of them has some.
fn name_rows(sections: &mut [BoardSection], addons: &[Descriptor]) {
    let mut of_kind: HashMap<SharedString, usize> = HashMap::new();
    for section in sections.iter().filter(|section| section.catalog_index >= 0) {
        *of_kind.entry(section.r_type.clone()).or_default() += 1;
    }
    for section in sections.iter_mut().filter(|section| section.catalog_index >= 0) {
        let kind = kind_title(&section.r_type);
        let addon = addons
            .iter()
            .find(|addon| section.addon_base == addon.transport_url.as_str());
        section.title = match addon {
            Some(addon) if of_kind[&section.r_type] > 1 => {
                format!("{kind} – {}", addon.manifest.name).into()
            }
            _ => kind.into(),
        };
    }
}

pub fn sync_results(
    ui: &MainWindow,
    search: &CatalogsWithExtra,
    addons: &[Descriptor],
    found: &[LibraryItem],
) {
    // Core's answers to what was asked before are no longer wanted.
    let asked = ui.get_search_asked();
    if asked.is_empty() || asked_of(search) != Some(asked.as_str()) {
        return;
    }
    let catalog_count = search.catalogs.len();
    let still = |content: Option<&Loadable<_, _>>| {
        content.is_none_or(|content| matches!(content, Loadable::Loading))
    };
    let waiting = search
        .catalogs
        .iter()
        .filter(|catalog| {
            catalog
                .first()
                .is_none_or(|page| still(page.content.as_ref()))
        })
        .count();
    let loading = waiting > 0;

    let mut fingerprint = Fingerprint::new();
    fingerprint.str(&asked);
    for item in found {
        fingerprint.str(&item.id);
        fingerprint.u64(item.progress().to_bits());
    }
    fingerprint.usize(catalog_count);
    fingerprint.bool(loading);
    for addon in addons {
        fingerprint.str(addon.transport_url.as_str());
        for catalog in &addon.manifest.catalogs {
            fingerprint.str(&catalog.id);
            fingerprint.str(&catalog.r#type);
            fingerprint.optional_str(catalog.name.as_deref());
        }
    }
    fingerprint_catalog_projection(&mut fingerprint, search, SEARCH_ROW);
    if !sync_fingerprint_changed(&LAST_RESULTS_SYNC_STATE, fingerprint.finish()) {
        return;
    }

    ui.set_search_catalog_count(i32::try_from(catalog_count).unwrap_or(i32::MAX));
    ui.set_search_loading(loading);

    let mut sections = Vec::with_capacity(search.catalogs.len() + 1);
    {
        let _span = tracing::info_span!("map_search_sections").entered();
        sections.extend(library_row(found));
        // Nobody has answered yet: the add-ons' rows from the letters before
        // stay, rather than a flash of empty cards at every letter.
        let before = ui
            .get_search_sections()
            .iter()
            .filter(|section| section.catalog_index >= 0 && !section.loading)
            .collect::<Vec<_>>();
        if waiting == catalog_count && !before.is_empty() {
            for index in 0..catalog_count {
                ui.invoke_search_catalog_visible(i32::try_from(index).unwrap_or(i32::MAX));
            }
            sections.extend(before);
            if let Some(sections) = patch_sections(&ui.get_search_sections(), sections) {
                ui.set_search_sections(ModelRc::new(VecModel::from(sections)));
            }
            return;
        }
        let catalog_names = catalog_name_index(addons);
        for (catalog_index, catalog) in search.catalogs.iter().enumerate() {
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
            if let Some(section) =
                project_catalog_section(catalog_index, catalog, catalog_name, SEARCH_ROW)
            {
                sections.push(section);
            }
        }
        name_rows(&mut sections, addons);
    }

    if let Some(sections) = patch_sections(&ui.get_search_sections(), sections) {
        ui.set_search_sections(ModelRc::new(VecModel::from(sections)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_is_searched_without_accents() {
        assert_eq!(answers("Æblegrød & Ørreder", "ablegrod"), Some(0));
        assert_eq!(answers("The Extraordinarily Long One", "long"), Some(1));
        assert_eq!(answers("Spider-Man: Far from Home", "man far"), Some(1));
        assert_eq!(answers("Interstellar", "stellar"), Some(2));
        assert_eq!(answers("Interstellar", "te"), None);
        assert_eq!(answers("Dune", "dunes"), None);
    }
}
