//! What drops down under the search field: titles as you type, from the list Stremio itself has for that, and what was
//! searched for before.

use crate::models::details::{load_meta_details_for_video, open_details_route};
use crate::{AppModel, AppModelField, MainWindow, NavigationController, SearchIdea, image_cache};
use core_env::DesktopEnv;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{collections::HashMap, sync::Arc};
use stremio_core::runtime::{
    Runtime, RuntimeAction,
    msg::{Action, ActionLoad, ActionSearch},
};

const MOST: usize = 7;
const BEFORE: usize = 5;

/// The latest searches, without those that were only the way to a longer one.
fn latest(mut all: Vec<(String, chrono::DateTime<chrono::Utc>)>) -> Vec<String> {
    all.sort_by_key(|(_, when)| std::cmp::Reverse(*when));
    let mut out: Vec<String> = Vec::new();
    for (query, _) in all {
        let query = query.trim().to_owned();
        let small = query.to_lowercase();
        if !query.is_empty() && !out.iter().any(|other| other.to_lowercase().starts_with(&small)) {
            out.push(query);
        }
        if out.len() == BEFORE {
            break;
        }
    }
    out
}

fn show(ui: &MainWindow, runtime: &Arc<Runtime<DesktopEnv, AppModel>>, query: &str) {
    let query = query.trim();
    let ideas: Vec<SearchIdea> = if query.is_empty() {
        let Ok(model) = runtime.model() else { return };
        latest(model.ctx.search_history.items.iter().map(|(query, when)| (query.clone(), *when)).collect())
            .into_iter()
            .map(|query| SearchIdea { title: query.into(), before: true, ..Default::default() })
            .collect()
    } else {
        runtime.dispatch(RuntimeAction {
            field: Some(AppModelField::LocalSearch),
            action: Action::Search(ActionSearch::Search { search_query: query.to_owned(), max_results: MOST }),
        });
        let Ok(model) = runtime.model() else { return };
        model
            .local_search
            .search_results
            .iter()
            .map(|item| {
                let poster = item.poster.as_ref().map(url::Url::as_str).unwrap_or_default();
                let kind = match item.r#type.as_str() {
                    "movie" => "Movie",
                    "series" => "TV Show",
                    other => other,
                };
                SearchIdea {
                    id: item.id.as_str().into(),
                    media_type: item.r#type.as_str().into(),
                    title: item.name.as_str().into(),
                    note: item.release_info.as_ref().map_or_else(|| kind.to_owned(), |year| format!("{kind}  ·  {year}")).into(),
                    poster: image_cache::wanted(image_cache::Size::Card, poster),
                    poster_url: poster.into(),
                    before: false,
                    person: false,
                }
            })
            .collect()
    };
    ui.set_search_ideas(ModelRc::new(VecModel::from(ideas)));
}

pub fn setup(ui: &MainWindow, runtime: &Arc<Runtime<DesktopEnv, AppModel>>, navigation: &NavigationController) {
    let weak = ui.as_weak();
    ui.on_search_ideas_wanted({
        let (weak, runtime) = (weak.clone(), runtime.clone());
        move |query| {
            let Some(ui) = weak.upgrade() else { return };
            // The list of titles comes once, the first time that the field is used.
            if runtime.model().is_ok_and(|model| model.local_search.latest_records.is_none()) {
                runtime.dispatch(RuntimeAction { field: Some(AppModelField::LocalSearch), action: Action::Load(ActionLoad::LocalSearch) });
            }
            show(&ui, &runtime, &query);
            crate::people::while_typing(&ui, &query);
        }
    });
    ui.on_search_idea_picked({
        let (runtime, navigation) = (runtime.clone(), navigation.clone());
        move |index| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(idea) = usize::try_from(index).ok().and_then(|index| ui.get_search_ideas().row_data(index)) else { return };
            if idea.person {
                crate::people::show(&ui, &idea.title);
            } else if idea.before {
                ui.set_search_query(idea.title.clone());
                ui.invoke_global_search_submitted(idea.title);
            } else {
                let id = idea.id.to_string();
                open_details_route(&ui, &runtime, &navigation, &id);
                load_meta_details_for_video(&runtime, id, Some(idea.media_type.to_string()), None);
            }
        }
    });
}

/// Posters that have come.
pub fn patch(ui: &MainWindow, cards: &HashMap<&str, slint::Image>) -> usize {
    let ideas = ui.get_search_ideas();
    let mut updated = 0;
    let extras = ui.global::<crate::Extras>();
    if let Some(picture) = cards.get(extras.get_person_picture_url().as_str()) {
        extras.set_person_picture(picture.clone());
    }
    for i in 0..ideas.row_count() {
        let Some(mut idea) = ideas.row_data(i) else { continue };
        if let Some(poster) = cards.get(idea.poster_url.as_str()) {
            idea.poster = poster.clone();
            ideas.set_row_data(i, idea);
            updated += 1;
        }
    }
    updated
}

#[cfg(test)]
mod tests {
    use super::latest;
    use chrono::{TimeZone, Utc};

    #[test]
    fn only_whole_searches_are_remembered() {
        let at = |query: &str, second| (query.to_owned(), Utc.timestamp_opt(second, 0).unwrap());
        assert_eq!(latest(vec![at("har", 1), at("harb", 2), at("Harbor", 3), at("dune", 4), at(" ", 9)]), ["dune", "Harbor"]);
        assert_eq!(latest((0..9).map(|i| at(&format!("{i}x"), i)).collect()).len(), 5);
    }
}
