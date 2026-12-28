//! Playlists: films, shows and single episodes in an order of one's own, played one after the other. (Stremio's account
//! has no place for them: they're kept on this television, for each profile. The same as in the PC app.)

use crate::{app::Item as Shown, store};
use serde::{Deserialize, Serialize};
use std::{
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

const PLACE: &str = "playlists";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct One {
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
pub struct List {
    pub id: String,
    pub name: String,
    pub items: Vec<One>,
}

#[derive(Default)]
struct State {
    who: String,
    lists: Vec<List>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn opened(who: &str) {
    *state() = State { who: who.to_owned(), lists: store::get(&format!("{PLACE}:{who}")) };
}

pub fn all() -> Vec<List> {
    state().lists.clone()
}

pub fn get(id: &str) -> Option<List> {
    state().lists.iter().find(|list| list.id == id).cloned()
}

fn change<T>(with: impl FnOnce(&mut Vec<List>) -> T) -> T {
    let mut state = state();
    let done = with(&mut state.lists);
    store::put(&format!("{PLACE}:{}", state.who), &state.lists);
    done
}

/// "New Playlist", or with a number if there is one already.
fn free_name(lists: &[List]) -> String {
    (1..)
        .map(|n| if n == 1 { "New Playlist".to_owned() } else { format!("New Playlist {n}") })
        .find(|name| lists.iter().all(|list| list.name != *name))
        .unwrap_or_default()
}

/// Puts it at the end, of a new list if none is named. Says which list it is.
pub fn add(list: Option<&str>, one: One) -> Option<String> {
    change(|lists| {
        let id = match list {
            Some(id) => id.to_owned(),
            None => {
                let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_millis()).unwrap_or_default();
                let new = List { id: format!("{now}-{}", lists.len()), name: free_name(lists), items: vec![] };
                lists.insert(0, new);
                lists[0].id.clone()
            }
        };
        let list = lists.iter_mut().find(|list| list.id == id)?;
        // (Once more isn't an error: it goes to the end.)
        list.items.retain(|other| other.id != one.id || other.video != one.video);
        list.items.push(one);
        Some(list.name.clone())
    })
}

pub fn rename(id: &str, name: &str) {
    let name = name.trim();
    if !name.is_empty() {
        change(|lists| {
            if let Some(list) = lists.iter_mut().find(|list| list.id == id) {
                name.clone_into(&mut list.name);
            }
        });
    }
}

pub fn remove(id: &str) {
    change(|lists| lists.retain(|list| list.id != id));
}

pub fn take_out(id: &str, place: usize) {
    change(|lists| {
        if let Some(list) = lists.iter_mut().find(|list| list.id == id && place < list.items.len()) {
            list.items.remove(place);
        }
    });
}

/// One place up or down.
pub fn shift(id: &str, place: usize, by: isize) {
    change(|lists| {
        let Some(list) = lists.iter_mut().find(|list| list.id == id) else { return };
        if let Some(to) = place.checked_add_signed(by).filter(|to| *to < list.items.len() && place < list.items.len()) {
            list.items.swap(place, to);
        }
    });
}

/// Everybody once, in an order nobody knows.
pub fn shuffled(mut items: Vec<One>, mut seed: u64) -> Vec<One> {
    for last in (1..items.len()).rev() {
        // (splitmix64)
        seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = (seed ^ (seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        items.swap(last, ((mixed ^ (mixed >> 31)) % (last as u64 + 1)) as usize);
    }
    items
}

pub fn chance() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(7, |now| now.as_nanos() as u64)
}

impl One {
    pub fn of(item: &Shown) -> Self {
        Self { id: item.id.clone(), kind: item.kind.clone(), name: item.name.clone(), poster: item.other.clone(), ..Self::default() }
    }
    /// What is said small beside it.
    pub fn line(&self) -> String {
        match (&self.video, self.kind.as_str()) {
            (Some(_), _) if self.note.is_empty() => format!("S{}, E{}", self.season, self.episode),
            (Some(_), _) => format!("S{}, E{}  ·  {}", self.season, self.episode, self.note),
            (None, kind) => crate::app::kind_name(kind),
        }
    }
    pub fn shown(&self) -> Shown {
        use crate::app::{hub, or};
        Shown {
            kind: self.kind.clone(),
            id: self.id.clone(),
            name: self.name.clone(),
            card: self.poster.clone(),
            other: self.poster.clone(),
            back: or(hub(&self.id, "background"), self.poster.clone()),
            logo: hub(&self.id, "logo"),
            line: self.line(),
            sub: self.line(),
            ..Shown::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shuffled_list_has_the_same_in_it() {
        let items: Vec<One> = (0..9).map(|n| One { id: n.to_string(), ..One::default() }).collect();
        let mixed = shuffled(items.clone(), 5);
        assert_ne!(mixed, items);
        let mut ids: Vec<_> = mixed.iter().map(|one| one.id.clone()).collect();
        ids.sort();
        assert_eq!(ids, items.iter().map(|one| one.id.clone()).collect::<Vec<_>>());
    }

    #[test]
    fn names_are_free() {
        let list = |name: &str| List { name: name.into(), ..List::default() };
        assert_eq!(free_name(&[]), "New Playlist");
        assert_eq!(free_name(&[list("New Playlist"), list("New Playlist 3")]), "New Playlist 2");
    }
}
