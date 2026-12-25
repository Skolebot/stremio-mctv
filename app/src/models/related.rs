//! "Related" under a title: others that share its genres, best known first.

use std::{cell::RefCell, sync::OnceLock};

use slint::ComponentHandle;
use stremio_core::{
    runtime::Env,
    types::{
        addon::{ExtraValue, ResourcePath, ResourceResponse},
        resource::MetaItemPreview,
    },
};

use crate::MainWindow;
use core_env::DesktopEnv;

const MOST: usize = 18;

thread_local! {
    // The title that the row belongs to.
    static SHOWN: RefCell<String> = const { RefCell::new(String::new()) };
    // What is known of those in it.
    static KNOWN: RefCell<Vec<MetaItemPreview>> = const { RefCell::new(Vec::new()) };
}

/// One of those in the row, for its own page to start with.
pub(crate) fn find(id: &str) -> Option<MetaItemPreview> {
    KNOWN.with_borrow(|known| known.iter().find(|item| item.id == id).cloned())
}

fn cinemeta() -> Option<&'static url::Url> {
    static URL: OnceLock<Option<url::Url>> = OnceLock::new();
    URL.get_or_init(|| url::Url::parse("https://v3-cinemeta.strem.io/manifest.json").ok())
        .as_ref()
}

/// The row of the title before goes at once when another one is opened.
pub(crate) fn leave(ui: &MainWindow, id: &str) {
    if SHOWN.with_borrow(|shown| shown != id) {
        SHOWN.set(String::new());
        ui.set_details_related(slint::ModelRc::default());
    }
}

/// Fills the row for a title, once.
pub(crate) fn show(ui: &MainWindow, id: &str, kind: &str, genres: &[slint::SharedString]) {
    if SHOWN.with_borrow(|shown| shown == id) {
        return;
    }
    SHOWN.set(id.to_owned());
    ui.set_details_related(slint::ModelRc::default());
    if !matches!(kind, "movie" | "series") || genres.is_empty() {
        return;
    }
    let Some(cinemeta) = cinemeta() else { return };
    let asked = genres
        .iter()
        .take(2)
        .map(|genre| {
            <DesktopEnv as Env>::addon_transport(cinemeta).resource(&ResourcePath {
                resource: "catalog".to_owned(),
                r#type: kind.to_owned(),
                id: "top".to_owned(),
                extra: vec![ExtraValue {
                    name: "genre".to_owned(),
                    value: genre.to_string(),
                }],
            })
        })
        .collect::<Vec<_>>();
    let ui = ui.as_weak();
    let id = id.to_owned();
    tokio::spawn(async move {
        let lists = futures::future::join_all(asked)
            .await
            .into_iter()
            .map(|answer| match answer {
                Ok(ResourceResponse::Metas { metas }) => metas,
                _ => Vec::new(),
            })
            .collect::<Vec<_>>();
        let related = pick(&id, lists);
        let _ = ui.upgrade_in_event_loop(move |ui| {
            if SHOWN.with_borrow(|shown| *shown == id) {
                let cards = related
                    .iter()
                    .map(super::catalog_media_card)
                    .collect::<Vec<_>>();
                ui.set_details_related(slint::ModelRc::new(slint::VecModel::from(cards)));
                KNOWN.set(related);
            }
        });
    });
}

/// Those in every list first, then the rest in turn; each once, never itself.
fn pick(id: &str, lists: Vec<Vec<MetaItemPreview>>) -> Vec<MetaItemPreview> {
    let shared = |item: &MetaItemPreview| {
        lists.len() > 1
            && lists
                .iter()
                .all(|list| list.iter().any(|other| other.id == item.id))
    };
    let longest = lists.iter().map(Vec::len).max().unwrap_or_default();
    let in_turn = || {
        (0..longest).flat_map(|row| lists.iter().filter_map(move |list| list.get(row)))
    };
    let mut picked: Vec<MetaItemPreview> = Vec::with_capacity(MOST);
    for item in in_turn()
        .filter(|item| shared(item))
        .chain(in_turn().filter(|item| !shared(item)))
    {
        if picked.len() == MOST {
            break;
        }
        if item.id != id && !picked.iter().any(|other| other.id == item.id) {
            picked.push(item.clone());
        }
    }
    picked
}
