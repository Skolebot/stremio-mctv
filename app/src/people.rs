//! Actors and directors in the search, and something from the library when nobody can decide.
//!
//! Stremio's add-ons find titles by the names in them but don't know people. Wikipedia does:
//! its open search says who somebody is and has a picture (`people_find.rs`).

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use slint::{ComponentHandle, Model};
use stremio_core::runtime::Runtime;

use crate::{
    AppModel, Extras, MainWindow, SearchIdea, image_cache,
    people_find::{any, find},
};
use core_env::DesktopEnv;

/// How long nobody types before it's asked.
const RESTS: Duration = Duration::from_millis(280);

static TYPED: AtomicU64 = AtomicU64::new(0);

/// People whose name begins like what is typed, below the titles.
pub fn while_typing(ui: &MainWindow, query: &str) {
    let ticket = TYPED.fetch_add(1, Ordering::Relaxed) + 1;
    let query = query.trim().to_owned();
    if query.chars().count() < 3 || !ui.global::<Extras>().get_find_people() {
        return;
    }
    let ui = ui.as_weak();
    tokio::spawn(async move {
        tokio::time::sleep(RESTS).await;
        if TYPED.load(Ordering::Relaxed) != ticket {
            return;
        }
        let found = find(&query).await;
        if found.is_empty() || TYPED.load(Ordering::Relaxed) != ticket {
            return;
        }
        let _ = ui.upgrade_in_event_loop(move |ui| {
            if TYPED.load(Ordering::Relaxed) != ticket {
                return;
            }
            // (There's room for a few titles and a person.)
            let mut ideas: Vec<SearchIdea> = ui.get_search_ideas().iter().filter(|idea| !idea.person).take(7 - found.len()).collect();
            // Somebody's name nearly typed out: then it's them that is looked for.
            let small = query.to_lowercase();
            let first = small.contains(' ') && found.first().is_some_and(|person| person.name.to_lowercase().starts_with(&small));
            let place = if first { 0 } else { ideas.len() };
            ideas.splice(place..place, found.into_iter().map(|person| SearchIdea {
                title: person.name.into(),
                note: person.note.into(),
                poster: image_cache::wanted(image_cache::Size::Card, &person.picture),
                poster_url: person.picture.into(),
                person: true,
                ..Default::default()
            }));
            ui.set_search_ideas(slint::ModelRc::new(slint::VecModel::from(ideas)));
        });
    });
}

/// Searches for what somebody was in, with who it is above that.
pub fn show(ui: &MainWindow, name: &str) {
    let extras = ui.global::<Extras>();
    extras.set_person(name.into());
    extras.set_person_note("".into());
    extras.set_person_picture(slint::Image::default());
    extras.set_person_picture_url("".into());
    ui.set_search_query(name.into());
    ui.invoke_global_search_submitted(name.into());
    if !extras.get_find_people() {
        return;
    }
    let (ui, name) = (ui.as_weak(), name.to_owned());
    tokio::spawn(async move {
        let found = find(&name).await;
        let Some(person) = found.into_iter().find(|person| person.name.eq_ignore_ascii_case(&name)) else { return };
        let _ = ui.upgrade_in_event_loop(move |ui| {
            let extras = ui.global::<Extras>();
            if extras.get_person() == name.as_str() {
                extras.set_person_note(person.note.into());
                extras.set_person_picture(image_cache::wanted(image_cache::Size::Card, &person.picture));
                extras.set_person_picture_url(person.picture.into());
            }
        });
    });
}

pub fn setup(ui: &MainWindow, runtime: &std::sync::Arc<Runtime<DesktopEnv, AppModel>>) {
    let extras = ui.global::<Extras>();
    extras.set_find_people(crate::config::load_config().find_people);
    extras.on_change_find_people({
        let ui = ui.as_weak();
        move |on| {
            if let Some(ui) = ui.upgrade() {
                ui.global::<Extras>().set_find_people(on);
            }
            let mut config = crate::config::load_config();
            config.find_people = on;
            crate::config::save_config(&config);
        }
    });
    extras.on_show_person({
        let ui = ui.as_weak();
        move |name| {
            if let Some(ui) = ui.upgrade() {
                show(&ui, &name);
            }
        }
    });
    extras.on_surprise({
        let (ui, runtime) = (ui.as_weak(), runtime.clone());
        let last = std::cell::RefCell::new(String::new());
        move |kind| {
            let Some(ui) = ui.upgrade() else { return };
            let wanted = match kind.as_str() {
                "Movies" => Some("movie"),
                "Series" => Some("series"),
                _ => None,
            };
            let chance = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| u64::from(now.subsec_nanos()) / 97);
            let picked = {
                let Ok(model) = runtime.model() else { return };
                any(
                    model.ctx.library.items.values().filter(|item| match wanted {
                        Some(kind) => item.r#type == kind,
                        None => matches!(item.r#type.as_str(), "movie" | "series"),
                    }),
                    &last.borrow(),
                    chance,
                )
                .map(|item| (item.id.clone(), item.r#type.clone()))
            };
            if let Some((id, kind)) = picked {
                *last.borrow_mut() = id.clone();
                ui.invoke_library_item_selected(id.into(), kind.into(), "".into());
            }
        }
    });
}
