//! Playlists: films, shows and single episodes in an order of one's own, played one after the
//! other. (Stremio's account has no place for them: they're kept on this PC, for each profile.)

use std::{
    collections::VecDeque,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

use core_env::DesktopEnv;
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use stremio_core::runtime::Runtime;

use crate::{
    AppModel, Lists, MainWindow, PlaylistCard, PlaylistEntry,
    image_cache::{self, Size},
    navigation::{NavigationController, NavigationIntent},
    playback::find_meta_preview,
    profiles,
};

const PLACE: &str = "playlists";
/// So many pictures make up a list's own.
const TILES: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub note: String,
    pub poster: String,
    /// One episode, or the show wherever it was left.
    pub video: Option<String>,
    pub season: i32,
    pub episode: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct List {
    id: String,
    name: String,
    items: Vec<Item>,
}

#[derive(Default)]
struct State {
    who: String,
    lists: Vec<List>,
    /// What plays, and what comes after it.
    now: Option<Item>,
    rest: VecDeque<Item>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The lists of whoever this is.
pub async fn load(who: &str) {
    let text = match profiles::active_profile_id().await {
        Ok(local) => profiles::setting(&local, &format!("{PLACE}:{who}")).await.ok().flatten(),
        Err(_) => None,
    };
    let mut state = state();
    *state = State {
        who: who.to_owned(),
        lists: text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default(),
        ..State::default()
    };
}

fn save() {
    let (place, text) = {
        let state = state();
        let Ok(text) = serde_json::to_string(&state.lists) else { return };
        (format!("{PLACE}:{}", state.who), text)
    };
    tokio::spawn(async move {
        if let Ok(local) = profiles::active_profile_id().await
            && let Err(error) = profiles::set_setting(&local, &place, &text).await
        {
            tracing::warn!(%error, "could not keep the playlists");
        }
    });
}

/// "New Playlist", or with a number if there is one already.
fn free_name(lists: &[List]) -> String {
    (1..)
        .map(|n| if n == 1 { "New Playlist".to_owned() } else { format!("New Playlist {n}") })
        .find(|name| lists.iter().all(|list| list.name != *name))
        .unwrap_or_default()
}

fn new_list(lists: &mut Vec<List>) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_millis()).unwrap_or_default();
    let id = format!("{now}-{}", lists.len());
    let name = free_name(lists);
    lists.insert(0, List { id: id.clone(), name, items: Vec::new() });
    id
}

/// The lists that something can be put into: their places and names.
pub fn names() -> Vec<(String, String)> {
    state().lists.iter().map(|list| (format!("list:{}", list.id), list.name.clone())).collect()
}

/// Puts it at the end, of a new list if there is none by that name. Says which list it is.
pub fn add(list: Option<&str>, item: Item) -> Option<String> {
    let name = {
        let mut state = state();
        let id = match list {
            Some(id) => id.to_owned(),
            None => new_list(&mut state.lists),
        };
        let list = state.lists.iter_mut().find(|list| list.id == id)?;
        // (Once more isn't an error: it goes to the end.)
        list.items.retain(|other| other.id != item.id || other.video != item.video);
        list.items.push(item);
        list.name.clone()
    };
    save();
    Some(name)
}

/// A title as it is in a list.
pub fn title(model: &AppModel, id: &str) -> Option<Item> {
    if let Some(preview) = find_meta_preview(model, id) {
        return Some(Item {
            id: id.to_owned(),
            kind: preview.r#type.clone(),
            name: preview.name.clone(),
            note: preview.release_info.clone().unwrap_or_default(),
            poster: preview.poster.as_ref().map(ToString::to_string).unwrap_or_default(),
            ..Item::default()
        });
    }
    let item = model.ctx.library.items.get(id)?;
    Some(Item {
        id: id.to_owned(),
        kind: item.r#type.clone(),
        name: item.name.clone(),
        poster: item.poster.as_ref().map(ToString::to_string).unwrap_or_default(),
        ..Item::default()
    })
}

/// An episode of the show whose page is open.
pub fn episode(ui: &MainWindow, model: &AppModel, video: &str) -> Option<Item> {
    let episode = ui.get_detail_episodes().iter().find(|episode| episode.id == video)?;
    let show = title(model, &ui.get_detail_id()).unwrap_or_else(|| Item {
        id: ui.get_detail_id().to_string(),
        kind: "series".to_owned(),
        name: ui.get_detail_title().to_string(),
        ..Item::default()
    });
    Some(Item {
        note: episode.title.to_string(),
        video: Some(video.to_owned()),
        season: ui.get_detail_active_season(),
        episode: episode.episode_num,
        ..show
    })
}

/// The episode that a show's page was opened for, and its season.
pub fn wanted(id: &str) -> Option<(i32, String)> {
    let state = state();
    let now = state.now.as_ref().filter(|now| now.id == id)?;
    Some((now.season, now.video.clone()?))
}

/// Something of a list has ended, and there is more of it.
pub fn goes_on(id: &str, video: Option<&str>) -> bool {
    let state = state();
    !state.rest.is_empty() && state.now.as_ref().is_some_and(|now| now.id == id && (now.video.is_none() || now.video.as_deref() == video))
}

/// The player was closed: that's the end of the list too.
pub fn closed() {
    let mut state = state();
    state.now = None;
    state.rest.clear();
}

fn note(items: &[Item]) -> String {
    match items.len() {
        0 => "Empty".to_owned(),
        1 => "1 title".to_owned(),
        n => format!("{n} titles"),
    }
}

fn pictures(items: &[Item]) -> ModelRc<slint::Image> {
    let mut seen = Vec::new();
    for item in items {
        if !item.poster.is_empty() && !seen.contains(&item.poster.as_str()) {
            seen.push(item.poster.as_str());
        }
        if seen.len() == TILES {
            break;
        }
    }
    ModelRc::new(VecModel::from(seen.into_iter().map(|url| image_cache::wanted(Size::Card, url)).collect::<Vec<_>>()))
}

fn line(item: &Item) -> PlaylistEntry {
    let what = if item.video.is_some() {
        if item.note.is_empty() {
            format!("S{}, E{}", item.season, item.episode)
        } else {
            format!("S{}, E{}  ·  {}", item.season, item.episode, item.note)
        }
    } else {
        let kind = match item.kind.as_str() {
            "movie" => "Movie",
            "series" => "TV Show",
            _ => "",
        };
        [kind, &item.note].into_iter().filter(|word| !word.is_empty()).collect::<Vec<_>>().join("  ·  ")
    };
    PlaylistEntry {
        id: item.id.as_str().into(),
        kind: item.kind.as_str().into(),
        title: item.name.as_str().into(),
        note: what.into(),
        picture: if item.poster.is_empty() { slint::Image::default() } else { image_cache::wanted(Size::Card, &item.poster) },
    }
}

/// Everything on the page.
pub fn show(ui: &MainWindow) {
    let lists = ui.global::<Lists>();
    let state = state();
    let cards: Vec<_> = state
        .lists
        .iter()
        .map(|list| PlaylistCard {
            id: list.id.as_str().into(),
            name: list.name.as_str().into(),
            note: note(&list.items).into(),
            pictures: pictures(&list.items),
        })
        .collect();
    lists.set_all(ModelRc::new(VecModel::from(cards)));
    let open = lists.get_open_id();
    let list = state.lists.iter().find(|list| list.id == open.as_str());
    lists.set_open_id(list.map(|list| list.id.as_str().into()).unwrap_or_default());
    lists.set_name(list.map(|list| list.name.as_str().into()).unwrap_or_default());
    lists.set_note(list.map(|list| note(&list.items).into()).unwrap_or_default());
    lists.set_pictures(list.map(|list| pictures(&list.items)).unwrap_or_default());
    let entries: Vec<_> = list.map(|list| list.items.iter().map(line).collect()).unwrap_or_default();
    // (In place, so that what the pointer is on stays there.)
    let shown = lists.get_items();
    if let Some(shown) = shown.as_any().downcast_ref::<VecModel<PlaylistEntry>>().filter(|shown| shown.row_count() == entries.len()) {
        for (row, entry) in entries.into_iter().enumerate() {
            shown.set_row_data(row, entry);
        }
    } else {
        lists.set_items(ModelRc::new(VecModel::from(entries)));
    }
}

/// Pictures have come: is one of them for this page?
pub fn pictures_came(ui: &MainWindow) {
    if ui.get_active_tab() == 13 {
        show(ui);
    }
}

fn change(ui: &MainWindow, with: impl FnOnce(&mut List)) {
    {
        let mut state = state();
        let open = ui.global::<Lists>().get_open_id();
        let Some(list) = state.lists.iter_mut().find(|list| list.id == open.as_str()) else { return };
        with(list);
    }
    save();
    show(ui);
}

fn moved(items: &mut Vec<Item>, from: usize, by: i32) {
    let Some(to) = from.checked_add_signed(by as isize).filter(|to| *to < items.len() && from < items.len()) else { return };
    let item = items.remove(from);
    items.insert(to, item);
}

/// Everybody once, in an order nobody knows.
fn shuffled(mut items: Vec<Item>, mut seed: u64) -> Vec<Item> {
    for last in (1..items.len()).rev() {
        // (splitmix64)
        seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = (seed ^ (seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        items.swap(last, ((mixed ^ (mixed >> 31)) % (last as u64 + 1)) as usize);
    }
    items
}

type App = Arc<Runtime<DesktopEnv, AppModel>>;

fn start(ui: &MainWindow, runtime: &App, navigation: &NavigationController, mut items: VecDeque<Item>) {
    let Some(item) = items.pop_front() else { return };
    tracing::info!(then = items.len(), episode = item.video.is_some(), "something from a playlist");
    {
        let mut state = state();
        state.now = Some(item.clone());
        state.rest = items;
    }
    crate::models::details::open_details_route(ui, runtime, navigation, &item.id);
    // Its page has to be asked for, and then it plays by itself. (A moment later: a page that was
    // open for the one before has to let go of that first.)
    let (weak, id) = (ui.as_weak(), item.id.clone());
    slint::Timer::single_shot(std::time::Duration::from_millis(80), move || {
        if let Some(ui) = weak.upgrade().filter(|ui| ui.get_detail_id() == id.as_str() && ui.get_show_details()) {
            ui.set_detail_asked(true);
        }
    });
    crate::models::details::load_meta_details_for_video(runtime, item.id, Some(item.kind), item.video);
}

pub fn setup(ui: &MainWindow, runtime: &App, navigation: &NavigationController) {
    let lists = ui.global::<Lists>();
    let weak = ui.as_weak();
    lists.on_open({
        let weak = weak.clone();
        move |id| {
            if let Some(ui) = weak.upgrade() {
                ui.global::<Lists>().set_open_id(id);
                show(&ui);
            }
        }
    });
    lists.on_create({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let id = new_list(&mut state().lists);
            save();
            ui.global::<Lists>().set_open_id(id.into());
            show(&ui);
        }
    });
    lists.on_rename({
        let weak = weak.clone();
        move |name| {
            let name = name.trim().to_owned();
            if let Some(ui) = weak.upgrade().filter(|_| !name.is_empty()) {
                change(&ui, |list| list.name = name);
            }
        }
    });
    lists.on_delete({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let open = ui.global::<Lists>().get_open_id();
            state().lists.retain(|list| list.id != open.as_str());
            save();
            show(&ui);
        }
    });
    lists.on_remove({
        let weak = weak.clone();
        move |row| {
            if let (Some(ui), Ok(row)) = (weak.upgrade(), usize::try_from(row)) {
                change(&ui, |list| {
                    if row < list.items.len() {
                        list.items.remove(row);
                    }
                });
            }
        }
    });
    lists.on_move({
        let weak = weak.clone();
        move |row, by| {
            if let (Some(ui), Ok(row)) = (weak.upgrade(), usize::try_from(row)) {
                change(&ui, |list| moved(&mut list.items, row, by));
            }
        }
    });
    lists.on_play({
        let (weak, runtime, navigation) = (weak.clone(), runtime.clone(), navigation.clone());
        move |from, shuffle| {
            let Some(ui) = weak.upgrade() else { return };
            let open = ui.global::<Lists>().get_open_id();
            let items = state().lists.iter().find(|list| list.id == open.as_str()).map(|list| list.items.clone()).unwrap_or_default();
            let items = if shuffle {
                let seed = SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_nanos() as u64).unwrap_or_default();
                shuffled(items, seed)
            } else {
                items.into_iter().skip(usize::try_from(from).unwrap_or_default()).collect()
            };
            start(&ui, &runtime, &navigation, items.into());
        }
    });
    // One has ended: on with the next.
    lists.on_go_on({
        let (runtime, navigation) = (runtime.clone(), navigation.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let rest = std::mem::take(&mut state().rest);
            if ui.get_show_player() {
                ui.invoke_player_close();
            }
            // (Not a pile of pages: back to the list, and from there to the next one's.)
            if navigation.snapshot().open_title().is_some() {
                navigation.dispatch_and_project(&ui, NavigationIntent::Back);
            }
            start(&ui, &runtime, &navigation, rest);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(names: &str) -> Vec<Item> {
        names.chars().map(|name| Item { id: name.to_string(), ..Item::default() }).collect()
    }

    fn names(items: &[Item]) -> String {
        items.iter().map(|item| item.id.as_str()).collect()
    }

    #[test]
    fn things_move_up_and_down_but_not_out() {
        let mut list = items("abcd");
        moved(&mut list, 0, 1);
        assert_eq!(names(&list), "bacd");
        moved(&mut list, 3, -1);
        assert_eq!(names(&list), "badc");
        moved(&mut list, 0, -1);
        moved(&mut list, 3, 1);
        moved(&mut list, 9, -1);
        assert_eq!(names(&list), "badc");
    }

    #[test]
    fn a_shuffled_list_has_everybody_once() {
        for seed in 0..50 {
            let mut all: Vec<char> = names(&shuffled(items("abcdefg"), seed)).chars().collect();
            all.sort_unstable();
            assert_eq!(all.into_iter().collect::<String>(), "abcdefg");
        }
        assert!((0..20).any(|seed| names(&shuffled(items("abcdefg"), seed)) != "abcdefg"));
        assert!(shuffled(Vec::new(), 1).is_empty());
    }

    #[test]
    fn new_lists_have_names_of_their_own() {
        let mut lists = Vec::new();
        new_list(&mut lists);
        new_list(&mut lists);
        let mut names: Vec<_> = lists.iter().map(|list| list.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["New Playlist", "New Playlist 2"]);
        assert_ne!(lists[0].id, lists[1].id);
    }
}
