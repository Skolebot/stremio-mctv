//! The rows on Home: their order, their names and which are hidden. Stremio keeps that in the account for its
//! supporters (`premiumPrefs.catalogWeights`), so that it's the same in every Stremio app; for others it's kept here.
//! (As `app/src/home_rows.rs` of the PC app does it, without the window.)
//!
//! In the account each row is only a number: its place among all rows as the add-ons bring them, below zero when it's
//! hidden, and with a name of its own `[number, "name"]`. The list's order is the rows' order.

use crate::{app, env, profiles, store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
};
use stremio_core::{
    models::catalogs_with_extra::CatalogsWithExtra,
    types::addon::{Descriptor, ManifestCatalog, ManifestResource},
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Row {
    key: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    hidden: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// What the account said last.
    weights: Value,
    rows: Vec<Row>,
}

/// A row as the settings page shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct One {
    pub key: String,
    /// What it is called by itself.
    pub name: String,
    /// A name of its own.
    pub title: Option<String>,
    pub addon: String,
    pub hidden: bool,
}

#[derive(Default)]
struct State {
    who: String,
    kept: Kept,
    /// The account can keep it.
    shared: bool,
}

fn state() -> MutexGuard<'static, State> {
    static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A row's own mark. (An add-on's address can hold a key: it doesn't go into what is kept.)
fn key(base: &str, kind: &str, id: &str) -> String {
    let mark = base.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3));
    format!("{mark:016x}:{kind}:{id}")
}

/// Every row there could be, as Stremio counts them: their keys, and the add-on each is from.
fn all_rows(addons: &[Descriptor]) -> Vec<(String, String)> {
    addons
        .iter()
        .filter(|addon| addon.manifest.resources.iter().any(|resource| match resource {
            ManifestResource::Short(name) | ManifestResource::Full { name, .. } => name == "catalog" || name == "meta",
        }))
        .flat_map(|addon| {
            let own = |catalog: &&ManifestCatalog| {
                !catalog.extra.iter().any(|extra| extra.is_required || extra.name == "lastVideosIds" || extra.name == "calendarVideosIds")
            };
            addon.manifest.catalogs.iter().filter(own).map(|catalog| (key(addon.transport_url.as_str(), &catalog.r#type, &catalog.id), addon.manifest.name.clone()))
        })
        .collect()
}

/// What the account's numbers mean with these add-ons.
fn from_weights(weights: &Value, all: &[(String, String)]) -> Vec<Row> {
    let mut rows: Vec<(usize, usize, Row)> = all.iter().enumerate().map(|(i, (key, _))| (i, i, Row { key: key.clone(), ..Row::default() })).collect();
    for (place, weight) in weights["board"].as_array().into_iter().flatten().enumerate() {
        let (number, title) = match weight {
            Value::Array(both) => (both.first().and_then(Value::as_i64), both.get(1).and_then(Value::as_str)),
            number => (number.as_i64(), None),
        };
        let Some(number) = number else { continue };
        let Some(row) = usize::try_from(number.unsigned_abs()).ok().and_then(|number| number.checked_sub(1)).and_then(|at| rows.get_mut(at)) else { continue };
        row.0 = place;
        row.2.hidden = number < 0;
        row.2.title = title.map(str::trim).filter(|title| !title.is_empty()).map(str::to_owned);
    }
    rows.sort_by_key(|(place, number, _)| (*place, *number));
    rows.into_iter().map(|(_, _, row)| row).collect()
}

fn to_weights(rows: &[Row], all: &[(String, String)]) -> Vec<Value> {
    arranged(rows, all)
        .into_iter()
        .filter_map(|row| {
            let number = i64::try_from(all.iter().position(|(key, _)| *key == row.key)? + 1).ok()?;
            let number = if row.hidden { -number } else { number };
            Some(match row.title {
                Some(title) => json!([number, title]),
                None => json!(number),
            })
        })
        .collect()
}

/// All rows of these add-ons in their order: those of a new add-on come last.
fn arranged(rows: &[Row], all: &[(String, String)]) -> Vec<Row> {
    let mut out: Vec<Row> = rows.iter().filter(|row| all.iter().any(|(key, _)| *key == row.key)).cloned().collect();
    for (key, _) in all {
        if !out.iter().any(|row| row.key == *key) {
            out.push(Row { key: key.clone(), ..Row::default() });
        }
    }
    out
}

/// How Home's catalogues follow each other: the number of each that is to be seen, and its own name if it has one.
pub fn order(board: &CatalogsWithExtra) -> Vec<(usize, Option<String>)> {
    let state = state();
    let places: HashMap<&str, (usize, &Row)> = state.kept.rows.iter().enumerate().map(|(place, row)| (row.key.as_str(), (place, row))).collect();
    let mut out: Vec<(usize, usize, Option<String>)> = board
        .catalogs
        .iter()
        .enumerate()
        .filter_map(|(index, catalog)| {
            let request = &catalog.first()?.request;
            let row = places.get(key(request.base.as_str(), &request.path.r#type, &request.path.id).as_str());
            match row {
                Some((_, row)) if row.hidden => None,
                Some((place, row)) => Some((*place, index, row.title.clone())),
                None => Some((usize::MAX, index, None)),
            }
        })
        .collect();
    out.sort_by_key(|(place, index, _)| (*place, *index));
    out.into_iter().map(|(_, index, title)| (index, title)).collect()
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
}

/// What Home calls a row by itself. (As `app.rs` does.)
fn called(name: Option<&str>, kind: &str, id: &str) -> String {
    let name = name.map_or_else(|| capital(id), str::to_owned);
    let kinds = if kind == "movie" { "Films".to_owned() } else { capital(kind) };
    if name.to_lowercase().contains(&kinds.to_lowercase()) { name } else { format!("{name} {kinds}") }
}

/// The rows there are on Home, in their order, to change them in.
pub fn list(board: &CatalogsWithExtra, addons: &[Descriptor]) -> Vec<One> {
    let all = all_rows(addons);
    let rows = arranged(&state().kept.rows, &all);
    let mut names: HashMap<String, String> = board
        .catalogs
        .iter()
        .filter_map(|catalog| {
            let request = &catalog.first()?.request;
            let path = &request.path;
            let name = addons
                .iter()
                .filter(|addon| addon.transport_url == request.base)
                .flat_map(|addon| &addon.manifest.catalogs)
                .find(|catalog| catalog.id == path.id && catalog.r#type == path.r#type)
                .and_then(|catalog| catalog.name.as_deref());
            Some((key(request.base.as_str(), &path.r#type, &path.id), called(name, &path.r#type, &path.id)))
        })
        .collect();
    rows.into_iter()
        .filter_map(|row| {
            let name = names.remove(&row.key)?;
            let addon = all.iter().find(|(key, _)| *key == row.key).map(|(_, addon)| addon.clone()).unwrap_or_default();
            Some(One { key: row.key, name, title: row.title, addon, hidden: row.hidden })
        })
        .collect()
}

/// What the list says, for these add-ons.
fn from_list(list: Vec<One>, all: &[(String, String)]) -> Vec<Row> {
    let rows: Vec<Row> = list
        .into_iter()
        .map(|one| {
            let title = one.title.as_deref().map(str::trim).filter(|title| !title.is_empty() && *title != one.name).map(str::to_owned);
            Row { key: one.key, title, hidden: one.hidden }
        })
        .collect();
    arranged(&rows, all)
}

fn place_of(who: &str) -> String {
    format!("home-rows:{who}")
}

/// What was kept here for whoever this is, before Home is shown; then what the account says.
pub fn opened(who: &str) {
    let kept = store::get(&place_of(who));
    *state() = State { who: who.to_owned(), kept, shared: false };
    env::spawn(profiles::rows());
}

/// What Stremio says about this account. True when Home looks different now.
pub async fn heard(who: &str, weights: Option<Value>, shared: bool, addons: &[Descriptor]) -> bool {
    let mut state = state();
    if state.who != who {
        return false;
    }
    state.shared = shared;
    let weights = weights.unwrap_or(Value::Null);
    // The same as last time: then what is kept here is the better knowledge, since the numbers
    // mean something else once an add-on has come or gone.
    if !shared || weights.is_null() || weights == state.kept.weights {
        return false;
    }
    let rows = from_weights(&weights, &all_rows(addons));
    let new = rows != state.kept.rows;
    state.kept = Kept { weights, rows };
    if new {
        store::put(&place_of(who), &state.kept);
    }
    new
}

/// The list as it was changed: kept here, and in the account when that can hold it.
pub fn change(list: Vec<One>, addons: &[Descriptor]) {
    let all = all_rows(addons);
    let rows = from_list(list, &all);
    let (who, weights) = {
        let mut state = state();
        if state.kept.rows == rows {
            return;
        }
        let mut weights = if state.kept.weights.is_object() { state.kept.weights.clone() } else { json!({"search": [], "streams": []}) };
        weights["board"] = Value::Array(to_weights(&rows, &all));
        state.kept.rows = rows;
        let send = state.shared.then(|| weights.clone());
        if state.shared {
            state.kept.weights = weights;
        }
        store::put(&place_of(&state.who), &state.kept);
        (state.who.clone(), send)
    };
    app::later(|tv| tv.rows_moved());
    let Some(weights) = weights else { return };
    env::spawn(async move {
        // (Another profile meanwhile: these rows aren't its own.)
        if profiles::here().is_none_or(|(id, _)| id != who) {
            return;
        }
        if let Err(why) = profiles::save_weights(weights).await {
            tracing::warn!(%why, "the order of the rows didn't get to the account");
            app::later(|tv| tv.rows_unsaved());
        }
    });
}

impl crate::app::Tv {
    pub fn rows_moved(&mut self) {}
    /// Home is changed here, but Stremio couldn't save it to the account.
    pub fn rows_unsaved(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(names: &[&str]) -> Vec<(String, String)> {
        names.iter().map(|name| ((*name).to_owned(), "add-on".to_owned())).collect()
    }
    fn said(rows: &[Row]) -> Vec<String> {
        rows.iter().map(|row| format!("{}{}{}", if row.hidden { "-" } else { "" }, row.key, row.title.as_deref().map(|title| format!("={title}")).unwrap_or_default())).collect()
    }

    #[test]
    fn the_accounts_numbers_mean_the_same_as_in_stremio() {
        let all = all(&["a", "b", "c", "d"]);
        let weights = json!({"board": [3, [-1, "Mine"], 2], "search": [2, 1], "streams": []});
        let rows = from_weights(&weights, &all);
        assert_eq!(said(&rows), ["c", "-a=Mine", "b", "d"]);
        assert_eq!(json!(to_weights(&rows, &all)), json!([3, [-1, "Mine"], 2, 4]));
        // Numbers without a row, or none at all, don't matter.
        assert_eq!(said(&from_weights(&json!({"board": [9, 0, "x", null, 2]}), &all)), ["a", "c", "d", "b"]);
        assert_eq!(said(&from_weights(&Value::Null, &all)), ["a", "b", "c", "d"]);
    }

    #[test]
    fn rows_stay_theirs_when_add_ons_come_and_go() {
        let rows = from_weights(&json!({"board": [3, -1, 2]}), &all(&["a", "b", "c"]));
        assert_eq!(said(&rows), ["c", "-a", "b"]);
        assert_eq!(json!(to_weights(&rows, &all(&["new", "a", "c"]))), json!([3, -2, 1]));
    }

    #[test]
    fn the_list_says_the_order_and_only_names_of_their_own() {
        let one = |key: &str, title: Option<&str>, hidden| One { key: key.into(), name: "Popular Films".into(), title: title.map(str::to_owned), hidden, ..One::default() };
        let list = vec![one("c", Some(" Mine "), false), one("a", Some("Popular Films"), true), one("gone", None, false), one("b", Some(" "), false)];
        assert_eq!(said(&from_list(list, &all(&["a", "b", "c", "d"]))), ["c=Mine", "-a", "b", "d"]);
        assert_eq!(called(Some("Popular"), "movie", "top"), "Popular Films");
        assert_eq!(called(Some("New series"), "series", "year"), "New series");
        assert_eq!(called(None, "tv", "channels"), "Channels Tv");
    }

    #[test]
    fn an_add_ons_address_is_not_kept() {
        let key = key("https://a.example/secret-key/manifest.json", "movie", "top");
        assert!(key.ends_with(":movie:top") && !key.contains("secret"));
    }

    #[test]
    fn what_the_account_says_is_kept_for_whoever_is_open() {
        env::install_for_tests();
        let addon: Descriptor = serde_json::from_value(json!({
            "transportUrl": "https://a.example/manifest.json",
            "manifest": {"id": "a", "version": "1.0.0", "name": "A", "types": ["movie"], "resources": ["catalog"],
                "catalogs": [{"type": "movie", "id": "one"}, {"type": "movie", "id": "two"}]},
        }))
        .unwrap();
        let addons = [addon];
        *state() = State { who: "me".into(), ..State::default() };
        let hear = |who, weights: Value, shared| futures::executor::block_on(heard(who, Some(weights), shared, &addons));
        assert!(!hear("somebody else", json!({"board": [2, 1]}), true));
        assert!(!hear("me", json!({"board": [2, 1]}), false));
        assert!(hear("me", json!({"board": [2, 1]}), true));
        assert!(!hear("me", json!({"board": [2, 1]}), true));
        assert_eq!(store::get::<Kept>("home-rows:me").rows.len(), 2);
        assert!(store::get::<Kept>("home-rows:me").rows[0].key.ends_with(":two"));
    }
}
