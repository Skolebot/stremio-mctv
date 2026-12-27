//! The rows on Home: their order, their names and which are hidden. Stremio keeps that in the account for its
//! supporters (`premiumPrefs.catalogWeights`), so that it's the same in every Stremio app; for others it's kept here.
//!
//! In the account each row is only a number: its place among all rows as the add-ons bring them, below zero when it's
//! hidden, and with a name of its own `[number, "name"]`. The list's order is the rows' order.

use crate::{AppModel, HomeRow, MainWindow, image_cache, profiles};
use core_env::DesktopEnv;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
};
use stremio_core::{
    models::{catalogs_with_extra::CatalogsWithExtra, common::Loadable},
    runtime::Runtime,
    types::addon::{Descriptor, ManifestCatalog, ManifestResource},
};

type App = Arc<Runtime<DesktopEnv, AppModel>>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Row {
    key: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    hidden: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Kept {
    /// What the account said last.
    weights: Value,
    rows: Vec<Row>,
}

#[derive(Default)]
struct State {
    who: String,
    kept: Kept,
    /// The account can keep it.
    shared: bool,
}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(Mutex::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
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

fn place_of(who: &str) -> String {
    format!("home-rows:{who}")
}

/// What was kept here for whoever this is, before Home is shown.
pub async fn load(who: &str) {
    let kept = match profiles::active_profile_id().await {
        Ok(local) => profiles::setting(&local, &place_of(who)).await.ok().flatten(),
        Err(_) => None,
    };
    *state() = State { who: who.to_owned(), kept: kept.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default(), shared: false };
}

async fn keep(who: &str, kept: &Kept) {
    if let (Ok(local), Ok(text)) = (profiles::active_profile_id().await, serde_json::to_string(kept))
        && let Err(error) = profiles::set_setting(&local, &place_of(who), &text).await
    {
        tracing::warn!(%error, "could not keep the order of Home's rows");
    }
}

/// What Stremio says about this account. True when Home looks different now.
pub async fn heard(who: &str, weights: Option<Value>, shared: bool, addons: &[Descriptor]) -> bool {
    let kept = {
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
        if !new {
            return false;
        }
        state.kept.clone()
    };
    keep(who, &kept).await;
    true
}

fn addons(runtime: &App) -> Vec<Descriptor> {
    runtime.model().map(|model| model.ctx.profile.addons.clone()).unwrap_or_default()
}

/// The list to change them in.
fn list(ui: &MainWindow, runtime: &App) {
    let Ok(model) = runtime.model() else { return };
    let all = all_rows(&model.ctx.profile.addons);
    let names = crate::models::catalog_name_index(&model.ctx.profile.addons);
    let rows = arranged(&state().kept.rows, &all);
    let mut known = HashMap::new();
    for catalog in &model.board.catalogs {
        let Some(page) = catalog.first() else { continue };
        let path = &page.request.path;
        let name = names.get(&(page.request.base.as_str(), path.id.as_str(), path.r#type.as_str())).copied().unwrap_or(path.id.as_str());
        let pictures: Vec<slint::Image> = page
            .content
            .as_ref()
            .and_then(Loadable::ready)
            .into_iter()
            .flatten()
            .filter_map(|item| item.poster.as_ref())
            .map(|poster| image_cache::kept(image_cache::Size::Card, poster.as_str()))
            .filter(|picture| picture.size().width > 0)
            .take(3)
            .collect();
        known.insert(key(page.request.base.as_str(), &path.r#type, &path.id), (crate::models::row_title(name, &path.r#type), pictures));
    }
    let rows: Vec<HomeRow> = rows
        .into_iter()
        .filter_map(|row| {
            let (name, pictures) = known.remove(&row.key)?;
            Some((row, name, pictures))
        })
        .enumerate()
        .map(|(place, (row, name, pictures))| HomeRow {
            addon: all.iter().find(|(key, _)| *key == row.key).map(|(_, addon)| addon.as_str().into()).unwrap_or_default(),
            key: row.key.as_str().into(),
            title: row.title.as_deref().unwrap_or(&name).into(),
            name: name.as_str().into(),
            hidden: row.hidden,
            place: i32::try_from(place).unwrap_or(0),
            pictures: ModelRc::new(VecModel::from(pictures)),
        })
        .collect();
    ui.set_home_rows(ModelRc::new(VecModel::from(rows)));
}

/// What the list says now, for these add-ons.
fn from_list(ui: &MainWindow, all: &[(String, String)]) -> Vec<Row> {
    let mut rows: Vec<HomeRow> = ui.get_home_rows().iter().collect();
    rows.sort_by_key(|row| row.place);
    let rows: Vec<Row> = rows
        .into_iter()
        .map(|row| {
            let title = row.title.trim();
            Row { key: row.key.to_string(), title: (!title.is_empty() && title != row.name.as_str()).then(|| title.to_owned()), hidden: row.hidden }
        })
        .collect();
    arranged(&rows, all)
}

fn save(ui: &MainWindow, runtime: &App, rows: Vec<Row>) {
    let addons = addons(runtime);
    let all = all_rows(&addons);
    let (who, kept, shared) = {
        let mut state = state();
        if state.kept.rows == rows {
            return;
        }
        let mut weights = if state.kept.weights.is_object() { state.kept.weights.clone() } else { json!({"search": [], "streams": []}) };
        weights["board"] = Value::Array(to_weights(&rows, &all));
        state.kept.rows = rows;
        if state.shared {
            state.kept.weights = weights;
        }
        (state.who.clone(), state.kept.clone(), state.shared)
    };
    crate::models::board::again(ui, runtime);
    let (weak, runtime) = (ui.as_weak(), runtime.clone());
    tokio::spawn(async move {
        keep(&who, &kept).await;
        if shared && let Err(why) = crate::stremio_profiles::save_rows(&runtime, kept.weights).await {
            tracing::warn!(%why, "the order of the rows didn't get to the account");
            let _ = weak.upgrade_in_event_loop(|ui| ui.set_notice("Home is changed here, but Stremio couldn’t save it to your account.".into()));
        }
    });
}

pub fn setup(ui: &MainWindow, runtime: &App) {
    let weak = ui.as_weak();
    ui.on_home_rows_wanted({
        let (weak, runtime) = (weak.clone(), runtime.clone());
        move || {
            if let Some(ui) = weak.upgrade() {
                list(&ui, &runtime);
                ui.set_home_rows_open(ui.get_home_rows().row_count() > 0);
            }
        }
    });
    ui.on_home_row_moved({
        let weak = weak.clone();
        move |index, to| {
            let Some(ui) = weak.upgrade() else { return };
            let rows = ui.get_home_rows();
            let Some(from) = usize::try_from(index).ok().and_then(|index| rows.row_data(index)).map(|row| row.place) else { return };
            for i in 0..rows.row_count() {
                let Some(mut row) = rows.row_data(i) else { continue };
                let place = moved(row.place, from, to);
                if place != row.place {
                    row.place = place;
                    rows.set_row_data(i, row);
                }
            }
        }
    });
    ui.on_home_row_hidden({
        let weak = weak.clone();
        move |index, hidden| change(&weak, index, |row| row.hidden = hidden)
    });
    ui.on_home_row_named({
        let weak = weak.clone();
        move |index, title| change(&weak, index, |row| row.title = title)
    });
    ui.on_home_rows_reset({
        let (weak, runtime) = (weak.clone(), runtime.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let all = all_rows(&addons(&runtime));
            let rows = ui.get_home_rows();
            let mut there: Vec<(usize, usize)> =
                rows.iter().enumerate().filter_map(|(i, row)| Some((all.iter().position(|(key, _)| *key == row.key.as_str())?, i))).collect();
            there.sort_unstable();
            for (place, (_, i)) in there.into_iter().enumerate() {
                if let Some(mut row) = rows.row_data(i) {
                    row.place = i32::try_from(place).unwrap_or(0);
                    row.hidden = false;
                    row.title = row.name.clone();
                    rows.set_row_data(i, row);
                }
            }
        }
    });
    ui.on_home_rows_done({
        let runtime = runtime.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            ui.set_home_rows_open(false);
            let rows = from_list(&ui, &all_rows(&addons(&runtime)));
            save(&ui, &runtime, rows);
        }
    });
}

/// Where a row is after another has been moved from one place to another.
fn moved(place: i32, from: i32, to: i32) -> i32 {
    if place == from {
        to
    } else if from < place && place <= to {
        place - 1
    } else if to <= place && place < from {
        place + 1
    } else {
        place
    }
}

fn change(weak: &slint::Weak<MainWindow>, index: i32, what: impl FnOnce(&mut HomeRow)) {
    let Some(ui) = weak.upgrade() else { return };
    let rows = ui.get_home_rows();
    let Ok(index) = usize::try_from(index) else { return };
    if let Some(mut row) = rows.row_data(index) {
        what(&mut row);
        rows.set_row_data(index, row);
    }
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
    fn moving_one_makes_room() {
        let after = |from, to| (0..5).map(|place| moved(place, from, to)).collect::<Vec<_>>();
        assert_eq!(after(1, 3), [0, 3, 1, 2, 4]);
        assert_eq!(after(3, 0), [1, 2, 3, 0, 4]);
        assert_eq!(after(2, 2), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn an_add_ons_address_is_not_kept() {
        let key = key("https://a.example/secret-key/manifest.json", "movie", "top");
        assert!(key.ends_with(":movie:top") && !key.contains("secret"));
    }
}
