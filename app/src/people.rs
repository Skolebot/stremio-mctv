//! Actors and directors in the search, and something from the library when nobody can decide.
//!
//! Stremio's add-ons find titles by the names in them but don't know people. Wikipedia does:
//! its open search says who somebody is and has a picture.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, PoisonError, atomic::{AtomicU64, Ordering}},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Deserialize;
use slint::{ComponentHandle, Model};
use stremio_core::{runtime::Runtime, types::library::LibraryItem};

use crate::{AppModel, Extras, MainWindow, SearchIdea, image_cache};
use core_env::DesktopEnv;

const MOST: usize = 2;
/// How long nobody types before it's asked.
const RESTS: Duration = Duration::from_millis(280);

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub name: String,
    pub note: String,
    pub picture: String,
}

static FOUND: LazyLock<Mutex<HashMap<String, Vec<Person>>>> = LazyLock::new(Mutex::default);
static TYPED: AtomicU64 = AtomicU64::new(0);

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    pages: Vec<PageOf>,
}

#[derive(Deserialize)]
struct PageOf {
    title: String,
    description: Option<String>,
    thumbnail: Option<Thumbnail>,
}

#[derive(Deserialize)]
struct Thumbnail {
    url: String,
}

/// Who among the pages is known from films, in a few words.
fn people(answer: Answer) -> Vec<Person> {
    const WORK: [&str; 9] = ["actor", "actress", "film director", "filmmaker", "comedian", "screenwriter", "television presenter", "film producer", "film composer"];
    answer
        .pages
        .into_iter()
        .filter_map(|page| {
            let about = page.description?;
            let small = about.to_lowercase();
            // (Not "list of films by the actor", nor a character.)
            let somebody = WORK.iter().any(|work| small.contains(work))
                && !["list of", "wikimedia", "character", "film by", "series", "album", "award", "surname"].iter().any(|not| small.contains(not))
                && !page.title.to_lowercase().contains("filmography");
            somebody.then(|| Person {
                // "Chris Evans (actor)"
                name: page.title.split(" (").next().unwrap_or_default().to_owned(),
                note: about.split(" (").next().unwrap_or_default().to_owned(),
                picture: page
                    .thumbnail
                    .map(|picture| if picture.url.starts_with("//") { format!("https:{}", picture.url) } else { picture.url })
                    .unwrap_or_default(),
            })
        })
        .take(MOST)
        .collect()
}

async fn find(query: &str) -> Vec<Person> {
    let key = query.to_lowercase();
    if let Some(found) = FOUND.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
        return found.clone();
    }
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            // (Wikipedia asks for a name and where it comes from.)
            .user_agent("StremioTV/1.5 (https://github.com/Skolebot/stremio-mctv)")
            .build()
            .unwrap_or_default()
    });
    let Ok(url) = url::Url::parse_with_params("https://en.wikipedia.org/w/rest.php/v1/search/title", [("q", query), ("limit", "8")])
    else {
        return Vec::new();
    };
    let asked = async { CLIENT.get(url).send().await?.error_for_status()?.json::<Answer>().await };
    match asked.await {
        Ok(answer) => {
            let found = people(answer);
            let mut known = FOUND.lock().unwrap_or_else(PoisonError::into_inner);
            if known.len() > 300 {
                known.clear();
            }
            known.insert(key, found.clone());
            found
        }
        Err(error) => {
            tracing::debug!(error = %error.without_url(), "Wikipedia didn't answer");
            Vec::new()
        }
    }
}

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

/// Something from the library: not yet seen if there is any, and not the same as last time.
fn any<'a>(items: impl Iterator<Item = &'a LibraryItem>, last: &str, chance: u64) -> Option<&'a LibraryItem> {
    let all: Vec<&LibraryItem> = items.filter(|item| !item.removed && !item.temp).collect();
    let new: Vec<&LibraryItem> = all.iter().copied().filter(|item| item.state.times_watched == 0 && item.state.flagged_watched == 0).collect();
    let mut choice = if new.is_empty() { all } else { new };
    if choice.len() > 1 {
        choice.retain(|item| item.id != last);
    }
    // (The library has no order of its own: the same number must mean the same title.)
    choice.sort_by(|a, b| a.id.cmp(&b.id));
    let index = usize::try_from(chance % choice.len().max(1) as u64).unwrap_or_default();
    choice.get(index).copied()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_people_from_films() {
        let answer: Answer = serde_json::from_str(
            r#"{"pages":[
            {"title":"Tom Hanks","description":"American actor (born 1956)","thumbnail":{"url":"//upload.wikimedia.org/a/60px-x.jpg"}},
            {"title":"Tom Hanks filmography","description":"List of films by the actor","thumbnail":null},
            {"title":"Chris Evans (actor)","description":"American actor (born 1981)"},
            {"title":"Tom","description":"Given name"},{"title":"Tom Hardy","description":null}]}"#,
        )
        .unwrap();
        let found = people(answer);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].name.as_str(), found[0].note.as_str()), ("Tom Hanks", "American actor"));
        assert_eq!(found[0].picture, "https://upload.wikimedia.org/a/60px-x.jpg");
        assert_eq!(found[1].name, "Chris Evans");
    }
}
